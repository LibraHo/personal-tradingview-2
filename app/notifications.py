"""Durable, channel-independent delivery of scanner events. No market subscriptions."""
import asyncio
from .entry_urls import event_chart_url
import json
import logging
import os
import sqlite3
import re
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo
from .monitor_sessions import DEFAULTS, ZONES, scope_markets


_native_collect = _native_deliver = _native_recover = None
if os.getenv('NAS_MARKET_RUST_NOTIFICATIONS', '1') != '0':
    try:
        from nasmarket_scan_native import (notification_collect as _native_collect, notification_deliver as _native_deliver,
                                           notification_recover as _native_recover)
    except ImportError:
        pass


class Rejected(Exception):
    """The provider explicitly rejected this request (safe to retry)."""


def send_webhook(credentials, message, config):
    payload = {**config.get('extra_fields', {}), config['title_field']:message['title'], config['body_field']:message['body']}
    if config['format']=='form':
        data = urllib.parse.urlencode(payload).encode()
        content_type = 'application/x-www-form-urlencoded; charset=utf-8'
    else:
        data = json.dumps(payload, ensure_ascii=False).encode()
        content_type = 'application/json; charset=utf-8'
    request = urllib.request.Request(credentials['url'], data=data, method='POST',
                                     headers={**credentials['headers'], 'Content-Type':content_type})
    # URLs and headers may contain credentials. Never redirect or log them.
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args, **kwargs):
            return None
    opener = urllib.request.build_opener(NoRedirect)
    with opener.open(request, timeout=15) as response:
        if not config['success_field']:
            return
        result = json.loads(response.read(65536))
    for key in config['success_field'].split('.'):
        if not isinstance(result,dict) or key not in result:
            raise ValueError('missing acknowledgement field')
        result = result[key]
    if str(result).lower() != config['success_value'].lower():
        raise Rejected('响应字段与配置的成功值不符')


def dispatch(secret, config, stored_message, event):
    try:
        message = format_event(json.loads(event)) if event else json.loads(stored_message)
        send_webhook(json.loads(secret), message, json.loads(config))
    except Rejected as error:
        return 'rejected', str(error)
    except urllib.error.HTTPError as error:
        return 'http', error.code
    except Exception:
        return 'unknown', None
    return 'accepted', None


def format_event(event):
    confirmation = '收盘确认' if event.get('confirmation') == 'confirmed' else '盘中预览'
    if event.get('delivery_kind') == 'delayed':
        confirmation = '历史补发 · ' + confirmation
    title = f"NAS Market · {event.get('symbol', '')} · {confirmation}"[:100]
    def stamp(value):
        try:
            return datetime.fromtimestamp(float(value), ZoneInfo('Asia/Shanghai')).strftime('%Y-%m-%d %H:%M:%S')
        except (TypeError, ValueError, OverflowError, OSError):
            return str(value or '—')[:100]
    body = (f"### {event.get('name') or event.get('symbol', '')}\n\n"
            f"标的：{event.get('symbol', '')} · 周期：{event.get('period', '')}\n\n"
            f"状态：{confirmation}\n\nK 线时间（北京时间）：{stamp(event.get('time'))}\n\n"
            f"检测时间（北京时间）：{stamp(event.get('detected_at'))}\n\n"
            f"监控：{event.get('monitor_name') or event.get('monitor_id', '')}\n\n"
            f"事件：{event.get('event_id', '')}")
    link = event_chart_url(event.get('symbol',''), event.get('period',''), event.get('session_mode'))
    if link.startswith('https://'):
        body += f'\n\n图表：{link}'
    return {'title':title, 'body':body[:12000]}


ROUTES_SCHEMA = """CREATE TABLE IF NOT EXISTS monitor_push_routes(
    monitor_id TEXT PRIMARY KEY, bindings TEXT NOT NULL)"""


def legacy_route(channel, monitor_id):
    return channel.get('all_monitors', False) or monitor_id in channel['monitor_ids']


def subscribed(channel, event, bindings=None, cursor=0):
    if not channel['enabled']:
        return False
    if bindings is None:
        return legacy_route(channel, event['monitor_id']) and channel['confirmation'] in ('all', event['confirmation'])
    binding = bindings.get(channel['id'])
    if binding is None or cursor <= binding['after']:
        return False
    # Events that predate the switch to task-level routing keep their original signal filter.
    return (cursor > binding.get('legacy_through', 0)
            or binding.get('confirmation') in ('all', event['confirmation']))


def channel_configs(db):
    exists = db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='notification_channels'").fetchone()
    if not exists:
        return []
    return [json.loads(row[0]) for row in db.execute('SELECT payload FROM notification_channels ORDER BY rowid')]


def queue_scan_signal(db, event, cursor):
    """Capture routing at signal time. The collector uses the same unique delivery key."""
    route = db.execute('SELECT bindings FROM monitor_push_routes WHERE monitor_id=?', (event['monitor_id'],)).fetchone()
    bindings = json.loads(route[0]) if route else None
    channels = [channel for channel in channel_configs(db)
                if (channel['id'] in bindings if bindings is not None else legacy_route(channel, event['monitor_id']))]
    if not channels:
        return '本监控没有绑定推送方案'
    if not any(channel['enabled'] for channel in channels):
        return '绑定的推送方案均已停用'
    eligible = [channel for channel in channels if subscribed(channel, event, bindings, cursor)]
    if not eligible:
        return '信号类型未满足推送方案的确认条件'
    message = format_event(event)
    for channel in eligible:
        Notifications.enqueue(db, channel['id'], event['event_id'], message)
    return ''


def prepare_notice(event):
    message = format_event(json.loads(event))
    now = time.time()
    return uuid.uuid4().hex, now, json.dumps(message, ensure_ascii=False)


def start_message(monitor):
    plan = monitor['plan']
    periods = '、'.join(plan['periods'])
    schedule = monitor.get('schedule')
    stamp = monitor.get('activated_at') or time.time()
    beijing = ZONES['CN']

    def local_clock(clock, zone, day_offset=0):
        day = datetime.fromtimestamp(stamp,zone).date() + timedelta(days=day_offset)
        return datetime.fromisoformat(f'{day}T{clock}').replace(tzinfo=zone)

    def hhmm(minutes):
        return f'{minutes//60:02d}:{minutes%60:02d}'

    cadence = f"每 {monitor['interval_seconds']} 秒"
    if schedule:
        zone = ZoneInfo(schedule['timezone'])
        groups = {}
        for clock in schedule['times']:
            local = local_clock(clock,zone)
            bj = local.astimezone(beijing)
            shift = (bj.date()-local.date()).days
            weekdays = tuple(sorted((day+shift)%7 for day in schedule['weekdays']))
            groups.setdefault(weekdays,[]).append(bj.strftime('%H:%M'))
        cadence = '；'.join('周'+'、'.join('一二三四五六日'[d] for d in days)+' '+'、'.join(sorted(times))
                           for days,times in groups.items())+'（北京时间）'
        if zone == ZONES['US']:
            cadence += '，随美股夏冬令时调整'
    windows = []
    for market in scope_markets(plan.get('scope',{})):
        ranges = (monitor.get('session_windows') or {}).get(market) or [
            {'start':hhmm(a),'end':hhmm(b)} for a,b in DEFAULTS[market]]
        spans = []
        exchange_clock = False
        for r in ranges:
            zone = ZoneInfo(r['timezone']) if r.get('timezone') else ZONES[market]
            exchange_clock |= zone == ZONES['US']
            start = local_clock(r['start'],zone).astimezone(beijing)
            end = local_clock(r['end'],zone,int(r['end']<r['start'])).astimezone(beijing)
            spans.append(start.strftime('%H:%M')+'–'+('次日 ' if end.date()>start.date() else '')+end.strftime('%H:%M'))
        windows.append(('美股 ' if market=='US' else 'A 股 ')+'、'.join(spans)+('（随夏冬令时调整）' if exchange_clock else ''))
    valid = monitor.get('validity') or {'mode':'always'}
    lifetime = '一直有效'
    if valid['mode']=='once':
        lifetime = '一次性，首次命中后失效'
    if valid['mode']=='until':
        lifetime = '至 '+datetime.fromtimestamp(valid['expires_at'],beijing).strftime('%Y-%m-%d %H:%M')+'（北京时间）'
    return {'title':'NAS Market · 盯盘已启动', 'body':
            f"监控：{monitor['name']}\n周期：{periods}\n检查频率：{cadence}\n检查时段（北京时间）："
            +' / '.join(windows)+'\n有效期：'+lifetime}


def start_route_exists(db, event_id, channel):
    return db.execute("""SELECT 1 FROM monitor_push_routes r, json_each(r.bindings) route
        WHERE r.monitor_id=? AND route.key=?""",(event_id.removeprefix('started:'),channel)).fetchone() is not None


def set_monitor_routes(db, monitor_id, ids, *, new_monitor=None):
    """Called inside the monitor write transaction. A stored empty object overrides legacy wildcard subscriptions."""
    if not isinstance(ids,list) or len(ids)>100 or any(not isinstance(v,str) for v in ids):
        raise ValueError('推送方案列表无效')
    configs = {c['id']:c for c in channel_configs(db)}
    if set(ids) - configs.keys():
        raise ValueError('推送方案已删除，请重新选择')
    record = db.execute('SELECT bindings FROM monitor_push_routes WHERE monitor_id=?',(monitor_id,)).fetchone()
    previous = json.loads(record[0]) if record else {}
    cursor = db.execute('SELECT coalesce(max(cursor),0) FROM scan_events').fetchone()[0]
    bindings = {}
    for ident in dict.fromkeys(ids):
        if ident in previous:
            bindings[ident] = previous[ident]
        elif not record and legacy_route(configs[ident],monitor_id):
            bindings[ident] = {'after':0,'legacy_through':cursor,'confirmation':configs[ident]['confirmation']}
        else:
            bindings[ident] = {'after':cursor}
    db.execute('INSERT OR REPLACE INTO monitor_push_routes VALUES(?,?)',(monitor_id,json.dumps(bindings)))
    if configs:
        db.execute("""UPDATE notification_outbox SET status='cancelled',updated=?
            WHERE status IN ('pending','retry') AND channel_id NOT IN (SELECT key FROM json_each(?))
            AND (event_id=? OR event_id IN (SELECT event_id FROM scan_events WHERE monitor_id=?))""",
            (time.time(),json.dumps(bindings),'started:'+monitor_id,monitor_id))
    started = 0
    if new_monitor and new_monitor['enabled']:
        for channel in bindings:
            if configs[channel]['enabled']:
                Notifications.enqueue(db,channel,'started:'+monitor_id,start_message(new_monitor))
                started += 1
    return started


def pending_events(db, channel, through=None, limit=None):
    sql = """SELECT e.cursor,e.payload,r.bindings FROM scan_events e
        LEFT JOIN monitor_push_routes r ON r.monitor_id=e.monitor_id WHERE e.cursor>?"""
    params = [channel['cursor']]
    if through is not None:
        sql += ' AND e.cursor<=?'
        params.append(through)
    sql += ' ORDER BY e.cursor'
    if limit is not None:
        sql += ' LIMIT ?'
        params.append(limit)
    return db.execute(sql,params)


class Notifications:
    def __init__(self, db, path=None):
        self.db = db
        self.path = path

    def init(self, recover=False):
        with self.db() as db:
            db.execute(ROUTES_SCHEMA)
            db.executescript('''
            CREATE TABLE IF NOT EXISTS notification_channels(
                id TEXT PRIMARY KEY, payload TEXT NOT NULL, secret TEXT NOT NULL,
                cursor INTEGER NOT NULL, last_attempt REAL NOT NULL DEFAULT 0,
                budget_day TEXT NOT NULL DEFAULT '', budget_used INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE IF NOT EXISTS notification_outbox(
                id TEXT PRIMARY KEY, channel_id TEXT NOT NULL, event_id TEXT NOT NULL,
                message TEXT NOT NULL, status TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0,
                next_attempt REAL NOT NULL DEFAULT 0, created REAL NOT NULL, updated REAL NOT NULL,
                error TEXT NOT NULL DEFAULT '', UNIQUE(channel_id,event_id));
            CREATE INDEX IF NOT EXISTS notification_by_event ON notification_outbox(event_id);
            CREATE INDEX IF NOT EXISTS notification_due ON notification_outbox(status,next_attempt);
            CREATE INDEX IF NOT EXISTS notification_history ON notification_outbox(created DESC);
            ''')
            # A crash after sending but before committing acknowledgement is ambiguous.
            if recover and self.path is not None and _native_recover is not None:
                _native_recover(self.path, time.time(), sqlite3.DatabaseError)
                return
            if recover:
                db.execute("UPDATE notification_outbox SET status='unknown',error='服务中断，无法确认接收端是否接收；请核对后再处理' WHERE status='sending'")
                # Older workers could queue a retry after its subscription changed.
                retries = db.execute("""SELECT o.id, c.payload, e.payload, r.bindings, e.cursor
                    FROM notification_outbox o LEFT JOIN notification_channels c ON c.id=o.channel_id
                    LEFT JOIN scan_events e ON e.event_id=o.event_id
                    LEFT JOIN monitor_push_routes r ON r.monitor_id=e.monitor_id
                    WHERE o.status='retry' AND o.event_id NOT LIKE 'test:%' AND o.event_id NOT LIKE 'started:%'""").fetchall()
                for ident, channel, event, bindings, cursor in retries:
                    if not channel or not event or not subscribed(json.loads(channel),json.loads(event),
                                                                  json.loads(bindings) if bindings else None,cursor):
                        db.execute("UPDATE notification_outbox SET status='cancelled',updated=? WHERE id=?",(time.time(),ident))

    @staticmethod
    def public(row):
        credentials = json.loads(row['secret'])
        payload = json.loads(row['payload'])
        payload.pop('routing_revision', None)
        return {**payload, 'has_url':bool(credentials['url']), 'has_headers':bool(credentials['headers'])}

    def channels(self):
        with self.db() as db:
            return [self.public(r) for r in db.execute('SELECT * FROM notification_channels ORDER BY rowid')]

    def monitors(self):
        with self.db() as db:
            return [{k:v.get(k) for k in ('id','name','enabled','interval_seconds','schedule')}
                    for r in db.execute('SELECT payload FROM scan_monitors') for v in [json.loads(r[0])]]

    def profile_choices(self):
        with self.db() as db:
            return [{key:c[key] for key in ('id','name','enabled')} for c in channel_configs(db)]

    def monitor_routes(self, ident=None):
        """Only expose selectable profile IDs and readiness on monitoring pages."""
        with self.db() as db:
            # Remove the TEXT affinity of m.id so SQLite can seek the JSON expression indexes.
            sql = """SELECT m.payload,r.bindings,
                (SELECT h.payload FROM scan_job_history h WHERE json_extract(h.payload,'$.monitor_id')=+m.id
                 AND h.status IN ('queued','running','pausing','paused','cancelling') ORDER BY h.created DESC,h.id DESC LIMIT 1),
                (SELECT h.payload FROM scan_job_history h WHERE json_extract(h.payload,'$.monitor_id')=+m.id
                 AND h.status IN ('completed','partial','failed','cancelled','interrupted')
                 ORDER BY json_extract(h.payload,'$.finished') DESC,h.id DESC LIMIT 1)
                FROM scan_monitors m
                LEFT JOIN monitor_push_routes r ON r.monitor_id=m.id"""
            params = [ident] if ident is not None else []
            if params:
                sql += ' WHERE m.id=?'
            rows = db.execute(sql+' ORDER BY m.updated DESC',params).fetchall()
            channels = channel_configs(db)
        result = []
        for payload, raw, active, previous in rows:
            monitor = json.loads(payload)
            for field, summary in (('active_job',active),('last_completed_job',previous)):
                item=json.loads(summary) if summary else {}
                monitor[field]={k:item.get(k) for k in ('id','status','done','total','matched_count','failure_count','finished')} if item else None
            bindings = json.loads(raw) if raw is not None else None
            chosen = [c for c in channels if (c['id'] in bindings if bindings is not None else legacy_route(c,monitor['id']))]
            monitor['push_channel_ids'] = [c['id'] for c in chosen]
            monitor['push_channels'] = sum(c['enabled'] and (bindings is not None or monitor['plan'].get('live',True)
                                           or c['confirmation']!='preview') for c in chosen)
            result.append(monitor)
        return result

    def save(self, body, ident=None):
        name = str(body.get('name', '')).strip()
        monitors = body.get('monitor_ids', [])
        all_monitors = body.get('all_monitors', False)
        confirmation = body.get('confirmation', 'confirmed')
        limit = body.get('daily_limit', 100)
        encoding = body.get('format','json')
        title_field, body_field = body.get('title_field','title'), body.get('body_field','body')
        success_field, success_value = body.get('success_field',''), body.get('success_value','')
        extra_fields = body.get('extra_fields',{})
        if (not name or len(name)>80 or type(all_monitors) is not bool or not isinstance(monitors,list) or len(monitors)>100
                or any(not isinstance(v,str) for v in monitors)
                or confirmation not in ('confirmed','preview','all')
                or type(limit) is not int or not 1<=limit<=1000 or type(body.get('enabled',False)) is not bool):
            raise ValueError('通知配置无效')
        if (encoding not in ('json','form') or any(not isinstance(v,str) or not re.fullmatch(r'[A-Za-z_][A-Za-z0-9_]{0,63}',v) for v in (title_field,body_field))
                or title_field==body_field or not isinstance(success_field,str) or len(success_field)>100
                or (success_field and not re.fullmatch(r'[A-Za-z0-9_]+(?:\.[A-Za-z0-9_]+)*',success_field))
                or not isinstance(success_value,str) or len(success_value)>100
                or not isinstance(extra_fields,dict) or len(extra_fields)>20
                or any(not isinstance(k,str) or len(k)>64 or not isinstance(v,str) or len(v)>2000 for k,v in extra_fields.items())):
            raise ValueError('请求格式、消息字段或成功条件无效')
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            previous = db.execute('SELECT * FROM notification_channels WHERE id=?', (ident,)).fetchone() if ident else None
            if ident and not previous:
                raise KeyError(ident)
            old_credentials = json.loads(previous['secret']) if previous else {'url':'','headers':{}}
            url = body.get('url') or old_credentials['url']
            headers = body.get('headers') if body.get('headers') is not None else old_credentials['headers']
            try:
                parsed = urllib.parse.urlsplit(url)
                valid = parsed.scheme in ('https','http') and parsed.hostname and not (parsed.username or parsed.password or parsed.fragment)
                _ = parsed.port
                valid = valid and url.isascii() and not any(ord(c)<33 or ord(c)>126 for c in url)
            except (ValueError, TypeError):
                valid = False
            if not valid or len(url)>4096:
                raise ValueError('请填写有效的 HTTP 或 HTTPS 请求地址；中文参数需 URL 编码')
            if (not isinstance(headers,dict) or len(headers)>20 or any(
                    not re.fullmatch(r'[A-Za-z0-9-]{1,80}',k) or not isinstance(v,str) or len(v)>4096
                    or not v.isascii() or any(ord(c)<32 or ord(c)>126 for c in v)
                    or k.lower() in ('host','content-length','connection','transfer-encoding') for k,v in headers.items())):
                raise ValueError('请求头格式无效')
            # Changing destinations must not forward the old destination\'s token.
            if url!=old_credentials['url'] and old_credentials['url'] and body.get('headers') is None and headers:
                raise ValueError('修改地址时请重新填写请求头，或填 {} 清空')
            secret = json.dumps({'url':url,'headers':headers})
            old_value = json.loads(previous['payload']) if previous else {}
            if 'monitor_ids' not in body:
                monitors = old_value.get('monitor_ids', [])
            elif monitors:
                missing = db.execute("""SELECT value FROM json_each(?) EXCEPT SELECT id FROM scan_monitors""",
                                     (json.dumps(monitors),)).fetchone()
                if missing:
                    raise ValueError('所选监控已不存在，请重新读取')
            if 'all_monitors' not in body:
                all_monitors = old_value.get('all_monitors',False)
            if 'confirmation' not in body:
                confirmation = old_value.get('confirmation','confirmed')
            ident = ident or uuid.uuid4().hex
            value = {'id':ident, 'name':name, 'enabled':body.get('enabled',False),
                     'monitor_ids':list(dict.fromkeys(monitors)), 'all_monitors':all_monitors, 'confirmation':confirmation, 'daily_limit':limit,
                     'format':encoding,'title_field':title_field,'body_field':body_field,
                     'success_field':success_field,'success_value':success_value,'extra_fields':extra_fields}
            cursor = db.execute('SELECT COALESCE(MAX(cursor),0) FROM scan_events').fetchone()[0]
            # Preserve old routing when only display name/limit/credential changes.
            routing = ('enabled','monitor_ids','confirmation')
            changed = previous is not None and (any(old_value[k]!=value[k] for k in routing)
                                                or old_value.get('all_monitors',False)!=all_monitors)
            expanded = (changed and old_value['enabled'] and value['enabled']
                        and value['confirmation'] in ('all',old_value['confirmation'])
                        and (all_monitors or (not old_value.get('all_monitors')
                                              and set(old_value['monitor_ids']) <= set(value['monitor_ids']))))
            stored = {**value, 'routing_revision':old_value.get('routing_revision', 0) + int(changed and not expanded)}
            if previous:
                if expanded:
                    # Attach new monitors from this cursor while keeping signals already owed to existing monitors.
                    for position, payload, raw in pending_events(db,previous,through=cursor):
                        event = json.loads(payload)
                        if subscribed(old_value,event,json.loads(raw) if raw else None,position):
                            self.enqueue(db,ident,event['event_id'],format_event(event))
                db.execute('UPDATE notification_channels SET payload=?,secret=?,cursor=? WHERE id=?',
                           (json.dumps(stored),secret,cursor if changed else previous['cursor'],ident))
                if changed and not expanded:
                    db.execute("UPDATE notification_outbox SET status='cancelled',updated=? WHERE channel_id=? AND status IN ('pending','retry')", (time.time(),ident))
            else:
                db.execute('INSERT INTO notification_channels(id,payload,secret,cursor) VALUES(?,?,?,?)', (ident,json.dumps(stored),secret,cursor))
        return {**value, 'has_url':True, 'has_headers':bool(headers)}

    def delete(self, ident):
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            if not db.execute('DELETE FROM notification_channels WHERE id=?', (ident,)).rowcount:
                raise KeyError(ident)
            db.execute("UPDATE notification_outbox SET status='cancelled',updated=? WHERE channel_id=? AND status IN ('pending','retry')", (time.time(),ident))

    @staticmethod
    def enqueue(db, channel, event_id, message):
        now = time.time()
        ident = uuid.uuid4().hex
        db.execute("INSERT OR IGNORE INTO notification_outbox(id,channel_id,event_id,message,status,created,updated) VALUES(?,?,?,?,'pending',?,?)",
                   (ident,channel,event_id,json.dumps(message,ensure_ascii=False),now,now))
        return ident

    def test(self, ident):
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            if not db.execute('SELECT 1 FROM notification_channels WHERE id=?', (ident,)).fetchone():
                raise KeyError(ident)
            recent = db.execute("SELECT 1 FROM notification_outbox WHERE channel_id=? AND event_id LIKE 'test:%' AND (created>? OR status IN ('pending','retry','sending'))", (ident,time.time()-30)).fetchone()
            if recent:
                raise ValueError('测试已排队或刚刚发送，请稍后查看记录')
            return self.enqueue(db,ident,'test:'+uuid.uuid4().hex,
                                {'title':'NAS Market · 通知测试','body':'这是你在 NAS Market 设置页发起的测试消息。收到后即可启用所选监控的通知。'})

    def collect(self):
        if self.path is not None and _native_collect is not None:
            return _native_collect(self.path, prepare_notice, sqlite3.DatabaseError)
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            for row in db.execute('SELECT * FROM notification_channels').fetchall():
                channel = json.loads(row['payload'])
                if not channel['enabled']:
                    continue
                events = pending_events(db,row,limit=500).fetchall()
                for position, payload, raw in events:
                    event = json.loads(payload)
                    if subscribed(channel,event,json.loads(raw) if raw else None,position):
                        self.enqueue(db,channel['id'],event['event_id'],format_event(event))
                if events:
                    db.execute('UPDATE notification_channels SET cursor=? WHERE id=?', (events[-1]['cursor'],channel['id']))

    def deliver_one(self):
        now = time.time()
        day = datetime.fromtimestamp(now, ZoneInfo('Asia/Shanghai')).date().isoformat()
        if self.path is not None and _native_deliver is not None:
            return _native_deliver(self.path, now, day, dispatch, time.time, sqlite3.DatabaseError)
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            row = db.execute("""SELECT o.*,c.payload,c.secret,c.budget_day,c.budget_used,e.payload AS event_payload, e.cursor AS event_cursor
                FROM notification_outbox o JOIN notification_channels c ON c.id=o.channel_id
                LEFT JOIN scan_events e ON e.event_id=o.event_id
                WHERE o.status IN ('pending','retry') AND o.next_attempt<=? AND c.last_attempt<=?
                AND (c.budget_day<>? OR c.budget_used<json_extract(c.payload,'$.daily_limit'))
                AND (json_extract(c.payload,'$.enabled')=1 OR o.event_id LIKE 'test:%')
                ORDER BY o.created LIMIT 1""", (now,now-2,day)).fetchone()
            if row is None:
                return
            channel = json.loads(row['payload'])
            used = row['budget_used'] if row['budget_day']==day else 0
            db.execute("UPDATE notification_outbox SET status='sending',attempts=attempts+1,updated=? WHERE id=?", (now,row['id']))
            db.execute('UPDATE notification_channels SET last_attempt=?,budget_day=?,budget_used=? WHERE id=?', (now,day,used+1,row['channel_id']))
        attempts = row['attempts']+1
        status, error, due = 'accepted', '', 0
        outcome, detail = dispatch(row['secret'], row['payload'], row['message'], row['event_payload'])
        if outcome == 'rejected':
            status = 'retry' if attempts<3 else 'failed'
            error, due = detail, now+60*attempts
        elif outcome == 'http':
            status = 'retry' if attempts<3 and detail in (429,502,503,504) else 'failed'
            error, due = '接收端 HTTP 错误（%s）' % detail, now+60*attempts
        elif outcome == 'unknown':
            status, error = 'unknown', '请求结果未确认，请在接收端核对；未自动重发'
        with self.db() as db:
            if status == 'retry':
                db.execute('BEGIN IMMEDIATE')
                current = db.execute("SELECT coalesce(json_extract(payload,'$.routing_revision'),0) FROM notification_channels WHERE id=?",
                                     (row['channel_id'],)).fetchone()
                eligible = True
                if row['event_payload']:
                    event = json.loads(row['event_payload'])
                    binding = db.execute('SELECT bindings FROM monitor_push_routes WHERE monitor_id=?',(event['monitor_id'],)).fetchone()
                    eligible = subscribed(channel,event,json.loads(binding[0]) if binding else None,row['event_cursor'])
                elif row['event_id'].startswith('started:'):
                    eligible = start_route_exists(db,row['event_id'],row['channel_id'])
                if not eligible or current is None or current[0] != channel.get('routing_revision',0):
                    status, error, due = 'cancelled', '订阅已更改，已取消重试', 0
            db.execute('UPDATE notification_outbox SET status=?,error=?,next_attempt=?,updated=? WHERE id=?', (status,error,due,time.time(),row['id']))

    def records(self):
        with self.db() as db:
            return [{k:r[k] for k in ('id','channel_id','event_id','status','attempts','created','updated','error')}
                    for r in db.execute('SELECT * FROM notification_outbox ORDER BY created DESC LIMIT 100')]

    async def run(self):
        self.init(recover=True)
        while True:
            try:
                await asyncio.to_thread(self.collect)
                await asyncio.to_thread(self.deliver_one)
            except asyncio.CancelledError:
                raise
            except Exception:
                logging.error('Notification worker cycle failed; will retry')
            await asyncio.sleep(2)

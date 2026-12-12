"""Durable, channel-independent delivery of scanner events. No market subscriptions."""
import asyncio
from .entry_urls import event_chart_url
from nasmarket_scan_native import (
    notification_collect as _native_collect, notification_deliver as _native_deliver,
    notification_recover as _native_recover, notification_collect_db, notification_deliver_db, notification_recover_db,
    monitor_start_message, notification_message, notification_send_webhook, operator_webhook_url,
    notification_legacy_route as legacy_route, notification_subscribed as subscribed,
    notification_monitor_routes, notification_channel_configs as channel_configs, notification_queue_signal, notification_set_routes,
)
import json
import logging
import sqlite3
import re
from pathlib import Path
import time
import urllib.error
import urllib.request
import uuid
from datetime import datetime
from zoneinfo import ZoneInfo
from .monitor_sessions import scope_markets


class Rejected(Exception):
    """The provider explicitly rejected this request (safe to retry)."""


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def _proxy_send(request, limit):
    # urllib applies this installation's platform proxy policy, including CONNECT authentication.
    with urllib.request.build_opener(_NoRedirect).open(request, timeout=15) as response:
        return response.read(limit) if limit else b''


def send_webhook(credentials, message, config):
    return notification_send_webhook(credentials, message, config, Rejected, _proxy_send)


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
    return notification_message(event, event_chart_url)


ROUTES_SCHEMA, CHANNEL_SCHEMA = Path(__file__).with_name('notification_schema.sql').read_text().split(';', 1)


def queue_scan_signal(db, event, cursor):
    return notification_queue_signal(db, event, cursor, format_event, Notifications.enqueue)


def prepare_notice(event):
    message = format_event(json.loads(event))
    now = time.time()
    return uuid.uuid4().hex, now, json.dumps(message, ensure_ascii=False)


def start_message(monitor):
    return monitor_start_message(monitor, time.time, scope_markets)


def set_monitor_routes(db, monitor_id, ids, *, new_monitor=None):
    return notification_set_routes(db, monitor_id, ids, new_monitor, time.time, start_message, Notifications.enqueue)


def pending_events(db, channel, through):
    return db.execute("""SELECT e.cursor,e.payload,r.bindings FROM scan_events e
        LEFT JOIN monitor_push_routes r ON r.monitor_id=e.monitor_id
        WHERE e.cursor>? AND e.cursor<=? ORDER BY e.cursor""", (channel['cursor'], through))


class Notifications:
    def __init__(self, db, path=None):
        self.db = db
        self.path = path

    def init(self, recover=False):
        with self.db() as db:
            db.execute(ROUTES_SCHEMA)
            db.executescript(CHANNEL_SCHEMA)
            if recover and self.path is None:
                notification_recover_db(db, time.time())
        if recover and self.path is not None:
            _native_recover(self.path, time.time(), sqlite3.DatabaseError)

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
            return notification_monitor_routes(db, ident)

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
            if not operator_webhook_url(url):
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
        if self.path is not None:
            return _native_collect(self.path, prepare_notice, sqlite3.DatabaseError)
        with self.db() as db:
            notification_collect_db(db, prepare_notice)

    def deliver_one(self):
        now = time.time()
        day = datetime.fromtimestamp(now, ZoneInfo('Asia/Shanghai')).date().isoformat()
        if self.path is not None:
            return _native_deliver(self.path, now, day, dispatch, time.time, sqlite3.DatabaseError)
        return notification_deliver_db(self.db, now, day, dispatch, time.time)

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

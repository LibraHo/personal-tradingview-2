"""Daily, market-local industry turnover snapshots from the routed heatmap."""
import asyncio
import json
import logging
import math
import re
import threading
import time
import urllib.request
from contextlib import asynccontextmanager
from datetime import date, datetime
from zoneinfo import ZoneInfo

MARKETS = {'CN': ('Asia/Shanghai', 'SH.600000', '15:15'),
           'US': ('America/New_York', 'US.AAPL', '16:15')}
DDL = """CREATE TABLE IF NOT EXISTS industry_daily(
 market TEXT, day TEXT, source TEXT, captured INTEGER, payload TEXT,
 PRIMARY KEY(market,day))"""


def snapshot(radar, market, now):
    page, source, total = '', None, None
    seen, rows = set(), {}
    while True:
        if page in seen or len(seen) >= 50:
            raise ValueError('行业分页异常')
        seen.add(page)
        data = radar.heatmap(market, 'industry', page)
        if data.get('stale') or (data.get('updated') is not None and
                                 abs(now.timestamp()-data['updated']) > 600):
            raise ValueError('行业数据过期')
        provider = data.get('provider') or data.get('source') or 'unknown'
        if source and source != provider:
            raise ValueError('行业数据源发生变化')
        source = provider
        if data.get('total'):
            if total is not None and total != int(data['total']):
                raise ValueError('分页期间行业总数改变')
            total = int(data['total'])
        for r in data['rows']:
            value, symbol = r.get('turnover'), r.get('symbol')
            if not symbol or symbol in rows:
                raise ValueError('行业代码缺失或重复')
            valid = isinstance(value, (int, float)) and math.isfinite(value) and value >= 0
            rows[symbol] = dict(symbol=symbol, name=r.get('name') or symbol,
                                turnover=value if valid else None)
        page = data.get('next_page')
        if not page:
            break
    if total and total != len(rows):
        raise ValueError('行业分页不完整')
    values = [r['turnover'] for r in rows.values()]
    try:
        from nasmarket_scan_native import flow_totals
    except ImportError:
        amount = sum(v or 0 for v in values)
    else:
        amount, _ = flow_totals(values)
    if not amount:
        raise ValueError('无有效行业成交额')
    for r in rows.values():
        r['share'] = r['turnover']/amount if r['turnover'] is not None else None
    return source, rows


def collect(service, market, now):
    _, symbol, at = MARKETS[market]
    day = now.date().isoformat()
    if now.strftime('%H:%M') < at:
        return False
    with service.db() as db:
        db.execute(DDL)
        if db.execute('SELECT 1 FROM industry_daily WHERE market=? AND day=?', (market, day)).fetchone():
            return True
    days = service.calendar.days(symbol)
    if not days:
        raise ValueError('交易日历为空')
    if day not in days:
        return True
    source, rows = snapshot(service.radar, market, now)
    with service.db() as db:
        db.execute('INSERT OR IGNORE INTO industry_daily VALUES(?,?,?,?,?)',
                   (market, day, source, int(now.timestamp()), json.dumps(rows, ensure_ascii=False)))
    return True


@asynccontextmanager
async def daily_collection(service):
    # The quote-only trial runs market maintenance, but not the production scanner.
    worker = asyncio.create_task(schedule(service), name='industry-liquidity')
    try:
        yield
    finally:
        worker.cancel()
        await asyncio.gather(worker, return_exceptions=True)


BAR_DDL = DDL.replace('industry_daily', 'industry_bars_daily')


def archive_bars(connect_db):
    # Read only the indexed OpenD daily cache. Never request or subscribe to extra symbols.
    with connect_db() as db:
        db.execute(DDL)
        db.execute(BAR_DDL)
        seed = db.execute("SELECT day,payload FROM industry_daily WHERE market='CN' "
                          "AND source='opend' ORDER BY day DESC LIMIT 1").fetchone()
        if not seed or not db.execute("SELECT 1 FROM sqlite_master WHERE name='bars'").fetchone():
            return
        day, raw = seed
        universe = json.loads(raw)
        grouped = {}
        for symbol, member in universe.items():
            records = db.execute("SELECT date(time,'unixepoch','+8 hours'), turnover FROM bars "
                                 "WHERE scope=? AND symbol=? AND period='1d' AND mode='regular' "
                                 "AND origin='opend' ORDER BY time DESC LIMIT 35",
                                 ('opend/qfq/'+day, symbol))
            for key, amount in records:
                if key and key <= day and amount is not None and math.isfinite(amount) and amount >= 0:
                    grouped.setdefault(key, {})[symbol] = dict(symbol=symbol, name=member['name'], turnover=amount)
        for key, rows in grouped.items():
            if len(rows) != len(universe):
                continue
            from nasmarket_scan_native import flow_totals
            total, _ = flow_totals([row['turnover'] for row in rows.values()])
            if not total:
                continue
            for row in rows.values():
                row['share'] = row['turnover']/total
            db.execute('INSERT OR IGNORE INTO industry_bars_daily VALUES(?,?,?,?,?)',
                       ('CN', key, 'OpenD 行业日线', int(time.time()), json.dumps(rows, ensure_ascii=False)))


async def schedule(service):
    finished, retry = {}, {}
    next_cache = 0
    while True:
        for market, (tz, _, at) in MARKETS.items():
            now = datetime.now(ZoneInfo(tz))
            if now.strftime('%H:%M') < at or finished.get(market) == now.date() or now.timestamp() < retry.get(market, 0):
                continue
            try:
                if await asyncio.to_thread(collect, service, market, now):
                    finished[market] = now.date()
            except Exception:
                retry[market] = now.timestamp() + 300
                logging.getLogger(__name__).warning('%s 行业流动性采集失败，稍后重试', market, exc_info=True)
        if time.time() >= next_cache:
            try:
                await asyncio.to_thread(archive_bars, service.db)
            except Exception:
                logging.getLogger(__name__).warning('行业日线归档失败', exc_info=True)
            next_cache = time.time()+1800
        await asyncio.sleep(60)


def liquidity_report(radar, connect_db, market, page='', now=None):
    if market not in MARKETS:
        raise ValueError('未知市场')
    if not page:
        return history(connect_db, market)
    if page == 'bars' and market == 'CN':
        return history(connect_db, market, daily=True)
    zone, symbol, at = MARKETS[market]
    now = now or datetime.now(ZoneInfo(zone))
    if page == 'schedule':
        today = now.date().isoformat()
        days = sorted(day for day in radar.trading_days(symbol)
                      if day > today or (day == today and now.strftime('%H:%M') < at))
        return dict(market=market, upcoming=days[:5], time=at)
    if page == 'latest':
        source, rows = snapshot(radar, market, now)
        today = now.date().isoformat()
        opened = now.strftime('%H:%M') >= '09:30'
        day = max((d for d in radar.trading_days(symbol) if d < today or (d == today and opened)), default=None)
        return dict(market=market, day=day, source=source, captured=int(now.timestamp()),
                    rows=list(rows.values()))
    raise ValueError('未知统计类型')


def history(connect_db, market, daily=False):
    if market not in MARKETS:
        raise ValueError('未知市场')
    with connect_db() as db:
        db.execute(BAR_DDL if daily else DDL)
        table = 'industry_bars_daily' if daily else 'industry_daily'
        records = db.execute(f'SELECT day,source,captured,payload FROM {table} '
                             'WHERE market=? ORDER BY day DESC LIMIT 35', (market,)).fetchall()
    series = [(day, src, stamp, json.loads(payload)) for day, src, stamp, payload in records]
    try:
        from nasmarket_scan_native import relative_flow
    except ImportError:
        relative_flow = None
    days = []
    for i, (day, src, stamp, rows) in enumerate(series[:30]):
        prior = series[i+1:i+6]
        for key, row in rows.items():
            values = [past.get(key, {}).get('turnover') if provider == src else None
                      for _, provider, _, past in prior]
            amount = row['turnover']
            if relative_flow:
                row['change'], row['relative'] = relative_flow(values, amount)
                continue
            prev = values[0] if values else None
            row['change'] = amount/prev-1 if amount is not None and prev else None
            row['relative'] = (amount*5/sum(values) if amount is not None and len(values) == 5
                               and None not in values and sum(values) else None)
        days.append(dict(day=day, source=src, captured=stamp, rows=list(rows.values())))
    return dict(market=market, time=MARKETS[market][2], days=days)


# Eastmoney industry classification is independent of the quote provider.
_flow_lock = threading.Lock()
_flow_state = dict(days=[], total=0, loaded=0, busy=False, updated=0, retry=0)


def _eastmoney(path):
    req = urllib.request.Request('https://' + path, headers={
        'User-Agent': 'Mozilla/5.0', 'Referer': 'https://quote.eastmoney.com/'})
    for wait in (0, 6):
        time.sleep(wait)
        try:
            with urllib.request.urlopen(req, timeout=8) as response:
                return json.load(response)['data']
        except OSError:
            if wait:
                raise


def _flow_rows(code, data):
    if data['code'] != code:
        raise ValueError('板块代码不一致')
    result = {}
    for line in data['klines'][-20:]:
        day, value, *_ = line.split(',')
        if value in ('-', ''):
            continue
        amount = float(value)
        if math.isfinite(amount):
            result[date.fromisoformat(day).isoformat()] = amount
    return result


def _load_flows():
    universe, by_day = {}, {}
    try:
        for page in range(1, 6):
            result = _eastmoney('push2.eastmoney.com/api/qt/clist/get?pn=' + str(page) +
                '&pz=100&fs=m:90+t:2+s:4&fields=f12,f14&fid=f12&po=1')
            entries = result['diff']
            for item in entries.values() if isinstance(entries, dict) else entries:
                if re.fullmatch(r'BK[0-9]+', item['f12']):
                    universe[item['f12']] = item['f14']
            if len(universe) == int(result['total']):
                break
        if not universe or len(universe) != int(result['total']):
            return
        with _flow_lock:
            _flow_state.update(total=len(universe), loaded=0)
        failures = 0
        for code, name in universe.items():
            time.sleep(2)
            try:
                data = _eastmoney('push2his.eastmoney.com/api/qt/stock/fflow/daykline/get?secid=90.' +
                    code + '&klt=101&lmt=20&fields1=f1,f2,f3&fields2=f51,f52,f53,f54,f55,f56')
                points = _flow_rows(code, data)
                if not points:
                    continue
                for day, value in points.items():
                    by_day.setdefault(day, []).append(dict(symbol=code, name=name, flow=value))
                with _flow_lock:
                    _flow_state['loaded'] += 1
                    if _flow_state['loaded'] % 10 == 0 and not _flow_state['updated']:
                        _flow_state['days'] = [
                            dict(day=day, rows=by_day[day].copy(), source='eastmoney', captured=int(time.time()))
                            for day in sorted(by_day, reverse=True)[:20]]
                failures = 0
            except Exception:
                failures += 1
                if failures >= 5:
                    break
        stamp = int(time.time())
        days = [dict(day=day, rows=by_day[day], source='eastmoney', captured=stamp)
                for day in sorted(by_day, reverse=True)[:20]]
        with _flow_lock:
            if days and _flow_state['loaded'] >= max((len(d['rows']) for d in _flow_state['days']), default=0):
                _flow_state.update(days=days, updated=stamp)
            if _flow_state['loaded'] == len(universe):
                _flow_state['retry'] = stamp + 1800
    except Exception:
        logging.getLogger(__name__).warning('行业资金历史暂不可用', exc_info=True)
    finally:
        with _flow_lock:
            _flow_state.update(busy=False, retry=max(_flow_state['retry'], time.time()+300))


def flow_report():
    with _flow_lock:
        if not _flow_state['busy'] and time.time() >= _flow_state['retry']:
            _flow_state['busy'] = True
            threading.Thread(target=_load_flows, daemon=True, name='industry-flows').start()
        return {key: value for key, value in _flow_state.items() if key != 'retry'}

"""Daily, market-local industry turnover snapshots from the routed heatmap."""
import asyncio
import json
import logging
import math
from contextlib import asynccontextmanager
from datetime import datetime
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
    amount = sum(r['turnover'] or 0 for r in rows.values())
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


async def schedule(service):
    finished, retry = {}, {}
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
        await asyncio.sleep(60)


def liquidity_report(radar, connect_db, market, page='', now=None):
    if market not in MARKETS:
        raise ValueError('未知市场')
    if not page:
        return history(connect_db, market)
    zone, symbol, at = MARKETS[market]
    now = now or datetime.now(ZoneInfo(zone))
    if page == 'schedule':
        today = now.date().isoformat()
        days = sorted(day for day in radar.trading_days(symbol)
                      if day > today or (day == today and now.strftime('%H:%M') < at))
        return dict(market=market, upcoming=days[:5], time=at)
    if page == 'latest':
        source, rows = snapshot(radar, market, now)
        return dict(market=market, source=source, captured=int(now.timestamp()),
                    rows=list(rows.values()))
    raise ValueError('未知统计类型')


def history(connect_db, market):
    if market not in MARKETS:
        raise ValueError('未知市场')
    with connect_db() as db:
        db.execute(DDL)
        records = db.execute('SELECT day,source,captured,payload FROM industry_daily '
                             'WHERE market=? ORDER BY day DESC LIMIT 35', (market,)).fetchall()
    series = [(day, src, stamp, json.loads(payload)) for day, src, stamp, payload in records]
    days = []
    for i, (day, src, stamp, rows) in enumerate(series[:30]):
        prior = series[i+1:i+6]
        for key, row in rows.items():
            values = [past.get(key, {}).get('turnover') if provider == src else None
                      for _, provider, _, past in prior]
            amount = row['turnover']
            prev = values[0] if values else None
            row['change'] = amount/prev-1 if amount is not None and prev else None
            row['relative'] = (amount*5/sum(values) if amount is not None and len(values) == 5
                               and None not in values and sum(values) else None)
        days.append(dict(day=day, source=src, captured=stamp, rows=list(rows.values())))
    return dict(market=market, time=MARKETS[market][2], days=days)

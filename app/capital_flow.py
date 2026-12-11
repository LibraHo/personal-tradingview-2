"""Official OpenD money flow and explicitly partial, trade-weighted VWAP."""
import json
import math
import os
import re
import threading
import time
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo

SIZES = ('小单', '中单', '大单', '特大单')
FLOW_FIELDS = {'整体':'in_flow', '主力':'main_in_flow', '特大单':'super_in_flow',
               '大单':'big_in_flow', '中单':'mid_in_flow', '小单':'sml_in_flow'}


_native_flow = _native_batch = _native_minutes = _native_daily = None
if os.getenv('NAS_MARKET_RUST_CAPITAL', '1') != '0':
    try:
        from nasmarket_scan_native import (
            VwapBatch as _native_batch, capital_flow_points as _native_flow,
            vwap_minutes as _native_minutes, vwap_daily as _native_daily,
        )
    except ImportError:
        pass

WRITE_MINUTE = """INSERT INTO classified_vwap_minutes VALUES(?,?,?,?,?,?,?,?,?)
    ON CONFLICT(symbol,config,day,segment,time,size,direction)
    DO UPDATE SET amount=amount+excluded.amount,volume=volume+excluded.volume"""


def finite(value):
    try:
        value = float(value)
        return value if math.isfinite(value) else None
    except (ValueError, TypeError):
        return None


def market_zone(symbol):
    return ZoneInfo('America/New_York' if symbol.startswith('US.') else 'Asia/Shanghai')


def thresholds_for(symbol, values):
    values = values or ((10000,50000,200000) if symbol.startswith('US.') else (40000,200000,1000000))
    if len(values) != 3:
        raise ValueError('请设置三个递增的成交金额门槛')
    values = tuple(finite(v) for v in values)
    if any(v is None or v <= 0 or v > 1e12 for v in values) or not values[0] < values[1] < values[2]:
        raise ValueError('金额门槛须为三个递增的正数，最大 1 万亿')
    return values


def normalize_flow(rows, symbol):
    if _native_flow is not None:
        return _native_flow(rows,market_zone(symbol))
    result = {}
    for row in rows:
        try:
            dt = datetime.fromisoformat(str(row['capital_flow_item_time'])).replace(tzinfo=market_zone(symbol))
        except (KeyError, ValueError):
            continue
        values = {label: finite(row.get(field)) for label, field in FLOW_FIELDS.items()}
        if values['主力'] is None and all(values[k] is not None for k in ('特大单','大单')):
            values['主力'] = values['特大单'] + values['大单']
        stamp = int(dt.timestamp())
        result[stamp] = dict(time=stamp, trade_date=str(dt.date()), values=values)
    return [result[key] for key in sorted(result)]


def regular_time(dt, symbol, session_close=None):
    seconds = dt.hour*3600 + dt.minute*60 + dt.second + dt.microsecond/1e6
    if symbol.startswith('US.'):
        return 570*60 <= seconds <= (session_close or 960)*60
    return 570*60 <= seconds <= 690*60 or 780*60 <= seconds <= 900*60


def reference_snapshot(ticks,symbol):
    parsed = {}
    for row in ticks:
        try:
            sequence = str(row['sequence'])
            if not sequence.isdigit(): continue
            dt = datetime.fromisoformat(str(row['time'])).replace(tzinfo=market_zone(symbol))
            parsed[(str(dt.date()),int(sequence))] = (dt,row)
        except (KeyError, ValueError, TypeError):
            continue
    if not parsed:
        return None,[]
    day = max(k[0] for k in parsed)
    current = [(seq,*parsed[(date,seq)]) for date,seq in sorted(parsed) if date == day]
    return day,current


def write_reference_minutes(db,symbol,config,day,limits,session_close,current,state,exists):
    fresh = [(seq,dt,row) for seq,dt,row in current if seq > int(state['seq'])]
    if fresh and exists and not any(seq == int(state['seq']) for seq,_,_ in current):
        state.update(segment=state['segment']+1,start=None,end=None,gap=1,samples=0,excluded=0)
    for seq,dt,row in fresh:
        state['seq'] = str(seq)
        price, volume, amount = (finite(row.get(k)) for k in ('price','volume','turnover'))
        kind = str(row.get('type','UNKNOWN')).upper()
        # Auction/average-price/cross prints are not continuous price discovery.
        excluded_types = {'AUCTION','AVERAGE_PRICE','DERIVATIVELY_PRICED','DELAY',
                          'EXTENDED_TRADING_HOURS','LATE','NEXT_DAY','CRASH','T',
                          'MARKET_CENTER_CLOSE_PRICE','MARKET_CENTER_OPEN_PRICE',
                          'MARKET_CENTER_OPENING','PRIOR_REFERENCE_PRICE','CONTINGENT',
                          'REOPENINGP_RICED','CLOSING_PRICED','COMPREHENSIVE_DELAY_PRICE'}
        if (not regular_time(dt,symbol,session_close) or kind in excluded_types or
            price is None or volume is None or amount is None or min(price,volume,amount) <= 0):
            state['excluded'] += 1
            continue
        stamp = dt.timestamp()
        state['start'] = stamp if state['start'] is None else min(stamp,state['start'])
        state['end'] = stamp if state['end'] is None else max(stamp,state['end'])
        state['samples'] += 1
        size = SIZES[sum(amount >= limit for limit in limits)]
        side = str(row.get('direction','NONE')).upper()
        side = side if side in {'BUY','SELL'} else 'NEUTRAL'
        # An exact session closing print belongs to the minute just ended.
        closing_minutes = {(session_close or 960)} if symbol.startswith('US.') else {690,900}
        bucket_stamp = stamp-1 if dt.hour*60+dt.minute in closing_minutes and dt.second==dt.microsecond==0 else stamp
        db.execute(WRITE_MINUTE, (symbol,config,day,state['segment'],int(bucket_stamp)//60*60,size,side,amount,volume))


def reference_minutes(rows,day,direction):
    grouped = {}
    for row in rows: grouped.setdefault(row['time'],[]).append(row)
    totals = {size:[0.,0.] for size in ('全部',*SIZES)}
    points = []
    for stamp, entries in grouped.items():
        for row in entries:
            if direction != 'all' and row['direction'] != direction.upper(): continue
            for size in ('全部',row['size']):
                totals[size][0] += row['amount']
                totals[size][1] += row['volume']
        points.append(dict(time=stamp,trade_date=day,
                           values={k:a/v if v else None for k,(a,v) in totals.items()}))
    return points


class ClassifiedVwapStore:
    """Persist minute sums, never call a bounded snapshot a full trading day."""
    def __init__(self, connect_db):
        self.connect_db = connect_db
        self.lock = threading.Lock()

    def ingest(self, symbol, ticks, thresholds=None, direction='all', session_close=None):
        limits = thresholds_for(symbol, thresholds)
        if direction not in {'all','buy','sell'}:
            raise ValueError('成交方向须为 all、buy 或 sell')
        config = json.dumps(dict(v=2,thresholds=limits,close=session_close))
        batch = None
        if _native_batch is not None and (session_close is None or type(session_close) in (int,float)):
            batch = _native_batch(ticks,market_zone(symbol))
            day = batch.day
        else:
            day,current = reference_snapshot(ticks,symbol)
        if day is None:
            with self.lock, self.connect_db() as db:
                exists=db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='classified_vwap_daily_basis'").fetchone()
                daily_points=self.daily_points(db,symbol,limits,direction) if exists else []
            return dict(symbol=symbol, cycle='intraday', points=[], daily_points=daily_points,
                        currency='USD' if symbol.startswith('US.') else 'CNY',price_basis='none',partial=True, sample_count=0,
                        excluded_count=0, gap=False, trade_date=None, coverage_start=None,
                        coverage_end=None, thresholds=limits, direction=direction, source='moomoo OpenD')
        with self.lock, self.connect_db() as db:
            db.executescript('''
                CREATE TABLE IF NOT EXISTS classified_vwap_state(
                  symbol TEXT, config TEXT, day TEXT, seq TEXT, segment INTEGER,
                  start REAL, end REAL, gap INTEGER, samples INTEGER, excluded INTEGER,
                  PRIMARY KEY(symbol,config,day));
                CREATE TABLE IF NOT EXISTS classified_vwap_minutes(
                  symbol TEXT, config TEXT, day TEXT, segment INTEGER, time INTEGER,
                  size TEXT, direction TEXT, amount REAL, volume REAL,
                  PRIMARY KEY(symbol,config,day,segment,time,size,direction));
                CREATE TABLE IF NOT EXISTS classified_vwap_daily_basis(
                  symbol TEXT, thresholds TEXT, day TEXT, config TEXT,
                  PRIMARY KEY(symbol,thresholds,day));
            ''')
            # Separate service instances can receive the same snapshot at the same time.
            db.execute('BEGIN IMMEDIATE')
            old = db.execute('SELECT * FROM classified_vwap_state WHERE symbol=? AND config=? AND day=?',
                             (symbol,config,day)).fetchone()
            state = dict(old) if old else dict(seq='-1',segment=0,start=None,end=None,gap=0,samples=0,excluded=0)
            if batch is not None:
                rows_to_write = batch.classify(state,old is not None,symbol,config,limits,session_close or 960)
                db.executemany(WRITE_MINUTE, rows_to_write)
            else:
                write_reference_minutes(db,symbol,config,day,limits,session_close,current,state,old is not None)
            db.execute('INSERT OR REPLACE INTO classified_vwap_state VALUES(?,?,?,?,?,?,?,?,?,?)',
                       (symbol,config,day,state['seq'],state['segment'],state['start'],state['end'],
                        state['gap'],state['samples'],state['excluded']))
            db.execute('INSERT OR REPLACE INTO classified_vwap_daily_basis VALUES(?,?,?,?)',
                       (symbol,json.dumps(limits),day,config))
            rows = db.execute('''SELECT time,size,direction,amount,volume FROM classified_vwap_minutes
                WHERE symbol=? AND config=? AND day=? AND segment=? ORDER BY time''',
                (symbol,config,day,state['segment'])).fetchall()
            cutoff = str(datetime.fromisoformat(day).date()-timedelta(days=7))
            for table in ('classified_vwap_state','classified_vwap_minutes','classified_vwap_daily_basis'):
                db.execute(f'DELETE FROM {table} WHERE day < ?', (cutoff,))
            daily_points = self.daily_points(db,symbol,limits,direction)
        points = (_native_minutes(rows,day,direction) if _native_minutes is not None
                  else reference_minutes(rows,day,direction))
        return dict(symbol=symbol, cycle='intraday', source='moomoo OpenD', points=points,daily_points=daily_points,
                    trade_date=day, currency='USD' if symbol.startswith('US.') else 'CNY',
                    partial=True, gap=bool(state['gap']), sample_count=state['samples'],
                    excluded_count=state['excluded'], coverage_start=state['start'],
                    coverage_end=state['end'], thresholds=limits, direction=direction,
                    price_basis='none')

    @staticmethod
    def daily_points(db,symbol,limits,direction):
        states=db.execute('''SELECT s.* FROM classified_vwap_state s
            JOIN classified_vwap_daily_basis b ON b.symbol=s.symbol AND b.day=s.day AND b.config=s.config
            WHERE s.symbol=? AND b.thresholds=? AND s.samples>0 ORDER BY s.day''',(symbol,json.dumps(limits))).fetchall()
        days={}
        for state in states:
            try:
                parsed=json.loads(state['config'])
                matches=parsed.get('v')==2 and tuple(parsed['thresholds'])==tuple(limits)
            except (ValueError,TypeError,KeyError): continue
            if matches and (state['day'] not in days or (state['end'] or 0)>(days[state['day']]['end'] or 0)):
                days[state['day']]=state
        points=[]
        for day,state in sorted(days.items()):
            rows=db.execute('''SELECT size,direction,SUM(amount) AS amount,SUM(volume) AS volume
                FROM classified_vwap_minutes WHERE symbol=? AND config=? AND day=? AND segment=?
                GROUP BY size,direction''',(symbol,state['config'],day,state['segment'])).fetchall()
            if _native_daily is not None:
                values,totals = _native_daily(rows,direction)
            else:
                totals={size:dict(amount=0.,volume=0.) for size in ('全部',*SIZES)}
                for row in rows:
                    if direction!='all' and row['direction']!=direction.upper():continue
                    for size in ('全部',row['size']):
                        totals[size]['amount']+=row['amount'];totals[size]['volume']+=row['volume']
                values={k:v['amount']/v['volume'] if v['volume'] else None for k,v in totals.items()}
            points.append(dict(time=int(datetime.fromisoformat(day).replace(tzinfo=market_zone(symbol)).timestamp()),
                trade_date=day,values=values,
                weights=totals,partial=True,sample_count=state['samples'],gap=bool(state['gap']),
                coverage_start=state['start'],coverage_end=state['end']))
        return points


class CapitalFlowService:
    def __init__(self, bridge, connect_db):
        self.bridge = bridge
        self.store = ClassifiedVwapStore(connect_db)
        self.lock = threading.Lock()
        self.cache = {}
        self.calendar_cache = {}

    @staticmethod
    def validate_symbol(symbol):
        symbol = symbol.upper()
        if not re.fullmatch(r'(?:US\.[A-Z][A-Z0-9.]{0,11}|(?:SH|SZ)\.[0-9]{6})',symbol):
            raise ValueError('资金指标支持 A 股及美股股票／ETF')
        return symbol

    def flow(self, symbol, cycle='intraday'):
        symbol = self.validate_symbol(symbol)
        if cycle not in {'intraday','day'}: raise ValueError('资金周期须为 intraday 或 day')
        key = (symbol,cycle)
        with self.lock:
            old = self.cache.get(key)
            now = time.monotonic()
            if old and now-old[0] < 30: return old[1]
            try:
                from .market_flow import quote_result
                with self.bridge.lock:
                    self.bridge.rate_limit()
                    ctx = self.bridge.ensure()
                    rows = quote_result(ctx.get_capital_flow(symbol,period_type='INTRADAY' if cycle=='intraday' else 'DAY'))
                    self.bridge.last_activity = time.monotonic()
                    current_price = None
                    try:
                        self.bridge.rate_limit()
                        snapshots = quote_result(ctx.get_market_snapshot([symbol]))
                        if snapshots:current_price=finite(snapshots[0].get('last_price'))
                    except Exception: pass  # Capital flow remains usable if the quote snapshot is unavailable.
                points = normalize_flow(rows,symbol)
                data = dict(symbol=symbol, cycle=cycle, points=points, source='moomoo OpenD',
                            currency='USD' if symbol.startswith('US.') else 'CNY', stale=False,
                            trade_date=points[-1]['trade_date'] if points else None, read_at=time.time(),current_price=current_price)
                if len(self.cache) >= 16: self.cache.pop(next(iter(self.cache)))
                self.cache[key] = (now,data)
                return data
            except Exception as exc:
                if old:
                    data = dict(old[1], stale=True, error=str(exc)[:220])
                    self.cache[key] = (now,data)
                    return data
                raise

    def vwap(self, symbol, small=None, medium=None, large=None, direction='all'):
        symbol = self.validate_symbol(symbol)
        limits = thresholds_for(symbol,None if all(v is None for v in (small,medium,large)) else (small,medium,large))
        if direction not in {'all','buy','sell'}: raise ValueError('成交方向须为 all、buy 或 sell')
        ticks = self.bridge.ticker_feed.read_ticks(symbol)
        session_close = None
        if symbol.startswith('US.') and ticks:
            day = max(str(t['time'])[:10] for t in ticks)
            with self.lock:
                if day not in self.calendar_cache:
                    with self.bridge.lock:
                        self.bridge.rate_limit()
                        ret,raw = self.bridge.ensure().request_trading_days(market='US',start=day,end=day)
                        self.bridge.last_activity = time.monotonic()
                    if ret != 0: raise ValueError('交易日历读取失败：'+str(raw)[:180])
                    rows = raw.to_dict('records') if hasattr(raw,'to_dict') else raw
                    if not isinstance(rows,list): raise ValueError('交易日历返回格式无法识别')
                    match = next((r for r in rows if str(r.get('time'))==day),None)
                    if not match or str(match.get('trade_date_type')) not in {'WHOLE','MORNING'}:
                        raise ValueError('无法确认该美股交易日的交易时段，暂不计算分类 VWAP')
                    if len(self.calendar_cache) >= 16: self.calendar_cache.pop(next(iter(self.calendar_cache)))
                    self.calendar_cache[day] = 780 if str(match['trade_date_type'])=='MORNING' else 960
                session_close = self.calendar_cache[day]
        result=self.store.ingest(symbol,ticks,limits,direction,session_close)
        latest=max(ticks,key=lambda row:(str(row['time']),int(row['sequence'])),default=None)
        result['current_price']=finite(latest['price']) if latest else None
        result['price_asof']=str(latest['time']) if latest else None
        return result

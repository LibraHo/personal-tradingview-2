"""Replay exchange sessions, completed reference bars and plan series against frozen V1."""
from datetime import date, datetime, time, timedelta
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch
from zoneinfo import ZoneInfo


def digest(obj):
    return sha256(json.dumps(obj,separators=(',',':'),ensure_ascii=False).encode()).hexdigest()


def fixture(market, calendar):
    zone = ZoneInfo('America/New_York' if market=='US' else 'Asia/Shanghai')
    rows = []
    first = date.fromisoformat(min(calendar))
    for day in [(first-timedelta(days=8)).isoformat(),*sorted(calendar)]:
        for clock in ('04:00','09:30','09:35','11:30','12:00','12:30','13:00','14:00',
                      '14:30','14:55','15:00','15:30','15:55','16:00','19:55','20:00'):
            t = int(datetime.combine(date.fromisoformat(day),time.fromisoformat(clock),zone).timestamp())
            session = ('pre' if clock<'09:30' else 'overnight' if clock>='20:00' else 'post'
                       if clock>=('16:00' if market=='US' else '15:00') else 'regular')
            for label in ('start','end'):
                i = len(rows)
                rows.append(dict(id=i,time=t,trade_date=day,bar_label=label,session=session,
                                 mode='regular' if label=='start' else 'extended',
                                 low=9,high=12,close=10+i%2,volume=100))
    return rows


def replay(native):
    from app import plan_daily as daily, plan_tracking as track
    from contextlib import ExitStack
    calendars = [
        {'2026-03-10':'WHOLE','2026-03-09':'WHOLE','2026-03-06':'WHOLE'},
        {'2026-10-30':'MORNING','2026-11-02':'AFTERNOON','2026-11-03':'WHOLE'},
        {'2026-11-30':'WHOLE','2026-11-27':'MORNING','2026-11-26':'CLOSED','2026-12-01':'WHOLE'},
        {'2020-12-31':'MORNING','2021-01-01':'CLOSED','2021-01-04':'WHOLE'},
    ]
    def required(fn):
        def call(*args):
            result = fn(*args)
            if result is None:
                raise AssertionError(f'{fn.__name__} returned to the legacy path for a canonical case')
            return result
        return call
    output = {}
    with ExitStack() as stack:
        if native:
            for module,names in ((daily,('_native_session','_native_reference','_native_outcome')),(track,('_native_slots','_native_series','_native_outcome','_native_summary'))):
                for name in names:
                    stack.enter_context(patch.object(module,name,required(getattr(module,name))))
        stack.enter_context(patch('app.ledger.now',return_value='2026-01-01T00:00:00+00:00'))
        for market in ('US','CN'):
            for i, calendar in enumerate(calendars):
                rows = fixture(market,calendar)
                for period in ('1m','5m','15m','30m','60m','120m','240m','1d','1w','1mo'):
                    key = f'{market}-{i}-{period}'
                    slots = track.slots(market,period,calendar)
                    sessions = [daily.session(market,day,kind) for day,kind in calendar.items()]
                    slices = []
                    for day in calendar:
                        for sample in (rows,rows[::7],rows[:2],[]):
                            part = daily.reference_slice(sample,period,market,calendar,day)
                            slices.append([r['id'] for r in part])
                    index = []
                    for mode in ('regular','extended','all'):
                        # Include duplicate timestamps and exercise stable sorting independently of date order.
                        series = track.Series(market,period,slots,rows[::-1],mode)
                        index.append([series.ends,[r['id'] for r in series.bars],
                                      [(k,r['id']) for k,r in series.by_end.items()],series.grid_ends])
                    version = dict(id='replay',revision=1,symbol='US.TEST' if market=='US' else 'SH.600000',
                                   side='BUY',updated_at='2019-01-01T00:00:00+00:00',stop=9,
                                   details={'levels':{'take_profit':12},'risk':{'defense_reference':{
                                       'period':period,'condition':{'source':'SMA','params':{'period':2},'line':'main'}}}})
                    observations = [track.observe(market,version,slot,period,series,series,slot[0]-60)
                                    for slot in (slots[0],slots[-1])]
                    last_day = max(calendar)
                    daily_rows = []
                    for side in ('BUY','SELL'):
                        fixed = {**version,'side':side,'details':{'levels':{'take_profit':11}}}
                        daily_rows.append(daily.observation(fixed,market,last_day,calendar,rows[-1],[],None))
                        daily_rows.append(daily.observation({**fixed,'updated_at':last_day+'T20:01:00+00:00'},
                                                           market,last_day,calendar,rows[-1],[],None))
                    # An unknown hit remains unknown until at least one candle confirms a hit.
                    missing = track.observe(market,version,slots[-1],period,None,None,None)
                    history = [observations[-1],missing,observations[0]]
                    summary = track.summarize(history)
                    output[key] = [digest(sessions),digest(slots),digest(slices),digest(index),
                                   digest(observations),digest(daily_rows),digest(summary),digest(history)]

    return output


class PlanCalendarParity(unittest.TestCase):
    def test_reference_and_bar_index_replay(self):
        from app import plan_daily
        if plan_daily._native_series is None:
            self.skipTest('native plan calendar is disabled')
        root = Path(__file__).resolve().parents[1]
        def run(directory,native):
            env = dict(os.environ,NAS_MARKET_RUST_PLAN_CALENDAR=str(int(native)),
                       BROKER_PROVIDER='disabled',MARKET_DATA_PROVIDER='disabled',
                       PYTHONPATH=os.pathsep.join((str(directory),os.getenv('PYTHONPATH',''))))
            return json.loads(subprocess.check_output([sys.executable,str(Path(__file__).resolve()),str(int(native))],
                                                      env=env,cwd=directory))
        v1 = run(os.getenv('NAS_MARKET_V1_REFERENCE',root),False)
        v2 = run(root,True)
        self.assertEqual(len(v2),80)
        for key in v1:
            with self.subTest(case=key):
                self.assertEqual(v1[key],v2[key])

    def test_reference_cutoff_boundary_and_observation_prices(self):
        from app import plan_daily as daily, plan_tracking as track
        if not daily._native_outcome:
            self.skipTest('native plan observation is disabled')
        day = '2026-11-27'
        cal = {day:'MORNING'}
        opening,cutoff = daily.session('US',day,'MORNING')
        at = lambda t,mode:dict(time=t,trade_date=day,mode=mode)
        for t,mode,keep in ((cutoff-900,'extended',True),(cutoff-899,'extended',False),
                            (cutoff-899,'regular',True),(cutoff-901,'regular',False),
                            (cutoff,'regular',False)):
            row = at(t,mode)
            self.assertEqual(daily.reference_slice([row],'15m','US',cal,day),[row] if keep else [])
        cfg = dict(id='test',revision=1,symbol='US.TEST',side='BUY',updated_at='2026-01-01T00:00:00+00:00',
                   stop=2**53+1,details={'levels':{'take_profit':2**53+3}})
        end = int(cutoff)
        slot = (int(opening),end,day)
        from types import SimpleNamespace
        for low,close,high in [(2**53+1,2**53+2,2**53+3),(0,1,2), (float('nan'),1,2),
                               (None,1,2),(3,2,1),(1,float('inf'),2)]:
            obj = SimpleNamespace(by_end={end:dict(low=low,close=close,high=high)})
            with patch('app.ledger.now',return_value='stamp'):
                row = track.observe('US',cfg,slot,'1d',obj,None,None)
            if low == 2**53+1:
                self.assertEqual((row['low'],row['close'],row['high']),(low,close,high))
                self.assertEqual((row['stop_hit'],row['profit_hit'],row['error']),(True,True,None))
            else:
                self.assertEqual((row['low'],row['close'],row['high']),(None,None,None))
                self.assertEqual((row['stop_hit'],row['profit_hit'],row['error']),
                                 (None,None,'缺少已收盘的有效行情'))

    def test_original_rows_and_legacy_date_and_period_forms(self):
        from app import plan_daily as daily, plan_tracking as track
        day = '2026-03-09'
        dates = {day:'WHOLE'}
        row = dict(time=12,trade_date=day)
        self.assertIs(daily.reference_slice([row],'1d','CN',dates,day)[0],row)
        series = track.Series('CN','1d',track.slots('CN','1d',dates),[row],'regular')
        self.assertIs(series.bars[0],row)
        self.assertIs(next(iter(series.by_end.values())),row)
        self.assertEqual(daily.session('CN','20260309','WHOLE'),daily.session('CN',day,'WHOLE'))
        self.assertEqual(len(track.slots('CN','0240m',dates)),2)
        with self.assertRaises(ValueError):
            daily.session('CN','2026- 3-09','WHOLE')
        with self.assertRaises(IndexError):
            track.Series('CN','5m',[],[row],'regular')


if __name__ == '__main__':
    print(json.dumps(replay(bool(int(sys.argv[1])))))

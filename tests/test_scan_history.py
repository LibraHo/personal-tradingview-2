import asyncio
from datetime import datetime,timedelta
from types import SimpleNamespace
from unittest import IsolatedAsyncioTestCase
from unittest.mock import AsyncMock, patch

from app.monitor_sessions import ZONES
from app.scan_engine import HistoryShortage,evaluate
from app.scan_history import due_close
from app.scan_service import ScanService


def clock(day,h,m=0):
    return int(datetime.fromisoformat(day).replace(hour=h,minute=m,tzinfo=ZONES['CN']).timestamp())


DAYS={f'2026-12-{d:02}':'WHOLE' for d in (1,2,3,4,7,8,9,10,11)}
NOW=clock('2026-12-08',15,2)
CODE='SZ.159869'
BARS=[dict(time=clock(day,h,m),open=10,close=11,high=12,low=9,volume=100,bar_label='end',observed_at=NOW)
      for day in DAYS if day<='2026-12-08' for h,m in ((10,0),(10,30),(11,0),(11,30),(13,30),(14,0),(14,30),(15,0))]
RULE={'left':{'name':'MACD','line':'macd'},'op':'cross_above','right':{'name':'MACD','line':'signal'}}
PLAN={'rules':[RULE],'periods':['30m'],'live':False,'lookback':1}


class AdaptiveScanTests(IsolatedAsyncioTestCase):
    def setup_service(self,cache,tail=()):
        self.source=SimpleNamespace(connect_db=None,read_bars=lambda *a:cache,read_scan_bars=lambda *a:cache,
            scan_tail=AsyncMock(return_value={'bars':list(tail)}),sync_state=lambda key:(5,NOW,NOW),
            older_bars=AsyncMock(),older_history_page=AsyncMock())
        service=ScanService(self.source,None)
        service.calendar=SimpleNamespace(days=lambda symbol:DAYS)
        return service

    async def test_closed_cache_and_exact_native_deficit(self):
        service=self.setup_service(BARS[-24:])
        with patch('time.time',return_value=NOW):
            rows=await service.load(CODE,'30m')
            async def older(symbol,period,mode,before,limit,**kwargs):
                self.assertEqual(limit,12)
                page=[bar for bar in BARS if bar['time']<before][-limit:]
                return dict(bars=page,next_before=page[0]['time'],has_more=False)
            self.source.older_history_page.side_effect=older
            result=await service.evaluate_history({'30m':rows},PLAN,'30m',None,CODE)
            self.assertTrue(result[-1]['valid'])
            self.assertEqual(len(rows),36)
            await service.evaluate_history({'30m':rows},PLAN,'30m',None,CODE)
        self.source.scan_tail.assert_not_awaited()
        self.source.older_history_page.assert_awaited_once()

    async def test_live_preview_cannot_cover_missing_close_and_preclose_snapshot(self):
        now=clock('2026-12-08',14,36)
        current=[{**b,'observed_at':now} for b in BARS if b['time']<=clock('2026-12-08',15)]
        with patch('time.time',return_value=now):
            for previous in ([],[{**current[-2],'observed_at':current[-2]['time']-1}]):
                cache=current[:-2]+previous+current[-1:]
                service=self.setup_service(cache,cache)
                with self.assertRaisesRegex(ValueError,'14:30'):
                    await service.load(CODE,'30m',live=True)
                self.assertTrue(self.source.scan_tail.await_count)
                self.source.scan_tail.return_value={'bars':current[-2:]}
                self.assertTrue(await service.load(CODE,'30m',live=True))
                self.source.older_history_page.assert_not_awaited()

    async def test_exhausted_history_and_deadline(self):
        service=self.setup_service(BARS[-8:])
        with patch('time.time',return_value=NOW):
            rows=await service.load(CODE,'30m',session_end=NOW+5)
            self.source.older_history_page.return_value=dict(bars=[],next_before=rows.cursor,has_more=False)
            with self.assertRaisesRegex(ValueError,'至少需要 36 根，当前可用 8 根'):
                await service.evaluate_history({'30m':rows},PLAN,'30m',None,CODE)
        with patch('time.time',return_value=NOW+5),self.assertRaisesRegex(ValueError,'结束时间'):
            await service.evaluate_history({'30m':rows},PLAN,'30m',None,CODE)

    def test_offsets_window_lookback_and_mixed_period_asof(self):
        rows=[{**b,'confirmed':True,'close_time':b['time']} for b in BARS]
        r={**RULE,'offset':2,'window':3,'temporal':'all','left':{**RULE['left'],'offset':1}}
        plan={**PLAN,'rules':[r],'lookback':4}
        with self.assertRaises(HistoryShortage) as caught:
            evaluate({'30m':rows[-43:]},plan,'30m',strict=True)
        self.assertEqual(caught.exception.needed,44)
        self.assertEqual(len(evaluate({'30m':rows[-44:]},plan,'30m',strict=True)),4)
        plan={**PLAN,'rules':[{**RULE,'period':'60m'}]}
        future={**rows[-1],'time':NOW+3600,'close_time':NOW+3600,'confirmed':False}
        with self.assertRaises(HistoryShortage) as caught:
            evaluate({'30m':rows,'60m':rows[-35:]+[future]},plan,'30m',strict=True)
        self.assertEqual(caught.exception.period,'60m')

    def test_expected_session_boundaries(self):
        for check,expected in [(clock('2026-12-08',9,40),clock('2026-12-07',15)),
                               (clock('2026-12-08',13,20),clock('2026-12-08',11,30)),
                               (clock('2026-12-08',15),clock('2026-12-08',15))]:
            self.assertEqual(due_close(DAYS,CODE,'30m','regular',check),expected)
        self.assertEqual(due_close(DAYS,CODE,'1w','regular',NOW),clock('2026-12-04',15))

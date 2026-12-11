"""Compare cached range proofs, paging budgets and refresh receipts with frozen V1."""
import asyncio
from concurrent.futures import ThreadPoolExecutor
import importlib
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

from app import main
from test_order_preview_parity import legacy


class HistoryCoverageParity(unittest.TestCase):
    def test_windows_share_inflight_work_and_failed_fetches_can_retry(self):
        old = importlib.import_module(legacy().__package__ + '.main')
        now = 1773054000
        async def replay(module, path):
            calls, results = [], []
            reject = False
            def provider(key, days, end):
                calls.append((key,days,str(end)))
                if reject:
                    raise RuntimeError('离线回放')
                return 0
            with (patch.object(module,'DB',str(path)), patch.object(module,'fetch_locks',{}),
                  patch.object(module.time,'time',return_value=now), patch.object(module.market_data,'history',side_effect=provider)):
                module.init_db()
                for symbol in ('US.MSFT','SH.600000'):
                    key = (symbol,'15m','regular')
                    window = module.bars_window.__wrapped__
                    async def capture(start,end,series=key):
                        try:
                            return await window(*series,start,end)
                        except module.HTTPException as exc:
                            return exc.status_code,exc.detail
                    for start,end in [(now-3*86400,now),(now-3600,now),(now-31*86400,now),
                                      (now-32*86400,now),(now,now),(now,now+86401),(-10**48,now)]:
                        results.extend(await asyncio.gather(capture(start,end),capture(start,end)))
                    results.append(await capture(now-3600,now,('bad','bad','bad')))
                    reject = True
                    results.append(await capture(now-90*86400,now-89*86400))
                    reject = False
                    results.append(await capture(now-90*86400,now-89*86400))
                    for cursor in (0,10**48,1,now+86401):
                        try:
                            results.append(await module.older_history_page.__wrapped__(*key,cursor,10**60))
                        except module.HTTPException as exc:
                            results.append((exc.status_code,exc.detail))
            return results,calls
        with tempfile.TemporaryDirectory() as folder:
            reference = asyncio.run(replay(old,Path(folder)/'v1'))
            actual = asyncio.run(replay(main,Path(folder)/'v2'))
            self.assertEqual(actual,reference)
            # Two distinct windows per market, and a failed window followed by one successful retry.
            self.assertEqual(len(actual[1]),8)

    def test_sqlite_checkpoints_and_history_page_responses(self):
        old = importlib.import_module(legacy().__package__ + '.main')
        now = 1773054000  # immediately after the New York spring clock change
        def replay(module,path):
            observed = []
            requests = []
            def provider(key,days,last):
                requests.append((key,days,str(last)))
                return 0
            with (patch.object(module,'DB',str(path)), patch.object(module,'scope_for',return_value='synthetic/stable'),
                  patch.object(module.time,'time',return_value=now), patch.object(module.market_data,'history',side_effect=provider)):
                module.init_db()
                for symbol in ('US.AAPL','SH.600000'):
                    for period in ('1m','5m','15m','60m','240m','1d','1w','1mo'):
                        mode = 'regular' if symbol.startswith('SH') or period in ('1d','1w','1mo') else 'extended'
                        key = (symbol,period,mode)
                        before = now-12*86400
                        base = before-30*86400
                        module.remember_history_window(key,base-500,base)
                        observed.append(module.sync_state(key))
                        for days in (5,3,77):
                            module.save_sync_state(key,days)
                            observed.append(module.sync_state(key))
                        for scan, expansion, limit in ((False,1,10),(True,2,43),(True,1,2000)):
                            cursor = before
                            for _ in range(2):
                                value=asyncio.run(module.older_history_page.__wrapped__(symbol,period,mode,cursor,limit,
                                                                                         scan=scan,expansion=expansion))
                                observed.append(value)
                                cursor=value['next_before']
                        with sqlite3.connect(path) as db:
                            db.execute('UPDATE history_windows SET checked=?', (now-3*86400,))
                with sqlite3.connect(path) as db:
                    windows=list(db.execute('SELECT * FROM history_windows ORDER BY 1,2,3,4,5,6'))
                    receipts=list(db.execute('SELECT * FROM cache_sync ORDER BY 1,2,3,4'))
            return json.dumps([observed,requests,windows,receipts])
        with tempfile.TemporaryDirectory() as temp:
            self.assertEqual(replay(old,Path(temp)/'v1.db'),replay(main,Path(temp)/'v2.db'))

    def test_overlapping_windows_and_concurrent_refreshes(self):
        with tempfile.TemporaryDirectory() as temp, patch.object(main,'DB',str(Path(temp)/'history.db')):
            main.init_db()
            cache = main.native_cache
            key = ('fixture','US.AAPL','5m','regular')
            def save(days):
                cache.save_sync_state(main.DB,key,days,float(days),cache.database_error)
            with ThreadPoolExecutor(max_workers=8) as pool:
                list(pool.map(save,[5,10,100,30,3,12]*5))
            self.assertEqual(cache.sync_state(main.DB,key,cache.database_error)[1],100)
            for start,end,checked in [(2,5,10),(3,9,9),(0,7,5),(11,14,20)]:
                cache.remember_window(main.DB,key,start,end,checked,cache.database_error)
            def covers(start,end,cutoff):
                return cache.covering_start(main.DB,key,start,end,cutoff,cache.database_error)
            self.assertEqual(covers(4,5,0),0)
            self.assertEqual(covers(4,5,5),2)
            self.assertEqual(covers(4,8,5),3)
            self.assertIsNone(covers(5,11,0))
            self.assertIsNone(covers(4,5,10))
            self.assertIsNone(cache.covering_start(main.DB,('other',*key[1:]),4,5,0,cache.database_error))

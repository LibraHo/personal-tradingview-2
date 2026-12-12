import sqlite3
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path

from app.capital_flow import CapitalFlowService, ClassifiedVwapStore, normalize_flow, thresholds_for
from types import SimpleNamespace
from unittest.mock import Mock
import threading


def tick(seq, time='2026-11-27 09:31:01', price=100, volume=10, direction='BUY', kind='UNKNOWN'):
    return dict(sequence=str(seq), time=time, price=price, volume=volume,
                turnover=price*volume, direction=direction, type=kind)


class CapitalFlowTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path = Path(self.tmp.name)/'funds.db'

        @contextmanager
        def connect():
            db = sqlite3.connect(self.path)
            try:
                db.row_factory = sqlite3.Row
                yield db
                db.commit()
            finally:
                db.close()
        self.connect = connect
        self.store = ClassifiedVwapStore(connect)

    def test_official_fields_keep_missing_values_and_use_market_timezone(self):
        rows = normalize_flow([dict(capital_flow_item_time='2026-11-27 09:31:00',
                 super_in_flow=2, big_in_flow=3, mid_in_flow='N/A', sml_in_flow=0,
                 in_flow=5, main_in_flow='N/A')], 'US.AAPL')
        self.assertEqual(rows[0]['time'], 1795789860)
        self.assertEqual(rows[0]['values']['主力'], 5)
        self.assertIsNone(rows[0]['values']['中单'])
        self.assertEqual(rows[0]['values']['小单'], 0)

    def test_thresholds_are_currency_specific_and_strictly_increasing(self):
        self.assertEqual(thresholds_for('SH.600519', None), (40000,200000,1000000))
        self.assertEqual(thresholds_for('US.AAPL', None), (10000,50000,200000))
        for invalid in [(1,1,2),(0,2,3),(1,float('nan'),3)]:
            with self.assertRaises(ValueError): thresholds_for('US.AAPL', invalid)

    def test_classification_uses_amount_but_vwap_weights_shares(self):
        rows=[tick(1,price=100,volume=10),tick(2,price=200,volume=10),
              tick(3,price=100,volume=400),tick(4,price=100,volume=2000),
              tick(5,price=100,volume=10000)]
        result=self.store.ingest('SH.600519', rows)
        values=result['points'][-1]['values']
        self.assertEqual(values['小单'],150)
        self.assertEqual(values['中单'],100)
        self.assertEqual(values['大单'],100)
        self.assertEqual(values['特大单'],100)
        self.assertEqual(result['sample_count'],5)
        self.assertTrue(result['partial'])

    def test_overlap_and_process_restart_do_not_duplicate(self):
        a,b,c=tick(1),tick(2,volume=20),tick(3,price=200)
        self.store.ingest('US.AAPL',[a,b])
        result=ClassifiedVwapStore(self.connect).ingest('US.AAPL',[b,c])
        self.assertEqual(result['sample_count'],3)
        self.assertAlmostEqual(result['points'][-1]['values']['全部'],125)
        self.assertFalse(result['gap'])

    def test_snapshot_gap_starts_new_segment(self):
        self.store.ingest('US.AAPL',[tick(1),tick(2)])
        result=self.store.ingest('US.AAPL',[tick(20,price=200)])
        self.assertTrue(result['gap'])
        self.assertEqual(result['sample_count'],1)
        self.assertEqual(result['points'][-1]['values']['全部'],200)

    def test_empty_snapshot_preserves_saved_daily_history(self):
        self.assertEqual(self.store.ingest('US.AAPL',[])['daily_points'],[])
        self.store.ingest('US.AAPL',[tick(1)])
        result=ClassifiedVwapStore(self.connect).ingest('US.AAPL',[])
        self.assertEqual(result['points'],[])
        self.assertEqual(result['daily_points'][0]['values']['全部'],100)
        self.assertEqual(result['currency'],'USD')

    def test_invalid_direction_is_rejected_before_ticks_or_storage(self):
        connect = Mock(side_effect=AssertionError('unexpected database access'))
        store = ClassifiedVwapStore(connect)
        with self.assertRaisesRegex(ValueError, '成交方向'):
            store.ingest('US.AAPL', None, direction='BUY')
        with self.assertRaisesRegex(ValueError, '金额门槛'):
            store.ingest('US.AAPL', None, thresholds=(2, 1, 3), direction='invalid')
        connect.assert_not_called()

    def test_direction_switch_reprojects_one_v1_checkpoint(self):
        import json
        rows = [tick(1), tick(2, price=300, direction='SELL')]
        for direction, price in [('buy', 100), ('sell', 300), ('all', 200)]:
            result = self.store.ingest('US.AAPL', rows, direction=direction, session_close=780)
            self.assertEqual(result['sample_count'], 2)
            self.assertEqual(result['points'][-1]['values']['全部'], price)
            self.assertEqual(result['daily_points'][-1]['values']['全部'], price)
        with self.connect() as db:
            configs = [row[0] for row in db.execute('SELECT config FROM classified_vwap_state')]
        self.assertEqual(configs, [json.dumps(dict(v=2, thresholds=(10000., 50000., 200000.), close=780))])

    def test_direction_filter_and_auction_offhours_exclusion(self):
        rows=[tick(1,direction='BUY'),tick(2,price=200,direction='SELL'),
              tick(3,price=300,direction='NEUTRAL'),
              tick(4,price=400,kind='AUCTION'),
              tick(5,time='2026-11-27 18:00:01')]
        result=self.store.ingest('US.AAPL',rows,direction='sell')
        self.assertEqual(result['sample_count'],3)
        self.assertEqual(result['excluded_count'],2)
        self.assertEqual(result['points'][-1]['values']['全部'],200)
        self.assertEqual(self.store.ingest('US.AAPL',rows,direction='buy')['sample_count'],3)

    def test_new_day_resets_and_missing_side_stays_missing(self):
        self.store.ingest('US.AAPL',[tick(1)])
        result=self.store.ingest('US.AAPL',[tick(1,time='2026-11-30 09:31:01')],direction='sell')
        self.assertEqual(result['trade_date'],'2026-11-30')
        self.assertIsNone(result['points'][-1]['values']['全部'])

    def test_invalid_fields_are_not_fabricated(self):
        row=tick(1);row['turnover']=float('nan')
        result=self.store.ingest('US.AAPL',[row])
        self.assertEqual(result['sample_count'],0)
        self.assertEqual(result['points'],[])

    def test_automatic_matching_is_not_an_auction(self):
        result=self.store.ingest('US.AAPL',[tick(1,kind='AUTO_MATCH')])
        self.assertEqual(result['sample_count'],1)

    def test_seconds_after_session_close_are_excluded(self):
        for symbol,clock in [('US.AAPL','16:00:30'),('SH.600519','15:00:30'),('SZ.000001','11:30:30')]:
            result=self.store.ingest(symbol,[tick(1,time='2026-11-27 '+clock)])
            self.assertEqual(result['sample_count'],0)

    def test_half_day_close_and_exact_closing_print_bucket(self):
        result=self.store.ingest('US.AAPL',[tick(1,time='2026-11-27 13:00:00'),
                                          tick(2,time='2026-11-27 13:00:00.100')],session_close=780)
        self.assertEqual(result['sample_count'],1)
        self.assertEqual(result['excluded_count'],1)
        self.assertEqual(result['points'][-1]['time'],1795802340)

    def test_service_uses_and_caches_real_trading_day_type(self):
        frame=[{'time':'2026-11-27','trade_date_type':'MORNING'}]
        ctx=SimpleNamespace(request_trading_days=Mock(return_value=(0,frame)))
        bridge=SimpleNamespace(lock=threading.Lock(),rate_limit=lambda:None,ensure=lambda:ctx,
                               ticker_feed=SimpleNamespace(read_ticks=lambda _: [tick(1,time='2026-11-27 13:00:00.100')]))
        service=CapitalFlowService(bridge,self.connect)
        self.assertEqual(service.vwap('US.AAPL')['sample_count'],0)
        self.assertEqual(service.vwap('US.AAPL')['excluded_count'],1)
        ctx.request_trading_days.assert_called_once_with(market='US',start='2026-11-27',end='2026-11-27')

    def test_saved_daily_vwap_keeps_amount_and_volume_for_higher_periods(self):
        self.store.ingest('SH.600519',[tick(1,time='2026-11-26 09:31:00',price=100,volume=10)])
        result=self.store.ingest('SH.600519',[tick(1,time='2026-11-27 09:31:00',price=200,volume=30)])
        daily=result['daily_points']
        self.assertEqual([p['trade_date'] for p in daily],['2026-11-26','2026-11-27'])
        self.assertEqual([p['values']['全部'] for p in daily],[100,200])
        self.assertEqual(daily[-1]['weights']['全部'],{'amount':6000,'volume':30})

    def test_daily_uses_the_confirmed_session_filter_not_older_longer_coverage(self):
        rows=[tick(1,time='2026-11-27 12:00:00',price=100),tick(2,time='2026-11-27 14:00:00',price=900)]
        self.store.ingest('US.AAPL',rows,session_close=960)
        result=self.store.ingest('US.AAPL',rows,session_close=780)
        self.assertEqual(result['daily_points'][-1]['values']['全部'],100)


if __name__=='__main__': unittest.main()

"""Replay strategy decisions against V1 and compare every call to the order gateway."""
import tempfile
import importlib
import unittest
from datetime import datetime, timezone
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

from app import strategy_execution, trading
from test_order_preview_parity import legacy
from test_trading import FakeBroker


class StrategyOrderParity(unittest.TestCase):
    def test_decisions_gateway_calls_and_quote_invalidation(self):
        clock = 1700000000
        v1 = importlib.import_module(legacy().__package__ + '.strategy_execution')
        code = 'US.SNDK'
        rules = dict(flat_only=True, qty=7, sell_percent=50, session='RTH',
                     max_deviation=2, offset_percent=.05, protection={'percent': 2})
        held = dict(code=code, qty='13.01', can_sell_qty='11.9')

        def replay(module, *, side='BUY', signal=None, settings=None, orders=(), positions=(),
                   last=100, state='AFTERNOON', stamp=None, age=0, expires=30, expire_in_preview=False):
            arm = dict(acc_id='001234567890123456789', env='SIMULATE', expires=clock + expires)
            record = Mock()
            fresh = stamp or datetime.fromtimestamp(clock-age, timezone.utc).isoformat()
            record.broker.orders.return_value = orders
            record.broker.positions.return_value = positions
            record.quote.return_value = dict(last_price=last, market_state=state, update_time=fresh)
            record.quote_cache = {code: 'stale', 'US.OTHER': 'retain'}

            def preview(owner, payload):
                if expire_in_preview:
                    arm['expires'] = clock
                return {'preview_id': 'fixture-preview'}
            record.preview.side_effect = preview
            record.commit.return_value = {'state': 'fixture-receipt'}
            with patch('time.time', return_value=clock), patch('uuid.uuid4', return_value='fixture-uuid'):
                try:
                    result = module.execute_strategy(record, 'owner', {
                        'symbol': code, 'execution': rules | (settings or {})}, side,
                        {'close': 100} if signal is None else signal, arm)
                except Exception as exc:
                    result = (type(exc).__name__, str(exc))
            return result, record.mock_calls, record.quote_cache

        cases = [dict(), dict(side='SELL', positions=[held]), dict(expires=0),
                 dict(expire_in_preview=True), dict(side='sell'), dict(side=[]), dict(signal={}),
                 dict(signal={'adjustment': 'qfq', 'close': 100}),
                 dict(signal={'adjustment': 'qfq', 'close': 5, 'execution_close': 100}),
                 dict(positions=[held]), dict(positions=[held], settings={'flat_only': False}),
                 dict(side='SELL'), dict(side='SELL', positions=[held], settings={'sell_percent': 2}),
                 dict(settings={'qty': 0}), dict(settings={'session': 'ALL'}), dict(state='PRE_MARKET'),
                 dict(stamp='bad-date'), dict(stamp='2023-11-14 17:13:20'), dict(last=103),
                 dict(settings={'offset_percent': 2.01}), dict(settings={'protection': None}),
                 dict(orders=[dict(code=code,order_status='FILLED_ALL')]),
                 dict(orders=[dict(code='HK.OTHER',order_status='SUBMITTING')])]
        cases += [dict(signal={'close': v}) for v in (None, '100', True, -1, 0, float('nan'),float('inf'))]
        cases += [dict(orders=[dict(code=code, order_status=s)]) for s in sorted(trading.ACTIVE)]
        cases += [dict(age=a) for a in (-2.001, -2, 15, 15.001)]
        cases += [dict(signal={'close': p}, side=s, last=str(p), settings={'flat_only':False,
                  'offset_percent': offset}, positions=[held]) for s in ('BUY','SELL')
                  for p in (.0001, .78999, .99999, 1, 99.99000000001, 100)
                  for offset in (0, .001, .05)]
        for index, case in enumerate(cases):
            with self.subTest(index=index, inputs=case):
                self.assertEqual(replay(strategy_execution, **case), replay(v1, **case))

    def test_unknown_acknowledgement(self):
        old = legacy()
        op_id = 'fixture-uuid'

        def replay(module, source, row, confirmation):
            with tempfile.TemporaryDirectory() as directory:
                engine = module.TradeEngine(Path(directory) / 'journal.db', FakeBroker())
                engine.config = SimpleNamespace(source_id=source)
                if row:
                    with engine.db() as db:
                        db.execute("INSERT INTO operations VALUES (?, ?, ?, ?, ?, ?, ?)",
                                   (op_id, 'owner', 'PLACE', '{}', row['state'], None, row.get('created', 0)))
                with patch('time.time', return_value=100):
                    try:
                        result = engine.acknowledge_unknown(op_id, confirmation)
                    except Exception as exc:
                        result = type(exc).__name__, str(exc)
                return result, engine.operation(op_id)

        for source in ('opend','another'):
            for row in (None, {'state':'CONFIRMED'}, {'state':'UNKNOWN','created':40.001},
                        {'state':'UNKNOWN','created':40}, {'state':'UNKNOWN','created':1}):
                for confirmation in ('',f'已在moomoo核对 {op_id}',f'已在券商核对 {op_id}'):
                    with self.subTest(source=source, row=row, confirmation=confirmation):
                        self.assertEqual(replay(old,source,row,confirmation),replay(trading,source,row,confirmation))

"""Compare OpenD journal inputs to the frozen V1 implementation without a broker."""
from datetime import date
from decimal import Decimal
import importlib.util
import math
import os
from pathlib import Path
import unittest

from app import opend_broker as current


def outcome(function, *args):
    try:
        result = function(*args)
        return 'ok', repr(result)
    except Exception as error:
        return type(error).__name__, str(error)


class BrokerArchiveParityTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            raise unittest.SkipTest('requires frozen OpenD adapter')
        path = Path(root, 'app/opend_broker.py')
        spec = importlib.util.spec_from_file_location('app._reference_broker_archive', path)
        cls.prior = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.prior)

    def compare(self, name, *args):
        self.assertEqual(outcome(getattr(current, name), *args),
                         outcome(getattr(self.prior, name), *args), (name, args))

    def test_positions_and_option_identity(self):
        for code in ('US.A', 'US.BRK.B', 'US.BRK.B260101C123000', 'US.A260229P1', 'US.A240229P1',
                     'US.A240229P０１', 'US.A２４０２２９P１', 'US.A260101C0', 'US.ABC--.2',
                     'US.A1234567890123456', 'HK.00700', '', None, True, 7):
            for owner in (None, '', 'US.X', 'US.9', 7):
                row = dict(code=code, stock_owner=owner, position_side='SHORT', qty=Decimal('1.125'),
                           average_cost='8.30', cost_price_valid=True, cost_price=12)
                self.compare('instrument', row)
                self.compare('position', row)
        for qty in (None, True, ' ３.５ ', '', 'inf', float('nan'), 10**400, -0., -3, Decimal('NaN')):
            for avg, valid in ((None, False), (None, True), (0, True), ('inf', True)):
                self.compare('position', dict(code='US.B', qty=qty, position_side='SHORT',
                                               average_cost=avg, cost_price_valid=valid, cost_price='4.5'))

    def test_execution_status_identifiers_and_exchange_times(self):
        row = dict(code='US.BRK.B261218C500500', deal_id=2**63+4, status='OK',
                   trd_side='SELL_SHORT', price='17.5', qty=.1, create_time='2026-01-02 09:33:01')
        for ident in (0, ' 0007 ', ' ', True, None, 1., 3**80):
            for status in ('CANCELLED', 'CHANGED', 'OK', None, []):
                for side in ('BUY', 'BUY_BACK', 'SELL', 'SELL_SHORT', None, []):
                    self.compare('fill', {**row, 'deal_id': ident, 'status': status, 'trd_side': side})
        for stamp in ('2026-11-01 01:30:00', '2026-03-08 02:30:00', '1900-01-01 10:12:00',
                      '1880-01-01 10:12:00', '0001-01-01 00:00:00', '2026-02-30 00:00:00',
                      '2026-01-02T09:33:60', '2026-01-02', 'not time', None):
            for suffix in ('', '.000', '.1', '.123456789', 'Z', '.123+08:00'):
                self.compare('fill', {**row, 'create_time': str(stamp)+suffix})
        for field in ('qty', 'price'):
            for value in (Decimal('2.5'), False, '1e400', None):
                self.compare('fill', {**row, field: value})

    def test_frame_records(self):
        class Scalar:
            def __init__(self, value):
                self.value = value

            def item(self):
                return self.value

        class Frame:
            def to_dict(self, orientation):
                assert orientation == 'records'
                return [dict(acc_id=3**91, position_id=None, order_id='0001', deal_id=2**62,
                             number=Scalar(3.125), missing=Scalar(math.nan), day=date(2024, 2, 29),
                             metadata=['x', 1], unknown=(1, 2), flag=False, updated=None),
                        dict(positive=math.inf, negative=-math.inf, values=Scalar([1, 2]))]
        self.compare('records', Frame())

"""Offline OpenD book and ticker frames compared with the pinned quote SDK."""
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
from types import ModuleType
import unittest
from unittest.mock import Mock, patch

from app import market_flow, opend_order_flow


def replay():
    log = ModuleType('moomoo.common.ft_logger')
    log.logger, log.FTLog = Mock(), Mock()
    sys.modules[log.__name__] = log
    from moomoo import OpenQuoteContext, SecurityFirm
    from moomoo.common import utils
    from moomoo.common.pb import Qot_GetOrderBook_pb2 as books, Qot_GetTicker_pb2 as trades

    from moomoo.common.pb import Qot_GetMarketState_pb2 as states

    reference = market_flow
    root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
    if root and (path := Path(root, 'app/market_flow.py')).exists():
        spec = importlib.util.spec_from_file_location('app._order_flow_reference', path)
        reference = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(reference)

    def read(method, symbol, response, native):
        requests = []

        class Context:
            _OpenQuoteContext__security_firm = SecurityFirm.NONE
            get_order_book = OpenQuoteContext.get_order_book
            get_rt_ticker = OpenQuoteContext.get_rt_ticker
            get_market_state = OpenQuoteContext.get_market_state

            def get_sync_conn_id(self):
                return 17

            def get_security_firm(self):
                return self._OpenQuoteContext__security_firm

            def _get_sync_query_processor(self, pack, unpack):
                assert (getattr(pack, 'func', None) is opend_order_flow._pack) == native

                def query(**kwargs):
                    ret, msg, frame, proto, serial = pack(**kwargs)
                    requests.append((ret, msg, frame, proto, serial))
                    return (ret, msg, None) if ret else unpack(response)
                return query

        with patch.object(utils, 'get_unique_id32', return_value=111):
            ctx = Context()
            try:
                if method == 'book':
                    value = opend_order_flow.book(ctx, symbol) if native else ctx.get_order_book(symbol, num=60)
                elif method == 'state':
                    if native:
                        assert opend_order_flow.supported(ctx, symbol, 'get_market_state')
                        value = opend_order_flow.state(ctx, symbol)
                    else:
                        code, data = ctx.get_market_state([symbol])
                        value = (code, data) if code else (0, data.iloc[0]['market_state'] if len(data) else None)
                elif native:
                    value = market_flow.ticker_rows(ctx, symbol)
                else:
                    with patch.object(opend_order_flow, '_native_request', None):
                        value = reference.ticker_rows(ctx, symbol)
            except ValueError as error:
                value = type(error), str(error)
            return value, requests

    book = books.Response(retType=0)
    book.s2c.security.market, book.s2c.security.code = 11, 'BRK.B'
    book.s2c.name = ''
    book.s2c.orderBookType = 0
    book.s2c.svrRecvTimeBid, book.s2c.svrRecvTimeAsk = '2026-11-01 01:30:00', 'N/A'
    for side in [book.s2c.orderBookBidList, book.s2c.orderBookAskList]:
        first = side.add(price=12.75, volume=2**62+1, orederCount=3)
        for qty in (13, 17):
            first.detailList.add(orderID=2**63-1, volume=qty)
        first.detailList.add(orderID=-9, volume=-2)
        side.add(price=-1, volume=11, hpVolume=.125)
        side.add()
    ticks = trades.Response(retType=0)
    ticks.s2c.security.CopyFrom(book.s2c.security)
    for i in range(1000):
        tick = ticks.s2c.tickerList.add(sequence=2**62+i, time=str(i), price=13.5, volume=2**60+1, turnover=7)
        if i % 4:
            tick.dir, tick.type = i % 7, i % 200
        if i % 11:
            tick.hpVolume = i/4
    ticks.s2c.tickerList.add(price=-1, volume=3)
    ticks.s2c.tickerList.add(price=float('inf'), volume=3)
    ticks.s2c.tickerList.add(price=7, hpVolume=float('nan'))
    ticks.s2c.tickerList.add(price=8, volume=1, turnover=float('inf'))

    state = states.Response(retType=0)
    info = state.s2c.marketInfoList.add(name='测试', marketState=5)
    info.security.CopyFrom(book.s2c.security)
    state.s2c.marketInfoList.add(marketState=-99)
    for method, pb, full in [('book', books, book), ('ticks', trades, ticks), ('state', states, state)]:
        cases = [full, pb.Response(retType=0), pb.Response(), pb.Response(retType=-8, retMsg='无权限'*100)]
        if method == 'book':
            unknown = books.Response()
            unknown.CopyFrom(book)
            unknown.s2c.orderBookType, unknown.s2c.security.market = -13, -9
            unknown.s2c.ClearField('name')
            cases.append(unknown)
        if method == 'state':
            for state_id in (None, 0, -119, 1, 8, 13, 14, 15, 24):
                msg = states.Response(retType=0)
                info = msg.s2c.marketInfoList.add()
                if state_id is not None:
                    info.marketState = state_id
                cases.append(msg)
        for symbol in ('US.BRK.B', 'HK.00700', 'SH.600000', 'invalid'):
            for response in cases:
                assert read(method, symbol, response, True) == read(method, symbol, response, False), (method, symbol)

    from moomoo.common.constant import MarketState
    value, frames = read('state', 'US.BRK.B', state, True)
    assert value == (0, MarketState.to_string2(5)) and frames[0][2].startswith(b'FT')
    value, frames = read('book', 'US.BRK.B', book, True)
    assert value[1]['Bid'][0] == (12.75, 2**62+1, 3, {2**63-1: 17, -9: -2})
    assert len(frames) == 1 and frames[0][2].startswith(b'FT')
    values, frames = read('ticks', 'US.BRK.B', ticks, True)
    assert len(values) == 1001 and values[0]['sequence'] == str(2**62)
    assert values[1]['volume'] == .25 and values[-1]['turnover'] is None
    assert len(frames) == 1 and frames[0][2].startswith(b'FT')


class OrderFlowProtocolTests(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo') and opend_order_flow._native_request,
                         'requires official SDK and native decoder')
    def test_public_book_and_ticker(self):
        env = {**os.environ, 'PYTHONPATH': os.pathsep.join(sys.path)}
        result = subprocess.run([sys.executable, __file__, 'replay'], env=env, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    @unittest.skipUnless(opend_order_flow._native_book, 'requires native decoder')
    def test_truncated_responses(self):
        for project in (opend_order_flow._native_book, opend_order_flow._native_ticks):
            with self.assertRaises(ValueError):
                project(b'\x08', {}, {})
        with self.assertRaises(ValueError):
            opend_order_flow._native_state(b'\x08', {})


if __name__ == '__main__' and 'replay' in sys.argv:
    replay()

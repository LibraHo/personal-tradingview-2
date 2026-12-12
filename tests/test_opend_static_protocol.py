"""Offline replay of static directory and explicit symbol requests."""
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import ModuleType
import unittest
from unittest.mock import Mock, patch


def replay():
    logger = ModuleType('moomoo.common.ft_logger')
    logger.logger, logger.FTLog = Mock(), Mock()
    sys.modules[logger.__name__] = logger
    from moomoo import OpenQuoteContext, SecurityFirm
    from moomoo.common import utils
    from moomoo.common.pb import Qot_GetStaticInfo_pb2 as pb
    from moomoo.quote.quote_query import StockBasicInfoQuery
    from app import main, stock_search

    packets = []
    class Context:
        get_stock_basicinfo = OpenQuoteContext.get_stock_basicinfo
        _OpenQuoteContext__security_firm = SecurityFirm.NONE
        get_security_firm = OpenQuoteContext.get_security_firm

        def get_sync_conn_id(self):
            return 21

        def _get_sync_query_processor(self, pack, unpack):
            def submit(**kwargs):
                packet = pack(**kwargs)
                packets.append((packet, StockBasicInfoQuery.pack_req(**kwargs)))
                reply = pb.Response(retType=0)
                for symbol, name, flag in [('BRK.B', ' Berkshire ', False), ('OLD', '已退市', True),
                                           ('UNK', '未知状态', None), ('SPY', '证券名称', False)]:
                    if kwargs['code_list'] and 'US.' + symbol not in kwargs['code_list']:
                        continue
                    basic = reply.s2c.staticInfoList.add().basic
                    basic.security.market = 11
                    basic.security.code = symbol
                    basic.name = name
                    if flag is not None:
                        basic.delisting = flag
                return unpack(reply)
            return submit

    with tempfile.TemporaryDirectory() as tmp, patch.object(main, 'DB', str(Path(tmp) / 'test.db')), \
            patch.object(utils, 'get_unique_id32', return_value=42):
        main.init_db()
        bridge = main.Bridge()
        bridge.ensure = Context
        bridge.rate_limit = lambda: None
        with patch('pandas.DataFrame', side_effect=AssertionError('unexpected frame construction')):
            assert bridge.names(['US.BRK.B', 'US.BRK.B', 'US.SPY']) == {
                'US.BRK.B': ' Berkshire ', 'US.SPY': '证券名称'}
            stock_search.refresh_directory(bridge, main.connect_db, 'symbol_directory.US')
        assert len(packets) == 2
        for packet, expected in packets:
            assert packet[0] == 0 and packet == expected, (packet, expected)
        with main.connect_db() as db:
            assert dict(db.execute('SELECT symbol,name FROM symbol_names')) == {
                'US.BRK.B': 'Berkshire', 'US.SPY': '证券名称'}
            assert dict(db.execute('SELECT symbol,kind FROM symbol_kinds')) == {
                'US.BRK.B': 'stock', 'US.SPY': 'stock'}


class DirectoryWireTests(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo') and importlib.util.find_spec('pandas'),
                         'requires offline SDK fixtures')
    def test_static_query_and_response(self):
        env = {**os.environ, 'PYTHONPATH': os.pathsep.join(sys.path),
               'MARKET_DATA_PROVIDER': 'disabled', 'BROKER_PROVIDER': 'disabled'}
        proc = subprocess.run([sys.executable, __file__], env=env, capture_output=True, text=True)
        self.assertEqual(proc.returncode, 0, proc.stderr)


if __name__ == '__main__':
    replay()

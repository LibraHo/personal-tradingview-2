"""Compare outbound OpenD quote frames using the offline vendor connection adapter."""
import importlib.util
import os
import subprocess
import sys
import unittest
from types import ModuleType
from unittest.mock import Mock, patch

from app import opend_chips, opend_wire


def check_packets():
    logger = ModuleType('moomoo.common.ft_logger')
    logger.logger, logger.FTLog = Mock(), Mock()
    sys.modules[logger.__name__] = logger
    from moomoo.common import utils
    from moomoo.common.constant import Market, ProtoId, SecurityFirm
    from moomoo.common.pb import Qot_StockScreen_pb2 as chips
    from moomoo.quote.quote_query import MarketSnapshotQuery

    # Temporary, in-process connections with fixture keys. No sockets or logins.
    checked = 0
    conn_id = 731
    cipher = utils.FutuConnMng
    for encryption in ('off', 'ecb', 'cbc', 'missing-key'):
        info = {'conn_id': conn_id}
        if encryption in ('ecb', 'cbc'):
            info['conn_key'] = '0123456789abcdef'
        if encryption == 'cbc':
            info['conn_iv'] = 'fedcba9876543210'
        with patch.dict(cipher.All_Conn_Dict, {conn_id: info}), \
             patch.object(cipher, 'is_conn_encrypt', return_value=encryption != 'off'):
            for fmt in (utils.ProtoFMT.Protobuf, utils.ProtoFMT.Json, 17):
                with patch.object(utils.SysConfig, 'get_proto_fmt', return_value=fmt), \
                     patch.object(utils, 'get_unique_id32', return_value=0xffffffff) as serial:
                    for symbols in ([m + '.X' for m in Market.get_all_key_list()],
                                    ['US..DJI', 'US.BRK.B', 'HK.00700', 'SH.中文', 'US..DJI'],
                                    ['US.', 'BAD', 'US.AAPL', 'bad.X', 25]):
                        for firm in (None, SecurityFirm.NONE, SecurityFirm.FUTUINC, 'UNKNOWN'):
                            expected = MarketSnapshotQuery.pack_req(symbols, conn_id, firm)
                            serial.reset_mock()
                            frame = opend_wire.pack_snapshot(symbols, conn_id, firm)
                            assert frame == expected, (encryption, fmt, symbols, firm)
                            assert serial.call_count == (0 if expected[-1] == 0 else 1)
                            checked += 1
                    for market in ('US', 'CN'):
                        reference = chips.Request()
                        opend_chips.fill_request(reference, market, 7, 150)
                        protocol = ProtoId.Qot_StockScreen
                        expected = utils.pack_pb_req(reference, protocol, conn_id)
                        body = opend_chips._native_request(market, 7, 150)
                        frame = opend_wire.pack_quote(body, chips.Request, protocol, conn_id)
                        assert frame == expected, (encryption, fmt, market)
                        checked += 1
    return checked


class FrameTests(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo') and opend_wire._native_frame,
                         'requires the production SDK and Rust extension')
    def test_complete_frame_matches_vendor(self):
        env = {**os.environ, 'PYTHONPATH': os.pathsep.join(sys.path)}
        result = subprocess.run([sys.executable, __file__, 'replay'], env=env, text=True, capture_output=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('168 packets', result.stdout)


if __name__ == '__main__' and sys.argv[1:] == ['replay']:
    print(check_packets(), 'packets')

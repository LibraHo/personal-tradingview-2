"""Offline SDK replay of the account request, broker rows and SDK selection cache."""
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
from types import ModuleType
import unittest
from unittest.mock import Mock, patch

from app import opend_accounts
from app.broker_provider import BrokerRejected
from app.opend_broker import OpenDBroker


def replay():
    log = ModuleType('moomoo.common.ft_logger')
    log.logger, log.FTLog = Mock(), Mock()
    sys.modules[log.__name__] = log
    from moomoo import OpenSecTradeContext
    from moomoo.common import utils
    from moomoo.common.pb import Trd_GetAccList_pb2 as pb

    reference = OpenDBroker
    if root := os.getenv('NAS_MARKET_V1_REFERENCE'):
        spec = importlib.util.spec_from_file_location('app._reference_broker', Path(root)/'app/opend_broker.py')
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        reference = module.OpenDBroker

    class Context(OpenSecTradeContext):
        def __init__(self, firm, general):
            self._OpenTradeContextBase__trd_mkt = 'US'
            self._OpenTradeContextBase__security_firm = firm
            self._OpenTradeContextBase__trd_category = 'SECURITY'
            self._OpenTradeContextBase__need_general_sec_acc = general
            self._OpenTradeContextBase__last_acc_list = ['prior cache']
            self.frames = []

        def get_login_user_id(self):
            return 2**64 - 1

        def get_sync_conn_id(self):
            return 31

        def _get_sync_query_processor(self, pack, unpack):
            assert (pack is opend_accounts._pack) == self.native
            def query(**kwargs):
                status, detail, frame, protocol, serial = pack(**kwargs)
                self.frames.append((status, detail, frame, protocol, serial))
                return (status, detail, None) if status else unpack(self.response)
            return query

        def close(self, *args):
            pass

    mixed = pb.Response(retType=0)
    for i in range(21):
        acc = mixed.s2c.accList.add(accID=2**64-1-i, trdEnv=i%2)
        acc.trdMarketAuthList.extend([2, 111, 999, 2, 123])
        acc.jpAccType.extend([i, 1, 999])
        acc.securityFirm = i % 9
        acc.simAccType = i % 7
        acc.accType, acc.accStatus, acc.accRole = i%8, i%3, i%5
        if i%2:
            acc.cardNum, acc.uniCardNum, acc.competitionAccName = '', '01', '模拟赛'
    for markets, env, sim in [([11], 0, 1), ([123], 1, 1), ([], 1, 1), ([2], -5, 1), ([2], 0, 3)]:
        acc = mixed.s2c.accList.add(trdEnv=env, simAccType=sim)
        acc.trdMarketAuthList.extend(markets)
    mixed.s2c.accList.add().trdMarketAuthList.extend([2])
    mixed.s2c.accList.add().CopyFrom(mixed.s2c.accList[0])

    def run(native, response, firm, general):
        ctx = Context(firm, general)
        ctx.native, ctx.response = native, response
        broker = OpenDBroker() if native else reference()
        broker.ctx = ctx
        with patch.object(opend_accounts, 'supported', wraps=opend_accounts.supported) as supported:
            if not native:
                supported.side_effect = None
                supported.return_value = False
            try:
                output = ('ok', broker.accounts())
            except BrokerRejected as error:
                output = ('error', str(error))
        # Include field order and exact integer/string/cache types in the contract.
        return json.dumps([output, ctx._OpenTradeContextBase__last_acc_list], ensure_ascii=False), ctx.frames

    comparisons = 0
    with patch.object(utils, 'get_unique_id32', return_value=32):
        for wire_format in [utils.ProtoFMT.Protobuf, utils.ProtoFMT.Json]:
            for encrypted in [False, True]:
                with (patch.object(utils.SysConfig, 'get_proto_fmt', return_value=wire_format),
                      patch.object(utils.FutuConnMng, 'is_conn_encrypt', return_value=encrypted),
                      patch.object(utils.FutuConnMng, 'encrypt_conn_data', side_effect=lambda _, body: (0, '', body[::-1]))):
                    for response in [mixed, pb.Response(retType=0), pb.Response(retType=-42, retMsg='拒'*700), pb.Response()]:
                        for firm in ['N/A', 'FUTUINC', 'FUTUSG']:
                            for general in [False, True]:
                                old = run(False, response, firm, general)
                                new = run(True, response, firm, general)
                                assert new == old, (firm, general, wire_format, encrypted, new, old)
                                assert len(new[1]) == 1
                                comparisons += 1
    return comparisons


class AccountsProtocolTests(unittest.TestCase):
    def test_wire_errors_and_empty_cache(self):
        self.assertEqual(opend_accounts.opend_accounts_page(b'', 'N/A'), (-1, '', None))
        self.assertEqual(opend_accounts.opend_accounts_page(bytes([8, 0]), 'N/A'), (0, '', ([], [])))
        with self.assertRaises(ValueError):
            opend_accounts.opend_accounts_page(bytes([8]), 'N/A')

    @unittest.skipUnless(importlib.util.find_spec('moomoo'), 'requires pinned SDK')
    def test_accounts_and_selection_cache_against_sdk(self):
        env = {**os.environ, 'PYTHONPATH': os.pathsep.join(sys.path)}
        proc = subprocess.run([sys.executable, __file__, 'replay'], env=env, capture_output=True, text=True)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn('96 account replays', proc.stdout)


if __name__ == '__main__' and 'replay' in sys.argv:
    print(replay(), 'account replays')

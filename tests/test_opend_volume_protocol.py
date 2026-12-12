"""Replay the read-only options panel with local OpenD frames and the frozen V1 code."""
from datetime import datetime
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
from types import ModuleType
import unittest
from unittest.mock import Mock, patch


def replay(root):
    logger = ModuleType('moomoo.common.ft_logger')
    logger.logger, logger.FTLog = Mock(), Mock()
    sys.modules[logger.__name__] = logger
    from moomoo import OpenQuoteContext
    from moomoo.common import utils
    from moomoo.common.constant import ProtoId
    from moomoo.common.pb import Qot_GetOptionChain_pb2 as chains
    from moomoo.common.pb import Qot_GetOptionExpirationDate_pb2 as dates
    from moomoo.common.pb import Qot_GetSecuritySnapshot_pb2 as snapshots
    from app import opend_market

    def reference(name):
        spec = importlib.util.spec_from_file_location('app._volume_ref_'+name, Path(root, 'app', name+'.py'))
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    old = reference('opend_market')
    old.option_profile = reference('market_flow').option_profile
    class Clock(datetime):
        @classmethod
        def now(cls, tz=None):
            return datetime(2026, 10, 12, 12, tzinfo=tz)

    expiry = dates.Response(retType=0)
    for day in ('2026-10-01', '2026-10-12', '2026-10-13', '2026-10-12', ''):
        expiry.s2c.dateList.add(strikeTime=day)

    def chain(count, missing):
        message = chains.Response(retType=0)
        group = message.s2c.optionChain.add()
        for i in range(count):
            pair = group.option.add()
            leg = pair.call if i%2 else pair.put
            leg.basic.security.market, leg.basic.security.code = 11, f'O{i}'
            if missing and i==0:
                continue
            terms = leg.optionExData
            terms.type = 1 if i%2 else 2
            terms.strikeTime = '2026-10-12'
            terms.strikePrice = (50+i%13) if i<count-3 else [float('nan'), -1., float('inf')][i-count+3]
        return message

    def run(module, case, qty, date):
        frames, requests = [], []
        chain_page = chain(qty, case=='missing')
        class Context:
            get_option_chain = OpenQuoteContext.get_option_chain
            get_option_expiration_date = OpenQuoteContext.get_option_expiration_date
            get_market_snapshot = OpenQuoteContext.get_market_snapshot
            _OpenQuoteContext__security_firm = 'FUTUINC'
            def get_security_firm(self):
                return self._OpenQuoteContext__security_firm
            def get_sync_conn_id(self):
                return 11
            def _get_sync_query_processor(self, pack, unpack):
                def send(**kwargs):
                    status, msg, frame, proto, serial = pack(**kwargs)
                    frames.append((status,msg,frame,proto,serial))
                    if status:
                        return status, msg, None
                    requests.append(proto)
                    if proto==ProtoId.Qot_GetOptionExpirationDate:
                        return unpack(expiry)
                    if proto==ProtoId.Qot_GetOptionChain:
                        return unpack(chain_page)
                    codes = kwargs['stock_list']
                    if case=='snapshot error' and requests.count(proto)==2:
                        return unpack(snapshots.Response(retType=-1, retMsg='错误'*180))
                    page = snapshots.Response(retType=0)
                    for j, code in enumerate(codes):
                        basic = page.s2c.snapshotList.add().basic
                        basic.security.market, basic.security.code = 11, code.split('.')[1]
                        basic.volume = 2**60+1 if j%3==0 else j
                        if case=='mixed' and j%3==1:
                            basic.hpVolume = [9.75, -2., float('nan'), float('inf')][j%4]
                    return unpack(page)
                return send
        bridge = module.OpenDMarket(None, {})
        bridge.ensure = lambda: Context()
        bridge.rate_limit = lambda: requests.append('limit')
        with patch.object(module,'datetime',Clock), patch.object(utils,'get_unique_id32',return_value=17):
            try:
                result = bridge.option_profile('US.SPY',date)
            except ValueError as exc:
                result = ('error', str(exc))
        return result, requests, frames

    for case, qty, day in [('expiry',0,''),('bad date',5,'bad-date'),('empty',0,'2026-10-12'),
            ('missing',24,'2026-10-12'),('integer',804,'2026-10-12'),('mixed',804,'2026-10-12'),
            ('snapshot error',804,'2026-10-12')]:
        expected, actual = [run(module,case,qty,day) for module in (old,opend_market)]
        assert expected[0]==actual[0], (case,expected[0],actual[0])
        assert expected[1:]==actual[1:], (case,expected[1],actual[1])
        if case in ('integer','mixed'):
            assert actual[1].count(ProtoId.Qot_GetSecuritySnapshot)==3 and len(actual[0]['rows'])==13
        if case=='expiry':
            assert actual[0]=={'expirations':['2026-10-12','2026-10-13']}


class OptionVolumeProtocolTests(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo'), 'requires official SDK')
    def test_market_profile_against_v1(self):
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('requires frozen V1')
        run = subprocess.run([sys.executable,__file__,root], env={**os.environ,'PYTHONPATH':os.pathsep.join(sys.path)},
                             capture_output=True,text=True)
        self.assertEqual(run.returncode, 0, run.stderr)


if __name__=='__main__':
    replay(sys.argv[1])

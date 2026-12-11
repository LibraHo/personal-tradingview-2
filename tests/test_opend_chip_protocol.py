import importlib.util
import os
import sys
import threading
import unittest
from concurrent.futures import ThreadPoolExecutor
from importlib.metadata import PackageNotFoundError, distribution
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from app import opend_chips


def load(name, source):
    spec = importlib.util.spec_from_file_location(name, source)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# Load the official generated descriptors without initializing an SDK connection or logger.
try:
    sdk_package = distribution('moomoo-api')
except PackageNotFoundError:
    pb = None
else:
    pb = load('chip_protocol_fixture', sdk_package.locate_file('moomoo/common/pb/Qot_StockScreen_pb2.py'))


def reference():
    root = os.getenv('NAS_MARKET_V1_REFERENCE')
    return load('chip_reference', Path(root)/'app/opend_chips.py') if root else opend_chips


def replies():
    yield pb.Response()
    yield pb.Response(retType=-1, retMsg='权限不足')
    yield pb.Response(retType=0)
    for total in (-1, 0, 200):
        msg = pb.Response(retType=0)
        msg.s2c.allCount = total
        for i, code in enumerate(('SPY','BRK.B','a.B','A23456789012','A234567890123','600123','900001','000001','300001','200001','920001','６０００００')):
            item = msg.s2c.dataList.add()
            value = item.results.add().basicPropertyResult
            value.property.name, value.valueType, value.sval = 1101, 1, code
            for name, tag, ratio in ((5101,4,0.),(5102,4,1.),(5102,4,-.1),(5101,4,float('nan')),
                                     (5101,4,float('inf')),(5101,4,1.01),(5101,2,.12),(5103,4,.4),(5102,4,None)):
                field = item.results.add().featuredPropertyResult
                field.property.name, field.valueType = name, tag
                if ratio is not None:
                    field.dval = ratio
            if i%2:
                field=item.results.add().featuredPropertyResult
                field.property.name,field.valueType,field.dval=5101,4,.125
        yield msg


class ChipProtocolTests(unittest.TestCase):
    @unittest.skipUnless(opend_chips._native_request, 'requires the Rust extension')
    def test_frozen_sdk_wire_bytes(self):
        request = bytes.fromhex('0a2b0a060a040801100212050a0308cd081205320308ed271205320308ee27220708021a0308fd11280030c801')
        reply = bytes.fromhex('0800222b122612100a0e0a0308cd0810011a0542524b2e42121232100a0308ed27100431000000000000000020fd02')
        self.assertEqual(opend_chips._native_request('US',0,200),request)
        self.assertEqual(opend_chips._native_page(reply,'US'),
                         (0,'',{'rows':[{'symbol':'US.BRK.B','profit_ratio':0.,'interval_overlap':None}], 'total':381}))

    @unittest.skipUnless(pb, 'official message descriptors are checked in the application image')
    def test_production_packer_with_official_descriptors_and_responses(self):
        ref = reference()
        for market in ('CN','US'):
            for offset, limit in ((0,1),(10,100),(2**31-1,200)):
                expected = pb.Request()
                ref.fill_request(expected, market, offset, limit)
                for msg in replies():
                    transmitted = []
                    def pack(req, proto, connection):
                        transmitted.append((proto,connection,req.SerializeToString()))
                    def processor(pack_request, unpack):
                        def query(conn_id):
                            pack_request(conn_id)
                            return unpack(msg)
                        return query
                    sdk = {'moomoo.common.pb.Qot_StockScreen_pb2':pb,
                           'moomoo.quote.quote_query':SimpleNamespace(ProtoId=SimpleNamespace(Qot_StockScreen=3252),pack_pb_req=pack)}
                    ctx = SimpleNamespace(_get_sync_query_processor=processor,get_sync_conn_id=lambda:91)
                    with patch.object(opend_chips,'_native_page',None):
                        code, detail, page = ref.chip_page(msg,market)
                    with patch.dict(sys.modules,sdk), patch.object(opend_chips, 'pack_quote',
                            side_effect=lambda body, kind, proto, conn: pack(kind.FromString(body), proto, conn)):
                        if code:
                            with self.assertRaises(RuntimeError) as raised:
                                opend_chips.request_page(ctx,market,offset,limit)
                            self.assertEqual(str(raised.exception), 'OpenD 筹码汇总不可用：'+detail)
                        else:
                            self.assertEqual(opend_chips.request_page(ctx,market,offset,limit),page)
                    self.assertEqual(transmitted, [(3252,91,expected.SerializeToString())])
        if opend_chips._native_page:
            with self.assertRaises(ValueError):
                opend_chips._native_page(b'\x80', 'CN')

    def test_failed_requests_consume_quota_and_refresh_waiters_share_a_page(self):
        cache = opend_chips.ChipPages()
        calls = []
        def fetch(market, offset, limit):
            calls.append((market,offset,limit))
            if offset:
                raise RuntimeError('rejected fixture')
            return {'rows':[], 'total':0}

        with patch('app.opend_chips.time.monotonic', return_value=50.) as clock:
            with ThreadPoolExecutor(max_workers=8) as pool:
                gate = threading.Barrier(8)
                def read(_):
                    gate.wait(timeout=10)
                    return cache.get('CN',0,200,fetch)
                pages=list(pool.map(read,range(8)))
            self.assertEqual(len(calls),1)
            self.assertTrue(all(p is pages[0] for p in pages))
            for i in range(1,10):
                with self.assertRaisesRegex(RuntimeError,'rejected fixture'):
                    cache.get('US',i,200,fetch)
            clock.return_value=79.999
            with self.assertRaisesRegex(RuntimeError,'限额'):
                cache.get('CN',1,200,fetch)
            clock.return_value=80.
            with self.assertRaisesRegex(RuntimeError,'rejected fixture'):
                cache.get('CN',1,200,fetch)
            clock.return_value=109.999
            self.assertIs(cache.get('CN',0,200,fetch),pages[0])
            clock.return_value=110.
            self.assertIsNot(cache.get('CN',0,200,fetch),pages[0])

"""Read-only operation history on the same simulated V1-format broker database."""
from contextlib import contextmanager
from importlib.util import module_from_spec, spec_from_file_location
import json
import os
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

from app import trading
from test_trading import FakeBroker


class TradeLogStoreTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.broker = FakeBroker()
        self.engine = trading.TradeEngine(Path(temp.name)/'模拟.db', self.broker)
        self.account = '123456789123456789'
        self.reference = trading
        if root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'):
            spec = spec_from_file_location('app._v1_trade_log',Path(root)/'app/trading.py')
            self.reference = module_from_spec(spec)
            spec.loader.exec_module(self.reference)
        # Bind the original read methods to a separate client using the same fixture.
        self.old = self.reference.TradeEngine.__new__(self.reference.TradeEngine)
        self.old.path = self.engine.path
        self.old.account = self.engine.account
        with self.engine.db() as db:
            db.execute('ALTER TABLE operations ADD COLUMN legacy_note BLOB')
            for i in range(160):
                state = 'UNKNOWN' if i in (0,6,9) else 'SENDING' if i in (1,7) else 'ACCEPTED'
                acc = self.account if i%3 else 'other'
                env = 'SIMULATE' if i%5 else 'REAL'
                if i==0: acc,env = self.account,'SIMULATE'
                if i==152: acc=int(self.account)
                payload = json.dumps({'acc_id':acc,'env':env,'tag':i}, ensure_ascii=False)
                result = [None,'','null','false','[]','{"单号":"9007199254740993"}'][i%6]
                if i%8==0: payload=payload.encode('utf-16')
                db.execute('INSERT INTO operations VALUES(?,?,?,?,?,?,?,?)',
                           (f'id-{i}','session','PLACE',payload,state,result,i//3,b'\x00\xff'))

    @contextmanager
    def reference_reader(self):
        if self.reference is trading:
            with patch.object(trading,'_native_trade_log',None):
                yield self.old
        else:
            yield self.old

    def test_limit_is_global_before_account_filter_and_pending_comes_first(self):
        with self.reference_reader() as old:
            expected=old.journal(self.account,'SIMULATE')
        result=self.engine.journal(self.account,'SIMULATE')
        self.assertEqual(result,expected)
        self.assertEqual(result[0]['state'],'SENDING')
        ids={r['id'] for r in result}
        self.assertIn('id-0',ids)
        self.assertNotIn('id-4',ids)
        self.assertNotIn('id-152',ids)
        self.assertTrue(all(r['legacy_note']==b'\x00\xff' for r in result))
        for key in ('id-0','id-7','id-80','id-99','missing'):
            with self.reference_reader() as old:
                expected=old.operation(key)
            self.assertEqual(self.engine.operation(key),expected)
        self.assertFalse(any(c[0] in ('place','modify','cancel') for c in self.broker.calls))

    def test_uncommitted_changes_and_inaccessible_account(self):
        with self.engine.db() as writer:
            writer.execute("UPDATE operations SET state='RECONCILED', result='[123]' WHERE id='id-0'")
            row=self.engine.operation('id-0')
            self.assertEqual((row['state'],row['result']),('UNKNOWN',None))
        self.assertEqual(self.engine.operation('id-0')['result'],[123])
        with self.assertRaises(trading.TradeError):
            self.engine.journal('unknown','SIMULATE')

    def test_invalid_json_and_invalid_sqlite_text_are_errors(self):
        with self.engine.db() as db:
            db.execute("UPDATE operations SET result='bad' WHERE id='id-0'")
        with self.assertRaises(json.JSONDecodeError):
            self.engine.operation('id-0')
        with self.engine.db() as db:
            db.execute("UPDATE operations SET owner=CAST(x'ff' AS TEXT), result=NULL WHERE id='id-0'")
        with self.assertRaises(sqlite3.DatabaseError):
            self.engine.operation('id-0')

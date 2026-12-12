"""Exercise archived and in-memory journals without a filesystem path."""
import hashlib
import json
import sqlite3
import unittest
from contextlib import contextmanager
from unittest.mock import patch

from fastapi import APIRouter, FastAPI
from fastapi.testclient import TestClient

from app import ledger


class LedgerCompatibility(unittest.TestCase):
    def test_snapshot_fingerprint_matches_existing_receipts(self):
        stamp = '2026-11-19T15:00:00.000000+00:00'
        rows = {'US.SPY': {'account': '测试', 'cost': 1e-7, 'qty': 2**80}, 'US.AAPL': {'qty': -0.0}}
        for source in ('manual', 'screenshot'):
            for complete in (False, True):
                raw = json.dumps([stamp, complete, source, rows], ensure_ascii=False,
                                 sort_keys=True, separators=(',', ':'), allow_nan=False)
                fingerprint = hashlib.sha256(raw.encode('utf8')).hexdigest()
                reordered = dict(reversed(list(rows.items())))
                self.assertEqual(ledger.snapshot_fingerprint(stamp, complete, source, reordered), fingerprint)
        for source in ('opend', 'broker:alpaca'):
            self.assertIsNone(ledger.snapshot_fingerprint(stamp, True, source, rows))

    def test_reconcile_legacy_key_preserves_input_and_rejects_conflicts(self):
        from pydantic import ValidationError
        data = dict(manual_id='manual', opend_id='  broker  ')
        normalized = dict(manual_id='manual', broker_fill_id='broker')
        self.assertEqual(ledger.Reconcile.model_validate(data).model_dump(), normalized)
        self.assertEqual(data, dict(manual_id='manual', opend_id='  broker  '))
        self.assertEqual(ledger.Reconcile.model_validate(normalized).model_dump(), normalized)
        for body, key in ((dict(data, broker_fill_id='broker'), 'opend_id'),
                          (dict(data, opend_id=' '), 'broker_fill_id')):
            with self.assertRaises(ValidationError) as error:
                ledger.Reconcile.model_validate(body)
            self.assertEqual(error.exception.errors()[0]['loc'], (key,))


class EmbeddedLedger(unittest.TestCase):
    def setUp(self):
        db = sqlite3.connect(':memory:', check_same_thread=False)
        self.addCleanup(db.close)

        @contextmanager
        def connect():
            with db:
                yield db

        db.row_factory = sqlite3.Row
        self.connect = connect
        app = FastAPI()
        ledger.install(app, APIRouter(), connect)
        self.client = self.enterContext(TestClient(app))

    def call(self, route, data=None, method=None, status=200):
        response = self.client.request(method or ('GET' if data is None else 'POST'),
            '/api/review/ledger/' + route + ('&' if '?' in route else '?') + 'market=US', json=data)
        self.assertEqual(response.status_code, status, response.text)
        return response.json()

    def test_plan_group_and_alias(self):
        base = dict(symbol='US.AAPL', period='15m', side='BUY', size='1', status='active',
                    trigger='回踩', details={'entry_note':'回踩'})
        with patch('app.ledger.now', return_value='2026-11-18T10:00:00.000000+00:00'):
            plan = self.call('plans', dict(base, request_id='create'))
            url = 'plans/' + plan['id']
            base.pop('details')
            edit = dict(base, trigger='新条件', revision=1, request_id='edit')
            self.assertEqual(self.call(url,edit,'PUT')['details']['entry_note'], '新条件')
            self.assertEqual(self.call(url,edit,'PUT')['revision'], 2)
            self.call(url,dict(edit,trigger='冲突'),'PUT',409)
        deal = dict(symbol='US.AAPL',code='US.AAPL',kind='stock',at='2026-11-19T15:00:00Z',
                    qty=1,price=100,side='BUY')
        def record(key):
            return self.call('fills',dict(deal,account='fixture',manual_confirm=True,request_id=key))
        manual, peer = record('a'), record('b')
        self.assertEqual(record('a')['id'], manual['id'])
        link = url + '/fills/' + manual['id']
        linked = self.call(link,{'revision':1},'PUT')
        self.assertEqual(linked['plan_snapshot']['revision'],2)
        self.assertEqual(self.call(url)['fill_ids'], [manual['id']])
        self.call(url,method='DELETE',status=409)
        self.assertEqual(ledger.ingest_opend(self.connect,'fixture',deal['at'],[],[dict(deal,broker_id='123')])['inserted'],1)
        page = self.call('book')
        broker = next(r['id'] for r in page['fills'] if r['broker_id']=='123')
        with self.connect() as db:
            self.assertEqual(ledger.get_book(db,'US',limit=1)['next_offset'],1)
        review = dict(revision=2,execution='按计划',quality='良好',note='保留复盘',group_ids=[peer['id'],broker])
        path = 'fills/' + manual['id'] + '/review'
        self.call(path,review,'PUT')
        merged = self.call('reconcile',dict(manual_id=manual['id'],broker_fill_id=broker))
        self.assertEqual(merged['review']['group_ids'], [peer['id']])
        self.assertEqual(self.call('fills/'+broker)['id'],manual['id'])
        stale = dict(review,revision=merged['revision'],group_ids=[],group_revisions={peer['id']:1})
        self.call(path,stale,'PUT',409)
        self.assertEqual(self.call('fills/'+peer['id'])['review']['group_ids'],[manual['id']])
        self.call(link,{'revision':merged['revision']},'DELETE')
        self.assertTrue(self.call(url,method='DELETE')['deleted'])

    def test_plan_detail_and_page_cursors(self):
        plan = self.call('plans', dict(request_id='history', symbol='US.AAPL', period='15m', side='BUY', size='1',
                                      status='active', trigger='回踩'))
        ident = plan['id']
        url = 'plans/' + ident
        self.assertIsNone(self.call(url)['latest_daily'])
        self.assertIsNone(self.call(url + '/daily')['status'])
        with self.connect() as db:
            for i, day in enumerate(('2026-11-18','2026-11-19'), 1):
                db.execute('INSERT INTO ledger_plan_daily VALUES (?,?,?,?)',
                    ('US', ident, day, json.dumps({'day':day})))
                db.execute('INSERT INTO ledger_plan_bars VALUES (?,?,?,?,?,?)',
                    ('US', ident, i, day, 0, json.dumps({'close_time':i, 'large':2**80}).encode()))
            db.execute('INSERT INTO ledger_plan_daily_status VALUES (?,?,?,?,?)',
                ('US', ident, '2026-11-20', '2026-11-21', '尚未收盘'))
        current = self.call(url)
        self.assertEqual(current['latest_daily']['day'], '2026-11-19')
        self.assertEqual(current['latest_bar'], {'close_time':2, 'large':2**80})
        self.assertEqual(current['fill_ids'], [])
        for kind, cursor in (('bars',2),('daily','2026-11-19')):
            start = self.call(url+'/'+kind+'?limit=1')
            self.assertEqual(start['next_before'],cursor)
            self.assertEqual(len(start['items']),1)
            end = self.call(url+'/'+kind+'?limit=1&before='+str(cursor))
            self.assertIsNone(end['next_before'])
            self.assertEqual(len(end['items']),1)
        self.assertEqual(self.call(url + '/daily')['status']['error'],'尚未收盘')
        self.call('plans/absent/bars',status=404)

    def test_snapshot_receipts_and_corrections(self):
        position = dict(symbol='US.AAPL',code='US.AAPL',kind='stock',qty=3)
        stamp = '2026-11-19T15:00:00Z'
        manual = dict(account='manual',as_of=stamp,complete=False,rows=[position])
        self.assertFalse(self.call('positions',manual)['complete'])
        self.assertEqual(self.call('positions',manual)['status'],'already_imported')
        self.call('positions',dict(manual,complete=True,rows=[]),status=409)
        deal = dict(position,at=stamp,price=18,side='BUY',broker_id='one')
        def ingest(fills,at=stamp,rows=None):
            return ledger.ingest_opend(self.connect,'fixture',at,rows if rows is not None else [position],fills)
        self.assertEqual(ingest([deal])['inserted'],1)
        self.assertEqual(ingest([dict(deal,price=19,broker_status='CHANGED')])['updated'],1)
        self.assertEqual(ingest([deal])['unchanged'],1)
        self.assertEqual(ingest([],at='2026-11-18T15:00:00Z')['positions']['status'],'older_snapshot')
        from pydantic import ValidationError
        with self.assertRaises(ValidationError):
            ingest([dict(deal,broker_id='rollback'),{'broker_id':'invalid'}],at='2026-11-20T15:00:00Z',rows=[])
        self.assertEqual(ingest([dict(broker_id='one',broker_status='CANCELLED'),deal])['unchanged'],1)
        book = self.call('book')
        self.assertEqual(len(book['positions']),2)
        fill, = book['fills']
        self.assertEqual((fill['broker_status'],fill['price']),('CANCELLED',19))

"""No worker, live quote, LLM, or external delivery is required for these scanner tests."""
import asyncio
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import nasmarket_scan_native as scan
from fastapi.testclient import TestClient
from app import main, scan_service, scan_news
from app.notifications import Notifications
from app.scan_io import drive


class NewsWatch(unittest.TestCase):
    api = '/api/scanner/'

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        cfg = patch.object(main, 'DB', str(Path(tmp.name) / 'market.db'))
        cfg.start()
        self.addCleanup(cfg.stop)
        main.init_db()
        main.scan_service.init()
        self.routes = Notifications(main.connect_db)
        self.routes.init()
        self.client = TestClient(main.app, headers={'Origin': 'http://testserver'})
        self.addCleanup(self.client.close)
        watch = patch('nasmarket_news.news_watch', self.project)
        watch.start()
        self.addCleanup(watch.stop)
        self.rev = 1

    def project(self, revision, checkpoint, baseline):
        if revision == str(self.rev):
            return None
        news = dict(symbol='SH.600000', name='浦发银行', news_title='样例公告', news_label='重要新闻',
                    news_day='2026-12-28', monitor_name='重要新闻 · 样例公告', news_level=1)
        return json.dumps(dict(revision=str(self.rev), seen={'key': 1}, hits=[] if baseline else [news]))

    def create(self):
        res = self.client.post(self.api+'news-watch', json={})
        self.assertEqual(res.status_code, 200, res.text)
        return res.json()

    def step(self):
        service = main.scan_service
        with patch.object(service, 'monitor_due', side_effect=AssertionError('No price scan')):
            asyncio.run(drive(scan.scan_schedule_run(service.schedule_tick(), service, scan_service)))

    def test_unified_monitor(self):
        self.assertEqual(self.client.post(self.api+'news-watch', headers={'Origin':'https://wrong.test'}).status_code, 403)
        m = self.create()
        path = self.api+'monitors/'+m['id']
        self.assertEqual(m['push_channel_ids'], [])
        self.assertEqual(self.client.post(self.api+'news-watch').status_code, 409)
        self.assertEqual(self.client.get(self.api+'monitors').json()['items'][0]['id'], m['id'])
        self.assertEqual(self.client.put(path, json={'interval_seconds': 60}).status_code, 422)
        def hits():
            return self.client.get(self.api+'events?before=0&monitor_id='+m['id']).json()['items']
        self.step()
        self.assertEqual(hits(), [])
        self.rev += 1
        self.step()
        self.step()
        self.assertEqual(len(hits()), 1)
        self.assertEqual(hits()[0]['news_title'], '样例公告')
        self.assertEqual(self.client.post(path+'/pause').status_code, 200)
        self.rev += 1
        self.step()
        self.assertEqual(len(hits()), 1)
        self.assertEqual(self.client.post(path+'/start').status_code, 200)
        self.step()
        self.assertEqual(len(hits()), 1)
        channel = self.routes.save(dict(name='测试', enabled=True, url='https://chosen.test/notify'))
        self.assertEqual(self.client.put(path,json={'push_channel_ids':[channel['id']]}).status_code,200)
        self.rev += 1
        self.step()
        self.assertEqual(len(hits()), 2)
        self.assertEqual(self.client.get(path).json()['news_hits'], 2)
        with main.connect_db() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM scan_jobs').fetchone()[0],0)
            self.assertEqual(db.execute('SELECT count(*) FROM notification_outbox').fetchone()[0],1)
        self.assertEqual(self.client.delete(path).status_code,200)
        self.rev += 1
        scan_news.tick(main.scan_service, m)
        self.assertEqual(len(hits()),2)
        self.assertEqual(self.client.get(self.api+'monitors').json()['items'],[])

    def test_delivery_failure_rolls_back_and_retries_once(self):
        m = self.create()
        self.rev += 1
        with patch.object(scan_news, 'queue_scan_signal', side_effect=RuntimeError('rollback')):
            with self.assertRaises(RuntimeError):
                scan_news.tick(main.scan_service,m)
        self.assertEqual(self.client.get(self.api+'events').json()['items'],[])
        scan_news.tick(main.scan_service,m)
        scan_news.tick(main.scan_service,m)
        self.assertEqual(len(self.client.get(self.api+'events').json()['items']),1)

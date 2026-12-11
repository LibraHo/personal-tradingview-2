import math
import os
import tempfile
import sys
import time
import unittest
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from unittest.mock import patch

from fastapi.testclient import TestClient
from test_trade_api import create_app
from test_trading import FakeBroker
from app.trade_sessions import TradingSessions


class TradingSessionTests(unittest.TestCase):
    def test_window_edges_replacement_expiry_and_logout(self):
        sessions = TradingSessions()
        self.assertTrue(all(sessions.admit(10.) for _ in range(10)))
        self.assertFalse(sessions.admit(310.))
        self.assertTrue(sessions.admit(math.nextafter(310., math.inf)))
        sessions.replace('first-owner', 'fixture-a', 1000.)
        self.assertTrue(all(sessions.admit(1000.) for _ in range(10)))
        sessions.replace('second-owner', 'fixture-b', 1001.)
        sessions.revoke('first-owner')
        self.assertIsNone(sessions.valid('first-owner', 1001.))
        expires = 1001. + 8*3600
        self.assertEqual(sessions.valid('second-owner', math.nextafter(expires, -math.inf)),
                         {'csrf':'fixture-b','expires':expires})
        self.assertIsNone(sessions.valid('second-owner', expires))
        sessions.expire(expires)
        self.assertIsNone(sessions.valid('second-owner', 1001.))
        sessions.replace('third-owner', 'fixture-c', 2000.)
        sessions.revoke('third-owner')
        self.assertIsNone(sessions.valid('third-owner', 2000.))

    def test_gateway_session_timeline_matches_frozen_service(self):
        if not (root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')):
            self.skipTest('requires frozen V1')
        with tempfile.TemporaryDirectory() as module_dir, patch.dict(os.environ,{'TRADING_DATA_DIR':module_dir}):
            spec = spec_from_file_location('app._v1_session_gateway',Path(root)/'app/trade_api.py')
            legacy = module_from_spec(spec)
            sys.modules[spec.name] = legacy
            self.addCleanup(sys.modules.pop, spec.name)
            spec.loader.exec_module(legacy)
        now = int(time.time())
        def replay(factory):
            result = []
            with tempfile.TemporaryDirectory() as folder:
                app = factory(folder,FakeBroker())
                client = TestClient(app, base_url='https://testserver')
                headers = {'Origin':'https://testserver'}
                def post(route, body, csrf=None):
                    reply=client.post('/api/trade/'+route,json=body,headers={**headers,**({'X-CSRF-Token':csrf} if csrf else {})})
                    record=reply.json()
                    result.append((reply.status_code,{**record,**({'csrf':bool(record['csrf'])} if 'csrf' in record else {})}))
                    return reply
                with patch('time.time',return_value=now):
                    creds={'password':'fixture-platform-password'}
                    setup=post('setup',{**creds,'setup_code':Path(folder,'setup-code.txt').read_text()})
                    old=dict(client.cookies)
                    login=post('login',creds)
                    post('logout',{},setup.json()['csrf'])
                    client.cookies.clear()
                    client.cookies.update(old)
                    result.append(client.get('/api/trade/auth').json())
                    client.cookies.clear()
                    client.cookies.update(dict(login.cookies))
                    result.append(client.get('/api/trade/accounts').status_code)
                with patch('time.time',return_value=now + 8*3600):
                    result.append(client.get('/api/trade/auth').json())
                    result.append(client.get('/api/trade/accounts').status_code)
                    for _ in range(10):
                        post('setup',creds)
                    post('setup',creds)
                with patch('time.time',return_value=now + 8*3600 + 300):
                    post('setup',creds)
                with patch('time.time',return_value=now + 8*3600 + 300.125):
                    post('setup',creds)
                client.close()
            return result
        actual = replay(create_app)
        self.assertEqual(actual,replay(legacy.create_app))
        self.assertEqual([item[0] for item in actual[-3:]], [429,429,409])

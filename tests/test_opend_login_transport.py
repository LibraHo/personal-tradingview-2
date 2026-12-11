"""Exercise the gateway against disposable Unix sockets and local activity journals."""
from contextlib import closing
import importlib.util
import json
import os
from pathlib import Path
import socket
import sqlite3
import tempfile
import threading
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from fastapi import HTTPException
from app import opend_login_api as gateway


def legacy():
    if not (root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')):
        return gateway
    spec = importlib.util.spec_from_file_location('app._legacy_login', Path(root)/'app/opend_login_api.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def observe(fn, *args):
    try:
        return 'ok', fn(*args)
    except HTTPException as exc:
        return exc.status_code, exc.detail, getattr(exc,'not_started',None)


class OperatorLoginWire(unittest.TestCase):
    def test_input_matches_frozen_login_model(self):
        source = legacy()
        if source is gateway:
            self.skipTest('requires frozen login model')
        revision = 'revision_sample_01'
        template = {'action': 'account', 'revision': revision}
        def original(raw):
            try:
                model = source.LoginInput.model_validate_json(raw)
                value = model.value.get_secret_value()
                if len(value.encode()) > 512 or any(ord(c) < 32 or ord(c) == 127 for c in value):
                    raise ValueError()
                return model.action, model.revision, value
            except ValueError:
                raise HTTPException(422, '登录字段或格式不正确，请勿输入换行或控制字符') from None
        samples = [b'{}', b'null', b'{', b'[]', b'\xff',
                   b'{"action":null,"action":"account","revision":"revision_sample_01"}',
                   b'{"action":"account","revision":"revision_sample_01","value":NaN}',
                   b'{"action":"account","revision":"revision_sample_01","value":"\\ud800"}']
        fields = {
            'action': ('account', 'password', 'sms', 'captcha', 'request_sms', 'request_captcha',
                       'restart', 'status', None, {}, 1),
            'revision': ('a'*15, 'a'*16, '_-'*32, 'a'*65, 'a'*16+'\n', '云'*16, None),
            'value': (None, [], True, 0, '', '云'*170, '云'*171, 'x'*512, 'x'*513,
                      'x\n', 'x\x7f', 'x\x80', '🔑'*128, '🔑'*129),
            'extra': ('sample',),
        }
        samples.append(json.dumps(template).encode())
        for field, values in fields.items():
            samples.extend(json.dumps({**template,field:value}).encode() for value in values)
        for index, sample in enumerate(samples):
            with self.subTest(index=index):
                raw = bytearray(sample)
                self.assertEqual(observe(original, raw), observe(gateway.opend_login_input, raw, HTTPException))

    def test_disposable_socket_and_failure_classification(self):
        source = legacy()
        def run(module, path, body, chunks):
            received = []
            failures = []
            path.unlink(missing_ok=True)
            def server(listener):
                try:
                    with listener, closing(listener.accept()[0]) as peer:
                        peer.settimeout(2)
                        with peer.makefile('rb') as wire:
                            received.append(wire.readline())
                        for chunk in chunks:
                            peer.sendall(chunk)
                except (BrokenPipeError, ConnectionResetError):
                    pass
                except Exception as exc:
                    failures.append(exc)
            worker = None
            if chunks is not None:
                listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                listener.bind(str(path))
                listener.listen(1)
                listener.settimeout(2)
                worker = threading.Thread(target=server, args=(listener,), daemon=True)
                worker.start()
            with patch.dict(os.environ,OPEND_LOGIN_SOCKET=str(path)):
                result = observe(module.exchange, body)
            if worker:
                worker.join(3)
                self.assertFalse(worker.is_alive())
                self.assertFalse(failures)
                self.assertEqual(received, [(json.dumps(body,ensure_ascii=True)+'\n').encode()])
            return result, received

        response = '{"ok":true,"data":{"stage":"模拟","revision":"fixture"}}\n'.encode()
        prefix, suffix = b'{"ok":true,"data":"', b'"}\n'
        exact = prefix + b'a'*(400000-len(prefix)-len(suffix)) + suffix
        cases = []
        for action in ('status','restart','captcha_image','password'):
            body = {'action':action,'revision':'sample_revision_1234','value':'云端模拟值'}
            for chunks in (None, [], [response[:-1]], [response], [response[:5],response[5:]],
                           [b'{}\n'], [b'{"ok":1,"data":true}\n'], [b'bad\n'], [b'\xff\n'],
                           [b'{"ok":false,"code":"restart_not_started","message":"fixture"}\n'],
                           [response + b'ignored bytes']):
                cases.append((body,chunks))
        cases.extend([({'action':'status'},[exact]),({'action':'status'},[prefix+b'x'+exact[len(prefix):]])])
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'sidecar'
            for i,(body,chunks) in enumerate(cases):
                with self.subTest(case=i):
                    a = run(source,path,body,chunks)
                    b = run(gateway,path,body,chunks)
                    self.assertEqual(a,b)
            self.assertEqual(run(gateway,path,{'action':'status'},[response])[0],
                             ('ok',{'stage':'模拟','revision':'fixture'}))
            self.assertEqual(run(gateway,path,{'action':'restart'},None)[0][::2], (409,True))
            self.assertEqual(run(gateway,path,{'action':'restart'},[])[0][::2], (503,None))

    def test_read_only_restart_guard_with_older_journals(self):
        source = legacy()
        app = SimpleNamespace(state=SimpleNamespace(engine=SimpleNamespace(grant=None)))
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            def compare():
                a = observe(source.ensure_restart_safe, app, root)
                b = observe(gateway.ensure_restart_safe, app, root)
                self.assertEqual(a,b)
                return b
            self.assertEqual(compare()[0], 409)
            self.assertFalse(list(root.iterdir()))
            with closing(sqlite3.connect(root/'trading.sqlite3')) as db, db:
                db.executescript('CREATE TABLE operations(state TEXT); CREATE TABLE protection(data TEXT);')
            self.assertEqual(compare()[0], 409)
            with closing(sqlite3.connect(root/'strategies.sqlite3')) as db, db:
                db.execute('CREATE TABLE strategies(enabled INTEGER)')
            self.assertEqual(compare()[0],'ok')
            for plan,status in [({'state':'WAITING'},409),({'state':'PAUSED'},'ok'),({},'ok'),
                                (b'{"state":"PAUSED","value":NaN}', 'ok'),
                                ('{"state":"WAITING"}'.encode('utf-16'),409), (b'{' ,409)]:
                with closing(sqlite3.connect(root/'trading.sqlite3')) as db, db:
                    db.execute('DELETE FROM protection')
                    db.execute('INSERT INTO protection VALUES (?)',(json.dumps(plan) if isinstance(plan,dict) else plan,))
                self.assertEqual(compare()[0],status)
            with closing(sqlite3.connect(root/'trading.sqlite3')) as db, db:
                db.execute('UPDATE protection SET data=?',('null',))
            self.assertEqual(observe(gateway.ensure_restart_safe, app, root)[0],409)
            app.state.engine.grant={'owner':'fixture-user'}
            self.assertEqual(compare()[1],'请先锁定交易，再重启 OpenD 登录')

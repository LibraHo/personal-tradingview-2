"""Actual HTTP/TLS exchanges against a local gateway, with the frozen V1 client."""
import importlib.util
import json
import os
from pathlib import Path
import shutil
import ssl
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from fastapi import HTTPException
from app.agent_client import complete
from tests.agent_gateway_fixture import gateway


class CompletionContract(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.clients = [complete]
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if root:
            spec = importlib.util.spec_from_file_location('original_agent_client', Path(root)/'app/agent_client.py')
            reference = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(reference)
            cls.clients.append(reference.complete)

    def compare(self, url, expected, agent='agent_1-a', context=None):
        for client in self.clients:
            try:
                value = client(url, 'loopback-test', agent, '说明', context or {'中': [1e-9, 2**98, '\n']})
            except HTTPException as error:
                value = error.status_code, error.detail
            self.assertEqual(value, expected, (client, url, repr(value)[:160]))

    def test_wire_bodies_endpoints_and_content(self):
        service = self.enterContext(gateway())
        content = {'choices': [{'message': {'content': ' \u001e答复\t'}}]}
        for suffix in ('', '/', '/v1', '/v1/', '/custom', '/custom/v1', '/V1/'):
            endpoint = suffix.rstrip('/')
            api = endpoint + ('/chat/completions' if endpoint.endswith('/v1') else '/v1/chat/completions')
            for encoding in ('utf-8', 'utf-8-sig', 'utf-16', 'utf-32'):
                with self.subTest(suffix=suffix, encoding=encoding):
                    service.received.clear()
                    service.reply = 200, {}, json.dumps(content, ensure_ascii=False).encode(encoding)
                    self.compare(service.url+suffix, '答复')
                    for path, headers, body in service.received:
                        self.assertEqual((path, headers['authorization'], headers['content-type']),
                                         (api, 'Bearer loopback-test', 'application/json'))
                        payload = json.loads(body)
                        self.assertEqual((payload['stream'],payload['tool_choice'],payload['model']),
                                         (False,'none','openclaw/agent_1-a'))
                        self.assertEqual(body, service.received[0][2])

    def test_legacy_destination_syntax(self):
        from http.client import InvalidURL
        service = self.enterContext(gateway())
        service.reply = 200, {}, b'{"choices":[{"message":{"content":"ok"}}]}'
        for url in (' '+service.url, service.url.replace('http:', 'HTTP:'), service.url+'#', service.url+'?'):
            self.compare(url, 'ok')
        for marker in ('@', ':@'):
            self.compare(service.url.replace('//','//'+marker),(503,'OpenClaw 未及时响应，请稍后重试'))
        self.compare(service.url+'/中文',(502,'OpenClaw 返回的内容无效'))
        for client in self.clients:
            for url, message in [(service.url+'/a b', 'control characters'),('http://127.0.0.1:bad','nonnumeric port')]:
                with self.assertRaisesRegex(InvalidURL,message):
                    client(url,'test','agent','prompt',{})

    def test_limits_errors_and_no_redirect_or_proxy(self):
        service = self.enterContext(gateway())
        sink = self.enterContext(gateway())
        proxy = {k:sink.url for k in ('http_proxy','https_proxy','all_proxy','HTTP_PROXY','HTTPS_PROXY','ALL_PROXY')}
        self.enterContext(patch.dict(os.environ,{**proxy,'no_proxy':'','NO_PROXY':''}))
        invalid = 502,'OpenClaw 返回的内容无效'
        generic = 502,'OpenClaw 调用失败，请检查网关地址、接口开关和 Agent 配置'
        ok = b'{"choices":[{"finish_reason":"stop","message":{"content":"yes"}}]}'
        for status in (301,302,303,307,308,400,401,403,404,422,429,500,503):
            with self.subTest(status=status):
                service.reply=status,{'Location':sink.url},ok
                expected = ((502,'OpenClaw 凭证或权限无效') if status in (401,403)
                            else (429,'OpenClaw 请求过于频繁，请稍后重试') if status==429 else generic)
                self.compare(service.url,expected)
        self.assertFalse(sink.received)
        for n in (131071,131072,131073,262144):
            service.reply = 200,{},ok.ljust(n)
            self.compare(service.url, 'yes' if n<=131072 else invalid)
        for body in (b'',b'{}',b'\xff',b'[]',b'{"choices":[]}',b'{"choices":[null]}',
                     b'{"choices":[{"message":{"content":7}}]}', b'{"choices":[{"message":{"content":" "}}]}',
                     ok.replace(b'"stop"',b'"length"'), ok.replace(b'"stop"',b'false')):
            service.reply = 200,{},body
            self.compare(service.url,invalid)
        for bad_agent in ('','x'*81,'中','a b','a\n','a/1'):
            self.compare(service.url,(503,'请检查 OpenClaw Agent ID'),bad_agent)
        for bad_url in ('','ftp://host','//','https://user@host','http://host/#frag','https://host/?x'):
            self.compare(bad_url,(503,'请检查 OpenClaw 网关地址'))
        for client in self.clients:
            with self.assertRaises(ValueError):
                client(service.url,'test','a','prompt',{'number':float('nan')})

    @unittest.skipUnless(shutil.which('openssl'), 'openssl required for the local TLS certificate')
    def test_private_ca_verify_and_failed_handshake(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        def openssl(*args):
            subprocess.run(['openssl',*args],cwd=root,check=True,capture_output=True)
        openssl('req','-x509','-newkey','rsa:2048','-nodes','-days','1','-subj','/CN=Test issuer',
                '-addext','basicConstraints=critical,CA:TRUE','-addext','keyUsage=critical,keyCertSign,cRLSign',
                '-keyout','ca.key','-out','ca.pem')
        openssl('req','-new','-newkey','rsa:2048','-nodes','-subj','/CN=private-gateway','-keyout','key','-out','req')
        (root/'extensions').write_text('basicConstraints=critical,CA:FALSE\nsubjectAltName=IP:127.0.0.1\n'
                                       'keyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n')
        openssl('x509','-req','-in','req','-CA','ca.pem','-CAkey','ca.key','-CAcreateserial','-days','1',
                '-extfile','extensions','-out','cert')
        tls=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(root/'cert',root/'key')
        service=self.enterContext(gateway(tls))
        service.reply=200,{},b'{"choices":[{"message":{"content":"ok"}}]}'
        down=503,'OpenClaw 未及时响应，请稍后重试'
        self.compare(service.url,down)
        with patch.dict(os.environ,{'SSL_CERT_FILE':str(root/'ca.pem')}):
            self.compare(service.url,'ok')
            self.compare(service.url.replace('127.0.0.1','localhost'),down)
        self.assertEqual(len(service.received),len(self.clients))

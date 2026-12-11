"""Compare the real HTTP exchange and durable outcome against a loopback V1 receiver."""
import json
import os
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch

from app import notifications
from tests.test_notification_receipts import reference
from tests.agent_gateway_fixture import gateway, local_certificate


class WebhookTransportParity(unittest.TestCase):
    def setUp(self):
        self.receiver=self.enterContext(gateway())
        self.modules=(reference(), notifications)
        self.env=self.enterContext(patch.dict(os.environ,{'no_proxy':'*','NO_PROXY':'*'}))

    def replay(self,reply,expected,*,url=None,receiver=None,headers=None,**config):
        target=receiver or self.receiver
        target.reply=reply
        creds=json.dumps({'url':url or target.url+'/test?p=%E7%9B%98#not-transmitted','headers':headers or {}})
        config=json.dumps({'title_field':'subject','body_field':'body','format':'json','success_field':'','success_value':'',
                           'extra_fields':{'stock':'测试','subject':'覆写','z':' +&\n'},**config})
        message=json.dumps({'title':'开盘','body':'回执 <b> 🛎'})
        traces=[]
        for module in self.modules:
            before=len(target.received)
            with patch.object(notifications,'send_webhook',module.send_webhook), patch.object(notifications,'Rejected',module.Rejected):
                value=notifications.dispatch(creds,config,message,None)
            self.assertEqual(value,expected)
            received=target.received[before:]
            traces.append([(path,{k.lower():v for k,v in hdr.items()},data) for path,hdr,data in received])
        self.assertEqual(traces[0],traces[1])
        return traces[-1]

    def test_body_headers_and_response_decisions(self):
        for fmt in ('json','form'):
            for headers in ({},{'Content-Type':'ignored','User-Agent':'custom-test','Accept-Encoding':'identity','X-Remark':'a=b'},
                            {'content-type':'lower','X-Key':'synthetic'}):
                received=self.replay((201,{},b'invalid JSON'),('accepted',None),format=fmt,headers=headers)
                self.assertEqual(len(received),1)
                self.assertEqual(received[0][0],'/test?p=%E7%9B%98')
        for encoding in ('utf-8','utf-8-sig','utf-16','utf-32'):
            for ack,match in [(True,'TRUE'),(1,'1'),('OK','ok'),(None,'None'),({'a':1},"{'a': 1}")]:
                self.replay((200,{},json.dumps({'body':{'ok':ack}}).encode(encoding)),('accepted',None),
                            success_field='body.ok',success_value=match)
        for data,outcome in [(b'null',('unknown',None)),(b'{"body":{}}',('unknown',None)),
                (b'{"body":{"ok":2}}',('rejected','响应字段与配置的成功值不符')),(b'broken',('unknown',None)),
                (b' '*(65536-17)+b'{"body":{"ok":1}}'+b'more',('accepted',None)),
                (b' '*65536+b'{"body":{"ok":1}}',('unknown',None))]:
            self.replay((200,{},data),outcome,success_field='body.ok',success_value='1')

    def test_http_failures_and_redirects_do_not_forward(self):
        dest=self.enterContext(gateway())
        for status in (300,301,302,303,307,308,400,401,404,429,500,502,503,504):
            self.replay((status,{'Location':dest.url},b'error'),('http',status),headers={'Authorization':'test-only'})
        self.assertEqual(dest.received,[])

    def test_proxy_wire_form_and_bypass(self):
        proxy=self.enterContext(gateway())
        with patch.dict(os.environ,{'http_proxy':proxy.url,'HTTP_PROXY':proxy.url,'no_proxy':'','NO_PROXY':''}):
            received=self.replay((200,{},b''),('accepted',None),url=self.receiver.url+'/inbox',receiver=proxy)
            self.assertEqual(received[0][0],self.receiver.url+'/inbox')
            with patch.dict(os.environ,{'no_proxy':'127.0.0.1'}):
                self.assertEqual(self.replay((204,{},b''),('accepted',None),url=self.receiver.url+'/ok')[0][0],'/ok')

    @unittest.skipUnless(shutil.which('openssl'),'openssl required for the loopback TLS certificate')
    def test_receiver_ca_and_hostname(self):
        root=Path(self.enterContext(tempfile.TemporaryDirectory()))
        receiver=self.enterContext(gateway(local_certificate(root)))
        self.replay((200,{},b''),('unknown',None),receiver=receiver)
        with patch.dict(os.environ,{'SSL_CERT_FILE':str(root/'ca.pem')}):
            self.replay((200,{},b''),('accepted',None),receiver=receiver)
            self.replay((200,{},b''),('unknown',None),receiver=receiver,url=receiver.url.replace('127.0.0.1','localhost'))

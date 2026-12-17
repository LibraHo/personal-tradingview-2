"""Compare the public server's HTTPS handoff against the V1 production page."""
import argparse
from contextlib import contextmanager
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import ssl
import subprocess
import tempfile
from threading import Thread

from check_indicator_guide import inspect_page


REPLAY = """(async()=>{
 for(let i=0;i<150&&!window.destination&&(!document.querySelector('.trade-login h2')||document.documentElement.dataset.theme!==EXPECTED_THEME);i++)
  await new Promise(resolve=>requestAnimationFrame(resolve));
 if(window.destination)return {destination:window.destination};
 const page=document.querySelector('.trade-login');
 return {heading:page.querySelector('h2').textContent,paragraphs:[...page.querySelectorAll('p')].map(p=>p.textContent),
  links:[...page.querySelectorAll('a')].map(a=>[a.textContent,a.getAttribute('href')]),
  theme:document.documentElement.dataset.theme};
})()"""


@contextmanager
def serve(dist, tls, cert, key):
    requests = []
    class Handler(SimpleHTTPRequestHandler):
        def __init__(self,*args,**kw):
            super().__init__(*args,directory=str(dist),**kw)
        def log_message(self,*args):
            pass
        def do_GET(self):
            path=self.path.split('?')[0]
            requests.append(path)
            if path.rstrip('/') in ('/chart','/trade'):
                data=(dist/'index.html').read_text().replace('<head>',"""<head><script>
                  navigation.addEventListener('navigate',event=>{
                    window.destination=event.destination.url;
                    event.preventDefault();
                  });
                </script>""").replace('<html ', '<html data-market-entry="public" data-lan-origin="https://127.0.0.1:9555" ',1).encode()
                content='text/html; charset=utf-8'
            elif path.startswith('/api/'):
                data=json.dumps({'value':'light'}).encode()
                content='application/json'
            else:
                return super().do_GET()
            self.send_response(200)
            self.send_header('Content-Type',content)
            self.end_headers()
            self.wfile.write(data)
    with ThreadingHTTPServer(('127.0.0.1',0),Handler) as server:
        if tls:
            ctx=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.load_cert_chain(cert,key)
            server.socket=ctx.wrap_socket(server.socket,server_side=True)
        thread=Thread(target=server.serve_forever,daemon=True)
        thread.start()
        try:
            yield ('https' if tls else 'http')+'://127.0.0.1:'+str(server.server_port),requests
        finally:
            server.shutdown()
            thread.join()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dist',type=Path,required=True)
    parser.add_argument('--v1',type=Path)
    args=parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        cert,key=Path(temp)/'cert.pem',Path(temp)/'key.pem'
        subprocess.run(['openssl','req','-x509','-newkey','rsa:2048','-nodes','-days','1','-subj','/CN=localhost',
                        '-keyout',key,'-out',cert],check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        for route,tls,width in [('/trade?acc=paper',False,1100),('/chart/?intent=agents&x=%26',False,390),('/chart?intent=',True,1100)]:
            answers=[]
            for dist in ([args.v1/'app/static',args.dist] if args.v1 else [args.dist]):
                with serve(dist,tls,cert,key) as (origin,requests):
                    state=inspect_page(origin+route,width,'light',REPLAY,tls)
                    if not tls:
                        path,query=route.split('?',1)
                        assert state=={'destination':'https://127.0.0.1:9555'+path.rstrip('/')+'?'+query},state
                        assert not any(r.startswith('/api/') for r in requests),requests
                        answers.append(state)
                        continue
                    assert state['theme']=='light' and state['heading']=='打开安全入口',state
                    assert state['links'][-1]==['返回行情','/'],state
                    assert len(state['links'])==1 and 'PUBLIC_TRADING_URL' in state['paragraphs'][0],state
                    theme_path='/api/market/settings/theme' if route.startswith('/trade') else '/api/settings/theme'
                    assert {r for r in requests if r.startswith('/api/')}=={theme_path},requests
                    if dist==args.dist:
                        assert not any('/main-' in r and r.endswith('.js') for r in requests),requests
                    answers.append(state)
            assert all(state==answers[0] for state in answers),answers
            print(f'{width}px {route}: secure entry verified')


if __name__=='__main__':
    main()

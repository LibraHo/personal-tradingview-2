"""Compare the production guide with a frozen V1 bundle in local Chromium."""
import argparse
import asyncio
from contextlib import contextmanager
import hashlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import shutil
import tempfile
import threading
from urllib.request import urlopen
import websockets

from check_main_candles import process, wait_until

REPLAY = """(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 for(let i=0;i<150&&(!document.querySelector('.guide-reading h2')||document.documentElement.dataset.theme!==EXPECTED_THEME);i++)await frame();
 const nav=document.querySelector('nav'),input=document.querySelector('input[type=search]');
 const article=()=>document.querySelector('.guide-reading');
 const state=()=>({query:input.value,options:[...(document.querySelector('select')?.options||[])].map(o=>[o.value,o.text]),
   picked:document.querySelector('select')?.value??null,selected:nav.querySelector('[aria-current=page]')?.textContent,
   title:article().querySelector('h2').textContent,hash:location.hash,theme:document.documentElement.dataset.theme});
 const initial=state(),answers={},searches=[];
 const names=initial.options.map(pair=>pair[0]);
 for(const name of names){
   const select=document.querySelector('select');
   select.value=name;select.dispatchEvent(new Event('change',{bubbles:true}));await frame();
   answers[name]=[...article().children].map(el=>[el.tagName,el.textContent,el.getAttribute('href'),el.getAttribute('target'),el.getAttribute('rel')]);
 }
 const type=async text=>{
   Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input,text);
   input.dispatchEvent(new Event('input',{bubbles:true}));await frame();
 };
 for(const term of ['macd','神奇九轉','VI 趋势','  ','六脉主图','🧪','MACD\\uFEFFshort']){
   await type(term);searches.push(state());
 }
 await type('🧪');article().querySelector('button').click();await frame();
 const cleared=state();
 location.hash='MACD';await new Promise(r=>window.addEventListener('hashchange',r,{once:true}));await frame();
 nav.querySelector('button').click();await frame();
 const chosen=state();
 const nextHash=()=>new Promise(r=>window.addEventListener('hashchange',r,{once:true}));const backward=nextHash();history.back();await backward;await frame();const back=state();
 const onward=nextHash();history.forward();await onward;await frame();const forward=state();
 const geometry=selectors=>selectors.map(s=>{const el=document.querySelector(s),r=el.getBoundingClientRect(),css=getComputedStyle(el);
   return [s,r.x,r.y,r.width,r.height,css.display,css.fontFamily,css.fontSize,css.color,css.backgroundColor]});
 const layout=geometry(['.guide-library','h1','.guide-query','nav','select','article','article h2']);
 const link=document.querySelector('header a').getAttribute('href');
 return {initial,answers,searches,cleared,chosen,back,forward,layout,link};
})()"""

@contextmanager
def serve(path,theme):
    requests=[]
    class Handler(SimpleHTTPRequestHandler):
        def __init__(self,*args,**kw):
            super().__init__(*args,directory=str(path),**kw)
        def log_message(self,*args): pass
        def do_GET(self):
            route=self.path.split('?')[0]
            requests.append(route)
            if route in ('/chart','/trade','/'):self.path='/index.html'
            elif route.startswith('/api/'):
                raw=json.dumps({'value':theme}).encode()
                self.send_response(200);self.send_header('Content-type','application/json');self.end_headers();self.wfile.write(raw);return
            super().do_GET()
    with ThreadingHTTPServer(('127.0.0.1',0),Handler) as server:
        thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
        try:yield f'http://127.0.0.1:{server.server_port}',requests
        finally:server.shutdown();thread.join()

async def capture(socket,width,url,theme,replay=REPLAY):
    async with websockets.connect(socket,max_size=8*1024*1024) as ws:
        seq=0
        async def send(method,params):
            nonlocal seq
            seq+=1
            await ws.send(json.dumps(dict(id=seq,method=method,params=params)))
            while True:
                result=json.loads(await ws.recv())
                if result.get('id')==seq:return result['result']
        await send('Emulation.setDeviceMetricsOverride',dict(width=width,height=800,deviceScaleFactor=1,mobile=False))
        await send('Page.enable',{})
        await send('Page.navigate',{'url':url})
        while json.loads(await ws.recv()).get('method')!='Page.loadEventFired':pass
        value=await send('Runtime.evaluate',dict(expression=replay.replace('EXPECTED_THEME',json.dumps(theme)),awaitPromise=True,returnByValue=True,userGesture=True))
        if 'exceptionDetails' in value:raise RuntimeError(value['exceptionDetails'])
        return value['result']['value']

def inspect_page(url,width,theme,replay=REPLAY,ignore_test_certificate=False):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as profile:
        chrome=shutil.which('chromium') or shutil.which('google-chrome')
        flags=['--ignore-certificate-errors'] if ignore_test_certificate else []
        with process([chrome,'--headless','--no-sandbox','--disable-dev-shm-usage','--no-proxy-server',
                      '--disable-background-networking','--user-data-dir='+profile,'--remote-debugging-port=0',*flags,'about:blank']) as child:
            port=wait_until(lambda:(Path(profile)/'DevToolsActivePort').read_text().splitlines()[0],child)
            def page_socket():
                with urlopen(f'http://127.0.0.1:{port}/json/list',timeout=4) as reply:
                    return [tab['webSocketDebuggerUrl'] for tab in json.load(reply) if tab['type']=='page'][0]
            socket=wait_until(page_socket,child)
            return asyncio.run(asyncio.wait_for(capture(socket,width,url,theme,replay),60))

def run(path,width,route,theme,migrated):
    with serve(path,theme) as (origin,requests):
        result=inspect_page(origin+route+'?view=indicator-guide#MACD',width,theme)
        if migrated:
            assert not any('/main-' in r and r.endswith('.js') for r in requests),requests
        api=set(r for r in requests if r.startswith('/api/'))
        assert api=={'/api/market/settings/theme' if route in ('/chart','/trade') else '/api/settings/theme'},api
        assert result['initial']['picked']=='MACD' and result['initial']['theme']==theme
        assert result['back']['picked']=='MACD' and result['forward']['picked']=='SIXPULSE_SIGNAL',[(k,result[k]['picked'],result[k]['hash']) for k in ('chosen','back','forward')]
        assert result['link']==route
        return result

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',type=Path,help='frozen checkout containing app/static')
    parser.add_argument('--dist',type=Path,default=Path(__file__).resolve().parents[1]/'app/static')
    args=parser.parse_args()
    for width,route,theme in [(1100,'/','dark'),(1100,'/chart','light'),(390,'/trade','light')]:
        new=run(args.dist,width,route,theme,True)
        if args.v1:
            old=run(args.v1/'app/static',width,route,theme,False)
            for key,expected in old.items():
                if expected==new[key]:continue
                if isinstance(expected,dict):
                    first=next((k for k in expected if expected[k]!=new[key].get(k)),None)
                    raise AssertionError((key,first,expected.get(first),new[key].get(first)))
                raise AssertionError((key,expected,new[key]))
        digest=hashlib.sha256(json.dumps(new['answers'],sort_keys=True).encode()).hexdigest()
        assert digest=='bad37db03efc97603112f4e1891f2e24b8253622484ccb047a85115be8500b34',digest
        assert new['searches'][5]['picked'] is None and new['cleared']['query']==''
        assert len(new['cleared']['options'])==len(new['answers'])==62
        print(f'{width}px {route} {theme}: {len(new["answers"])} guides and navigation verified')


if __name__=='__main__':main()

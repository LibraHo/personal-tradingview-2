"""Compare the production guide with a frozen V1 bundle in local Chromium."""
import argparse
import asyncio
from contextlib import contextmanager
import hashlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import threading
import websockets

from check_main_candles import browser_page

REPLAY = """(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 for(let i=0;i<150&&(!document.querySelector('.guide-reading h2')||document.documentElement.dataset.theme!==EXPECTED_THEME);i++)await frame();
 const nav=document.querySelector('nav'),input=document.querySelector('input[type=search]');
 const article=()=>document.querySelector('.guide-reading');
 const state=()=>({query:input.value,options:[...(document.querySelector('select')?.options||[])].map(o=>[o.value,o.text]),
   picked:document.querySelector('select')?.value??null,selected:nav.querySelector('[aria-current=page]')?.textContent,
   title:article().querySelector('h2').textContent,hash:location.hash,theme:document.documentElement.dataset.theme});
 const initial=state(),answers={},searches=[];
 const figure=article().querySelector('.macd-figure');
 if(figure){
   const image=figure.querySelector('img'), viewport=figure.querySelector('.macd-viewport');
   const images=new Set(),notes=new Set();
   const checkTarget=async()=>{
     await image.decode();await frame();
     const box=viewport.getBoundingClientRect(),target=figure.querySelector('i').getBoundingClientRect();
     if(image.naturalWidth!==1174||image.naturalHeight!==267||target.width<10||
        target.left<box.left||target.right>box.right||target.top<box.top||target.bottom>box.bottom)
       throw Error('Screenshot or highlight out of bounds: '+image.alt);
     images.add(image.src);
   };
   if(document.querySelector('aside').getBoundingClientRect().bottom>article().querySelector('h2').getBoundingClientRect().top && innerWidth<=680)
     throw Error('Guide controls overlap heading');
   for(const button of figure.querySelectorAll('.macd-keys button')){
     button.click();await checkTarget();
     if(button.getAttribute('aria-pressed')!=='true')throw Error('Legend selection failed');
     notes.add(figure.querySelector('p').textContent);
   }
   if(images.size!==2||notes.size!==15)throw Error('Missing MACD examples');
   const zoom=figure.querySelector('figcaption button');
   zoom.click();await checkTarget();zoom.click();await checkTarget();
   const observation=article().querySelector('#MACD-observations');
   const horizons=observation.querySelectorAll('.macd-horizon button'),more=observation.querySelector('.macd-more');
   const periods=observation.querySelectorAll('.macd-period button');
   const rows=()=>observation.querySelectorAll('tbody tr');
   if(horizons.length!==5||rows().length!==10||!rows()[7].textContent.includes('19 / 25')||
      !rows()[7].textContent.includes('76.0%'))throw Error('MACD observation default');
   horizons[0].click();more.click();await frame();
   if(rows().length!==19||!rows()[7].textContent.includes('15 / 27')||
      !rows()[12].textContent.includes('无样本')||article().scrollWidth>article().clientWidth)
     throw Error('MACD observation details');
   horizons[2].click();periods[1].click();await frame();
   if(!rows()[7].textContent.includes('157 / 296')||!rows()[7].textContent.includes('53.0%')||
      !rows()[12].textContent.includes('0 / 1')||horizons[2].textContent!=='第 5 根')
     throw Error('MACD 30 minute results');
   more.click();periods[0].click();await frame();
 }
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
    flags=['--no-sandbox']
    if ignore_test_certificate:
        flags.append('--ignore-certificate-errors')
    with browser_page('about:blank',flags) as endpoint:
        return asyncio.run(asyncio.wait_for(capture(endpoint,width,url,theme,replay),60))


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
        additions={'PRICE_GAP','YAOQI_CHANNEL','YAOQI_SIGNAL','YAOQI_VOLUME','FS_AMOUNT','FS_BURST','FS_ENERGY','FS_EYE','FS_MACD','FS_STRENGTH','SUPER_CHIEF'}
        assert additions <= new['answers'].keys()
        macd=' '.join(row[1] for row in new['answers']['MACD'])
        for term in ['点图例看标记','2 × (DIF − DEA)','OBV','量能线怎么看','钱袋、笑脸和黄灯怎么配合看','量能先于 DIF 拐头','0.001','低位金叉','二次金叉','动能转折','斐波那契','底背离','底钝化','死叉不死','金叉不金','下行时变浅']:
            assert term in macd,term
        # Freeze the other guides as shipped in v2.17.5, including DER and CHANLUN.
        others={k:v for k,v in new['answers'].items() if k!='MACD'}
        assert hashlib.sha256(json.dumps(others,sort_keys=True).encode()).hexdigest()=='494d8b8e8867f2143b29f54d4667249c207e00e00dd1c89c78ae0b68dbde62e9'
        legacy={k:v for k,v in others.items() if k not in additions}
        digest=hashlib.sha256(json.dumps(legacy,sort_keys=True).encode()).hexdigest()
        assert digest=='1315e0c57701a808277c166f0fc8b54f306b06ca4fc9f33601697230c6725c10',digest
        assert new['searches'][5]['picked'] is None and new['cleared']['query']==''
        assert len(new['cleared']['options'])==len(new['answers'])==75
        print(f'{width}px {route} {theme}: {len(new["answers"])} guides and navigation verified')


if __name__=='__main__':main()

"""Replay the production operator login in Chromium with only in-memory authentication."""
import argparse
from contextlib import contextmanager
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread
from check_indicator_guide import inspect_page

MOCK = r"""<script>
window.authReads=[];window.posts=[];window.writes=[];window.otherCalls=[];
const net=window.fetch.bind(window);
window.fetch=(url,init={})=>{
 if(typeof url!=='string'||!url.startsWith('/api/'))return net(url,init);
 const reply=(code,data)=>Promise.resolve(new Response(JSON.stringify(data),{status:code,headers:{'Content-Type':'application/json'}}));
 if(url.endsWith('/settings/theme')){if(init.body)window.fixtureTheme=JSON.parse(init.body).value;return reply(200,{value:window.fixtureTheme||'dark'})}
 if(url==='/api/trade/auth')return new Promise(resolve=>authReads.push(data=>resolve(reply(200,data))));
 if(['/api/trade/login','/api/trade/setup'].includes(url))return new Promise(resolve=>{
   writes.push([url,init.method,init.credentials,init.headers['X-CSRF-Token'],JSON.parse(init.body)]);
   posts.push((code,data)=>resolve(reply(code,data)));
 });
 otherCalls.push(url);
 if(url==='/api/trade/accounts')return reply(200,{accounts:[]});
 if(url==='/api/trade/presets')return reply(200,{quantities:[10],stops:[2]});
 if(url==='/api/trade/logout')return reply(200,{message:'已退出'});
 return reply(200,{});
};
</script>"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async fn=>{for(let i=0;i<180;i++){if(fn())return;await frame()}throw Error('login timed out '+location.pathname+' '+document.body.innerText.slice(0,180))};
 const setup=location.search.includes('setup=1'),chart=location.pathname.startsWith('/chart');
 const ready=()=>document.querySelector('.trade-login-card');
 const card=()=>document.querySelector('.trade-login-card'),form=()=>card().querySelector('form');
 const button=()=>form().querySelector('button'),pwd=()=>card().querySelector('[aria-label="平台密码"]');
 const token=()=>card().querySelector('[aria-label="一次性初始化码"]');
 const state=()=>({heading:card().querySelector('h1').textContent,
    labels:[...card().querySelectorAll('label')].map(l=>[l.textContent,l.querySelector('input').autocomplete]),
    texts:[...card().querySelectorAll('p,small,.trade-brand,.trade-lock-note')].map(n=>n.textContent),
    button:[button().textContent,button().disabled],theme:document.documentElement.dataset.theme,
    alert:card().querySelector('.trade-error')?.textContent||'',notice:card().querySelector('.trade-notice')?.textContent||'',
    size:[card(),card().querySelector('h1'),form(),button(),pwd()].map(n=>{const r=n.getBoundingClientRect();return [r.x,r.y,r.width,r.height]}),
    hash:location.hash,documentTitle:document.title});
 const fill=(el,v)=>{Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(el,v);el.dispatchEvent(new Event('input',{bubbles:true}));};
 await until(()=>authReads.length===1);
 if(chart){authReads[0]({authenticated:false});await until(()=>authReads.length===2)}
 await until(ready);
 const pending=state();
 authReads.at(-1)({authenticated:false,setup_required:setup});
 await until(()=>!button().disabled&&!card().querySelector('.theme-toggle').disabled);
 const loaded=state();
 const initialCode=token()?.value;
 card().querySelector('.theme-toggle').click();await until(()=>document.documentElement.dataset.theme==='light');
 const field=pwd();field.focus();fill(field,'synthetic password');
 if(token())fill(token(),'fixture setup');
 button().click();await until(()=>posts.length===1&&button().disabled);
 const busy=state();
 button().click();posts[0](403,{detail:'测试 <img src=x> & 拒绝'});
 await until(()=>card().querySelector('.trade-error')&&!button().disabled);
 const refused=state();
 const retained=pwd()===field&&pwd().value==='synthetic password'&&!card().querySelector('.trade-error img');
 const eager=performance.getEntriesByType('resource').some(e=>/\/main-[^/]+\.js$/.test(e.name));
 if(!chart){
   field.focus();fill(field,'another synthetic password');button().click();await until(()=>posts.length===2);
   posts[1](200,{authenticated:true,csrf:'fixture-csrf'});await until(()=>document.querySelector('.trade-header')&&otherCalls.includes('/api/trade/presets'));
   const logout=[...document.querySelectorAll('.trade-header button')].find(b=>b.textContent.trim()==='退出');
   await until(()=>!logout.disabled);logout.click();await until(ready);
   await until(()=>!button().disabled);
 }
 return {pending,loaded,busy,refused,initialCode,retained,eager,writes,reads:authReads.length,
   after:chart?null:[pwd().value,token()?.value||'',card().querySelector('.trade-notice')?.textContent]};
})()"""

EXISTING = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const wait=async f=>{for(let i=0;i<180;i++){if(f())return;await frame()}throw Error('session handoff timed out '+otherCalls.join(','))};
 await wait(()=>authReads.length===1);
 const chart=location.pathname==='/chart';
 const before=otherCalls.slice();
 authReads[0]({authenticated:true,csrf:'existing-fixture'});
 await wait(()=>chart?otherCalls.some(p=>p.startsWith('/api/market/')&&!p.endsWith('/settings/theme')):!!document.querySelector('.trade-header'));
 return {reads:authReads.length,before,login:!!document.querySelector('.trade-login-card'),writes:writes.length,
    loaded:!chart?!!document.querySelector('.trade-header'):otherCalls.some(p=>p.startsWith('/api/market/'))};
})()"""

@contextmanager
def serve(dist, mock=MOCK, tls=None):
    class Handler(SimpleHTTPRequestHandler):
        def __init__(self,*args,**kwargs):super().__init__(*args,directory=str(dist),**kwargs)
        def log_message(self,*args):pass
        def do_GET(self):
            if self.path.split('?')[0].rstrip('/') not in ('','/trade','/chart'):
                return super().do_GET()
            data=(dist/'index.html').read_text().replace('<head>','<head>'+mock,1).encode()
            self.send_response(200);self.send_header('Content-Type','text/html; charset=utf-8')
            self.end_headers();self.wfile.write(data)
    class FixtureServer(ThreadingHTTPServer):
        request_queue_size=64
    with FixtureServer(('127.0.0.1',0),Handler) as http:
        if tls:
            http.socket=tls.wrap_socket(http.socket,server_side=True)
        thread=Thread(target=http.serve_forever,daemon=True);thread.start()
        try:yield ('https' if tls else 'http')+'://127.0.0.1:'+str(http.server_port)
        finally:http.shutdown();thread.join()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',type=Path)
    parser.add_argument('--dist',type=Path,default=Path(__file__).resolve().parents[1]/'app/static')
    args=parser.parse_args()
    for route,width,setup in [('/trade',1100,True),('/trade/',390,False),('/chart',390,True)]:
        def run(dist):
            with serve(dist) as origin:
                return inspect_page(origin+route+f'?setup={int(setup)}#setup=code%20%26%20test',width,'dark',REPLAY)
        new=run(args.dist)
        assert not new.pop('eager') and new['retained'],new
        assert new['pending']['button']==['登录',True] and new['busy']['button']==['正在验证…',True],new
        assert new['loaded']['hash']=='' and new['loaded']['button']==['设置并进入' if setup else '登录',False]
        assert new.get('initialCode')==('code & test' if setup else None)
        assert new['writes'][0]==['/api/trade/'+('setup' if setup else 'login'),'POST','same-origin','',{
            'password':'synthetic password','setup_code':'fixture setup' if setup else 'code & test'}],new
        if route.startswith('/trade'):assert new['after']==['','','已退出'],new
        if args.v1:
            old=run(args.v1/'app/static');old.pop('eager')
            assert new==old,[(k,new[k],old[k]) for k in new if new[k]!=old[k]]
        print(f'{width}px {route}: login fields, theme, rejection and submitted requests verified')

    for route in ('/trade','/chart'):
        for dist in ([args.dist,args.v1/'app/static'] if args.v1 else [args.dist]):
            with serve(dist) as origin:
                value=inspect_page(origin+route,1100,'dark',EXISTING)
            assert value=={'reads':1,'before':[],'login':False,'writes':0,'loaded':True},value
        print(f'{route}: existing session entered the application after one auth read')

if __name__=='__main__':main()

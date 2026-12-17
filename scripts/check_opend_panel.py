"""Replay the OpenD settings panel in production bundles using an in-memory login adapter."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK = r"""<script>
const net=fetch.bind(window), interval=window.setInterval.bind(window);
const pending=[],writes=[];
window.setInterval=(fn,ms,...args)=>ms===2000?(window.pollOpenD=fn,interval(()=>{},ms)):interval(fn,ms,...args);
window.fetch=(url,init={})=>{
 if(typeof url!=='string'||!url.startsWith('/api/'))return net(url,init);
 const reply=(data,code=200)=>new Response(JSON.stringify(data),{status:code});
 if(url==='/api/trade/auth')return Promise.resolve(reply({authenticated:true,csrf:'fixture'}));
 if(url.includes('/opend/')){
   const route=url.split('/').pop();
   if(route==='input')writes.push([JSON.parse(init.body),init.headers['X-CSRF-Token']]);
   return new Promise(resolve=>pending.push({route,respond:(s,d)=>resolve(reply(d,s))}));
 }
 if(url.includes('/status?market='))return Promise.resolve(reply({opend_configured:true,routes:{},capabilities:{}}));
 if(url.endsWith('/settings/theme'))return Promise.resolve(reply({value:'dark'}));
 if(url.endsWith('/settings/workspace'))return Promise.resolve(reply({value:{}}));
 return new Promise(()=>{});
};
</script>"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const wait=async fn=>{for(let i=0;i<280;i++){if(fn())return;await frame()}throw Error(document.body.innerText.slice(-550)+' '+pending.map(p=>p.route))};
 const panel=()=>document.querySelector('.opend-panel');
 const btn=(t)=>[...panel().querySelectorAll('button')].find(b=>b.textContent===t);
 const input=()=>panel().querySelector('input');
 const click=name=>{const b=btn(name);b.focus();b.click()};
 const snapshot=()=>({text:panel().innerText,size:[panel().offsetWidth,panel().offsetHeight],
   fields:input()?[input().type,input().inputMode,input().autocomplete,input().maxLength,input().value,input().placeholder,document.activeElement===input()]:[],
   buttons:[...panel().querySelectorAll('button')].map(b=>[b.textContent,b.ariaLabel,b.disabled]),
   images:[...panel().querySelectorAll('img')].map(i=>i.alt),
   link:panel().querySelector('a')?.href.replace(location.origin,'HERE').replace(/127\.0\.0\.1:\d+/,'fixture-host')});
 const fill=async v=>{Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input(),v);input().dispatchEvent(new Event('input',{bubbles:true}));await frame()};
 const answer=async(i,route,code,data)=>{await wait(()=>pending.length>i);await frame();if(pending[i].route!==route)throw Error('unexpected '+i+' '+pending[i].route);pending[i].respond(code,data);await new Promise(r=>setTimeout(r,90));await frame()};
 const status=(stage,revision='fixture_revision_01')=>({available:true,stage,revision,version:'1.2',message:'模拟 <b>状态</b>',retry_allowed:stage==='error'});
 if(location.pathname==='/'){
   await wait(()=>document.querySelector('.access-prompt'));
   if(panel()||pending.length)throw Error('private connection panel exposed');
   return {states:[{locked:true}],writes};
 }
 await wait(panel);
 const states=[snapshot()];
 if(location.pathname==='/')return {states,writes};
 if(location.search.includes('disabled')){await answer(0,'status',404,{});states.push(snapshot());return {states,writes}}
 await answer(0,'status',200,status('account'));states.push(snapshot());
 await fill('mock account');window.pollOpenD();await wait(()=>pending.length===2);
 click('下一步');await wait(()=>pending.length===3);await frame();states.push(snapshot());
 await answer(1,'status',401,{});await answer(2,'input',200,status('password','fixture_revision_02'));states.push(snapshot());
 await answer(3,'status',200,status('password','fixture_revision_02'));await fill('fake password');
 window.pollOpenD();await answer(4,'status',200,status('password','fixture_revision_02'));states.push(snapshot());
 window.pollOpenD();await answer(5,'status',200,status('sms'));states.push(snapshot());
 click('发送手机验证码');await answer(6,'input',200,status('sms'));await answer(7,'status',200,status('sms'));states.push(snapshot());
 window.pollOpenD();await answer(8,'status',200,status('captcha'));states.push(snapshot());
 await answer(9,'captcha',200,{image:'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw=='});states.push(snapshot());
 click('获取图形验证码');await answer(10,'input',409,{detail:'过期 <b>请刷新</b>'});await answer(11,'status',200,status('error'));states.push(snapshot());
 panel().querySelector('summary').click();await frame();click('重启 OpenD 并重新登录');await answer(12,'input',200,status('starting'));await answer(13,'status',200,status('ready'));states.push(snapshot());
 window.pollOpenD();await answer(14,'status',503,{detail:'模拟读取失败'});states.push(snapshot());
 window.pollOpenD();await answer(15,'status',401,{});states.push(snapshot());
 return {states,writes};
})()"""

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',type=Path)
    parser.add_argument('--dist',type=Path,default=Path(__file__).resolve().parents[1]/'app/static')
    args=parser.parse_args()
    for route,width in [('/',1100),('/chart',390),('/chart',1100),('/chart',700)]:
        path=route+'?settings=connection'+('&disabled=1' if width==700 else '')
        def run(dist):
            with serve(dist,mock=MOCK) as origin:
                return inspect_page(origin+path,width,'dark',REPLAY)
        actual=run(args.dist)
        if len(actual['states'])>2:
            assert [w[0]['action'] for w in actual['writes']]==['account','request_sms','request_captcha','restart']
            assert all(w[1]=='fixture' for w in actual['writes'])
            assert all('fake password' not in str(w) for w in actual['writes'])
            assert '请重新登录' in actual['states'][-1]['text']
        if args.v1:
            prior=run(args.v1/'app/static')
            assert actual['writes']==prior['writes'],(actual['writes'],prior['writes'])
            assert len(actual['states'])==len(prior['states'])
            for i,(old,new) in enumerate(zip(prior['states'],actual['states'])):
                assert old==new,(route,width,i,old,new)
        print(f'{path} at {width}px: verified {len(actual["states"])} panel states and {len(actual["writes"])} submissions',flush=True)

if __name__=='__main__':
    main()

"""Replay the operator AI settings page over loopback with a simulated configuration API."""
import argparse
from pathlib import Path
import ssl
import subprocess
import tempfile
from check_indicator_guide import inspect_page
from check_operator_login import serve


MOCK = r"""<script>
const net=fetch.bind(window);window.agentCalls=[];window.requests=[];
window.fetch=(path,init={})=>{
 if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
 const reply=(status,value)=>new Response(JSON.stringify(value),{status,headers:{'Content-Type':'application/json'}});
 if(path==='/api/trade/agent-settings'){
  requests.push([path,init.method||'GET',init.cache||'',init.headers?.['X-CSRF-Token']||'',init.body?JSON.parse(init.body):null]);
  return new Promise((res,rej)=>agentCalls.push((status,data)=>status?res(reply(status,data)):rej(new TypeError('offline'))));
 }
 if(path.endsWith('/settings/workspace'))return Promise.resolve(reply(200,{value:{}}));
 if(path.endsWith('/settings/theme'))return Promise.resolve(reply(200,{value:'dark'}));
 if(path==='/api/trade/auth')return Promise.resolve(reply(200,{authenticated:true,csrf:'synthetic'}));
 return new Promise(()=>{});
};
</script>"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async f=>{for(let i=0;i<600;i++){if(f())return;await frame()}throw Error('AI settings '+document.body.innerText.slice(-450))};
 const box=()=>document.querySelector('.ai-settings'),q=sel=>box().querySelector(sel);
 const snapshots=[];
 function record(){
  const region=box();
  snapshots.push({text:region.innerText,aria:region.getAttribute('aria-labelledby'),
   fields:[...region.querySelectorAll('input')].map(e=>[e.type,e.value,e.checked,e.required,e.placeholder,e.autocomplete]),
   disabled:q('fieldset')?.disabled??null,
   links:[...region.querySelectorAll('a')].map(a=>a.href.replace(/:\d+(?=\/chart)/,':port')),
   position:[...region.querySelectorAll('h3,h4,.ai-mode,input,.ai-card-foot,.ai-notice,.ai-usage')].map(n=>{
    const r=n.getBoundingClientRect(),root=region.getBoundingClientRect();return [r.x-root.x,r.y-root.y,r.width,r.height]})});
 }
 const fill=(el,v)=>{Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(el,v);el.dispatchEvent(new Event('input',{bubbles:true}))};
 const button=label=>[...box().querySelectorAll('button')].find(b=>b.textContent===label);
 await until(box);record();
 if(location.protocol!=='https:')return {snapshots,requests};
 const deliver=async(status,data)=>{await until(()=>agentCalls.length);agentCalls.shift()(status,data);await frame()};
 const send=async()=>{button('保存配置').click();await until(()=>agentCalls.length);record()};
 const cfg={provider:'server',has_token:false,agent:'fixture-bot',url:'https://old.invalid'};
 await deliver(0);record();button('重新读取').click();await frame();record();
 await deliver(503,{});record();button('重新读取').click();
 await deliver(200,cfg);record();
 const radios=()=>{
   const picker=q('select[name=ai-provider]');
   if(!picker)return q('.ai-modes').querySelectorAll('input');
   return ['openclaw','server','local'].map(id=>({click(){
     picker.value=id;if(picker.value!==id)throw Error('missing preset '+id);
     picker.dispatchEvent(new Event('change',{bubbles:true}));
   }}));
 };
 radios()[2].click();await frame();record();
 await send();await deliver(200,{saved:true});await deliver(200,{...cfg,provider:'local'});record();
 radios()[0].click();await frame();record();
 const inputs=q('.ai-fields').querySelectorAll('input');inputs[1].focus();
 fill(inputs[0],'https://new.invalid/v1');fill(inputs[1],'fixture_1');fill(inputs[2],'typed-fixture');await frame();record();
 if(document.activeElement!==inputs[1])throw Error('editing moved focus');
 await send();await deliver(422,{detail:'配置 <input> 被拒绝'});record();
 if(q('.ai-notice input'))throw Error('response interpreted as HTML');
 await send();await deliver(200,{saved:true});await deliver(503,{});record();
 if(q('select[name=ai-provider]')){
   if(inputs[2].value!==''||!inputs[2].required)throw Error('saved secret not cleared');
   fill(inputs[2],'typed-fixture');await frame();
 }
 await send();await deliver(200,{saved:true});await deliver(200,{...cfg,url:'https://new.invalid/v1',provider:'openclaw',has_token:1});record();
 await send();await deliver(0);record();
 await send();await deliver(401,{});record();
 return {snapshots,requests};
})()"""


def compare_settings(description, tab, mock, script):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument('--v1', type=Path, required=True)
    parser.add_argument('--dist', type=Path, default=Path(__file__).resolve().parents[1]/'app/static')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        cert, key = Path(temp)/'cert.pem', Path(temp)/'key.pem'
        subprocess.run(['openssl','req','-x509','-newkey','rsa:2048','-nodes','-days','1','-subj','/CN=localhost',
                        '-keyout',key,'-out',cert],check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(cert,key)
        for route, width, context in [('/',390,None),('/chart',1100,tls),('/chart',390,tls)]:
            def replay(dist):
                with serve(dist, mock=mock, tls=context) as origin:
                    return inspect_page(origin+route+'?settings='+tab,width,'dark',script,bool(context))
            if not context:
                with serve(args.dist,mock=mock) as origin:
                    locked=inspect_page(origin+'/?settings='+tab,width,'dark',"""(async()=>{
                      for(let n=0;n<1500&&!document.querySelector('.access-prompt');n++)await new Promise(requestAnimationFrame);
                      return [!!document.querySelector('.access-prompt a'),requests.length];
                    })()""")
                    assert locked==[True,0],locked
                continue
            new = replay(args.dist)
            old = replay(args.v1/'app/static')
            # Compare the shared service contract. V2 clears a submitted secret even
            # if reloading fails, and defaults new webhook drafts to JSON.
            if tab=='agents':
                assert old['requests'][8][-1]['token'] is None
                old['requests'][8][-1]['token']='typed-fixture'
                messages={7:'已保存',11:'配置 <input> 被拒绝',13:'重新读取失败',15:'已保存',17:'未收到服务器确认',19:'登录已过期'}
                shared=('aria','disabled','links')
            else:
                for index in (3,4):
                    assert old['requests'][index][-1]['format']=='form'
                    old['requests'][index][-1]['format']='json'
                messages={6:'请求头需要填写 JSON 对象',7:'请求头的键和值',8:'附加字段的键和值',10:'fixture <input> invalid',
                          19:'请求失败',20:'发送失败',24:'方案已删除',26:'已保存'}
                shared=('label','aria','prompts','links')
            assert old['requests']==new['requests'],(tab,'request sequence differs')
            for i,(want,got) in enumerate(zip(old['snapshots'],new['snapshots'],strict=True)):
                for key in shared:
                    assert want[key]==got[key],(route,width,i,key)
                if i in messages:
                    assert messages[i] in got['text'],(tab,i,messages[i])
                assert all(-1 <= x and x+w <= width+1 for x,_,w,_ in got['position'] if w), (tab,i,'overflow')
            print(f'{route} {width}px · {len(new["snapshots"])} {tab} settings states verified',flush=True)


if __name__=='__main__':
    compare_settings(__doc__, 'agents', MOCK, REPLAY)

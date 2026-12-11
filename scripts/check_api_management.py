"""Compare the operator's API management page with V1 using local HTTPS and fixture tokens."""
import argparse
from pathlib import Path
import ssl
import subprocess
import tempfile

from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK = r"""<script>
const net=fetch.bind(window);
window.calls=[];window.waiting=[];window.copied=[];window.downloaded=[];
Object.defineProperty(navigator,'clipboard',{value:{writeText:async s=>copied.push(s)}});
const blobUrl=URL.createObjectURL;
URL.createObjectURL=function(o){if(o instanceof Blob && o.type==='application/json')o.text().then(s=>downloaded.push(s));return blobUrl.call(this,o)};
HTMLAnchorElement.prototype.click=function(){if(this.download)window.fileName=this.download};
const response=(body,status=200)=>new Response(JSON.stringify(body),{status,headers:{'Content-Type':'application/json'}});
window.fetch=(url,init={})=>{
 if(typeof url!=='string'||!url.startsWith('/api/'))return net(url,init);
 if(url==='/api/trade/auth')return Promise.resolve(response({authenticated:true,csrf:'fixture'}));
 if(url.endsWith('/settings/workspace'))return Promise.resolve(response({value:{}}));
 if(url.endsWith('/settings/theme'))return Promise.resolve(response({value:'dark'}));
 if(!url.startsWith('/api/trade/api-management/'))return new Promise(()=>{});
 const path=url.split('api-management/')[1];
 calls.push([path,init.method,init.headers['X-CSRF-Token'],init.body?JSON.parse(init.body):null]);
 return new Promise(resolve=>waiting.push({path,reply:(data,status=200)=>resolve(response(data,status))}));
};
</script>"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const root=()=>document.querySelector('.api-management');
 const until=async f=>{for(let i=0;i<150;i++){if(f())return;await frame()}throw Error('API replay '+JSON.stringify(calls)+' '+root()?.innerText.slice(-280))};
 await until(root);
 const page=root(),one=s=>page.querySelector(s),all=s=>[...page.querySelectorAll(s)];
 const button=t=>all('button').find(n=>n.textContent===t),click=async t=>{button(t).click();await frame()};
 const set=async (n,s)=>{Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(n,s);n.dispatchEvent(new Event('input',{bubbles:true}));await frame()};
 if(location.protocol==='http:')return {heading:one('h2').textContent,text:page.innerText,link:one('a').href.replace(/:\d+(?=\/chart)/,':port'),calls};
 async function reply(path,data,status=200){
   await until(()=>waiting.some(w=>w.path===path));waiting.splice(waiting.findIndex(w=>w.path===path),1)[0].reply(data,status);await frame();
 }
 const state=()=>({status:page.lastElementChild.textContent,fieldset:one('fieldset').disabled,
   create:button('创建凭证').disabled,refresh:button('刷新目录').disabled,download:button('下载两个服务的 OpenAPI').disabled,
   rows:all('tbody tr').map(n=>n.textContent),routes:all('.api-routes details').map(n=>[n.textContent,n.open]),
   category:all('.api-filters option').map(n=>n.textContent),count:one('.api-filters span').textContent,
   errors:all('[role=alert]').map(n=>n.textContent),secret:one('.api-secret input')?.value||null,injected:!!one('img')});
 const op={z:0,x:1},schemas={market:{components:{x:'<x>'}},https:{components:{y:2}}};
 const items=['/api/ΣΘ','/api/z','/api/a'].map((path,i)=>({path,method:i===1?'GET':'POST',summary:'字段 <img src=x>'+i,auth:'scope',category:i===1?'HTTPS':'行情',source:i===1?'https':'market',operation:op}));
 const inventory={schemas,items,errors:['部分服务 <离线>'],websockets:[{path:'/ws/a',auth:'登录'}]};
 const token={id:'one',name:'测试 <img src=x> &',scopes:['read','manage'],created:1730000000,revoked:false};
 const history=[],save=k=>history.push([k,state()]);
 await until(()=>waiting.length===2);save('initial');
 await reply('inventory',inventory);await reply('tokens',{items:[token]});save('ready');
 const catalog=one('.api-routes details');catalog.open=true;
 const query=one('.api-filters input'),category=one('.api-filters select');
 await set(query,'σθ');save('search');
 await set(query,'');category.value='HTTPS';category.dispatchEvent(new Event('change',{bubbles:true}));await frame();save('category');
 category.value='';category.dispatchEvent(new Event('change',{bubbles:true}));await frame();save('reset');
 one('.api-routes details').open=true;await click('刷新目录');save('refresh');await reply('inventory',inventory);save('refreshed');
 const name=one('fieldset input');await set(name,'\uFEFF ');save('blank');await set(name,' 新名字 & ');
 const checks=all('fieldset input[type=checkbox]');checks[0].click();await frame();save('empty scopes');
 checks[3].click();checks[0].click();await frame();
 await click('创建凭证');save('issuing');await reply('tokens',{token:'fixture-only<&>'});await reply('tokens',{items:[token]});save('issued');
 await click('复制新凭证');save('copied');await click('创建凭证');await reply('tokens',{detail:'测试拒绝'},403);save('refused');
 await click('已保存，清除显示');save('cleared');
 await click('撤销');save('revoke');await click('取消');save('cancel');
 await click('撤销');await click('确认撤销');await reply('tokens/one',{detail:['拒绝']},403);save('revoke refused');
 await click('确认撤销');await reply('tokens/one',{});await reply('tokens',{items:[{...token,revoked:true}]});save('revoked');
 await click('下载两个服务的 OpenAPI');await until(()=>downloaded.length);
 return {history,copied,calls,fileName,downloaded,models:all('pre').at(-1).textContent,auth:one('.api-summary small').textContent};
})()"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dist', type=Path, required=True)
    parser.add_argument('--v1', type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        cert, key = Path(temp)/'cert.pem', Path(temp)/'key.pem'
        subprocess.run(['openssl','req','-x509','-newkey','rsa:2048','-nodes','-days','1','-subj','/CN=localhost',
                        '-keyout',key,'-out',cert],check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(cert,key)
        for secure, width in [(False,390),(True,1100)]:
            def replay(dist):
                with serve(dist,MOCK,tls if secure else None) as origin:
                    path='/chart' if secure else '/'
                    return inspect_page(origin+path+'?view=api',width,'dark',REPLAY,secure)
            result=replay(args.dist)
            if secure:
                states=dict(result['history'])
                assert states['initial']['fieldset'] and not states['ready']['fieldset']
                assert states['blank']['create'] and states['empty scopes']['create']
                assert states['issued']['secret']==states['refused']['secret']=='fixture-only<&>' and states['cleared']['secret'] is None
                assert states['revoked']['status']=='凭证已撤销' and states['revoked']['rows'][0].endswith('已撤销')
                assert result['copied']==['fixture-only<&>'] and not any(s['injected'] for s in states.values())
                assert result['fileName']=='nas-market-openapi.json' and len(result['downloaded'])==1
                assert ['tokens','POST','fixture',{'name':' 新名字 & ','scopes':['review:write','read']}] in result['calls']
                assert len(states['search']['routes'])==1 and states['search']['routes'][0][1]
                assert not states['reset']['routes'][0][1] and states['refreshed']['routes'][0][1]
            else:
                assert result['calls']==[] and '凭证管理需要安全登录' in result['text']
            if args.v1:
                original=replay(args.v1/'app/static')
                for k in original:
                    if k=='history':
                        for (label,a),(other,b) in zip(result[k],original[k],strict=True):
                            assert label==other and a==b,(label,[(f,a[f],b[f]) for f in a if a[f]!=b[f]])
                    else:
                        assert original[k]==result[k],(k,result[k],original[k])
            print(f'{width}px API management {"HTTPS" if secure else "public"} verified')


if __name__=='__main__':
    main()

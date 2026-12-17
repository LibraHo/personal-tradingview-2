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
window.tokenReplies=[];window.deny=false;window.calls=[];window.waiting=[];window.copied=[];window.downloaded=[];
Object.defineProperty(navigator,'clipboard',{value:{writeText:async s=>{if(deny)throw Error();copied.push(s)}}});
const blobUrl=URL.createObjectURL;
URL.createObjectURL=function(o){if(o instanceof Blob && o.type==='application/json')o.text().then(s=>downloaded.push(s));return blobUrl.call(this,o)};
HTMLAnchorElement.prototype.click=function(){if(this.download)window.fileName=this.download};
const response=(body,status=200)=>new Response(JSON.stringify(body),{status,headers:{'Content-Type':'application/json'}});
window.fetch=(url,init={})=>{
 if(typeof url!=='string'||!url.startsWith('/api/'))return net(url,init);
 if(url==='/api/trade/drawing-token')return new Promise(resolve=>tokenReplies.push((status,data)=>resolve(response(data,status))));
 if(url==='/api/trade/auth')return Promise.resolve(response({authenticated:true,csrf:'fixture'}));
 if(url.endsWith('/settings/workspace'))return Promise.resolve(response({value:{}}));
 if(url.endsWith('/settings/theme'))return Promise.resolve(response({value:'dark'}));
 if(!url.startsWith('/api/trade/api-management/'))return new Promise(()=>{});
 const path=url.split('api-management/')[1];
 calls.push([path,init.method,init.headers['X-CSRF-Token'],init.body?JSON.parse(init.body):null]);
 return new Promise(resolve=>waiting.push({path,reply:(data,status=200)=>resolve(response(data,status))}));
};
</script>"""

DIRECTORY = r"""(async()=>{
 const frame=()=>new Promise(requestAnimationFrame);
 const rows=()=>[...document.querySelectorAll('.guide-reading section')];
 for(let i=0;i<600&&!rows().length;i++)await frame();
 const total=rows().length,query=document.querySelector('input[type=search]');
 async function search(value){
   Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(query,value);
   query.dispatchEvent(new Event('input',{bubbles:true}));await frame();await frame();
 }
 await search('<img src=x>');
 if(rows().length||document.querySelector('.guide-reading img'))throw Error('unexpected match');
 await search('');const category=document.querySelector('select');
 category.selectedIndex=1;category.dispatchEvent(new Event('change',{bubbles:true}));await frame();await frame();
 if(!rows().length||rows().length>=total)throw Error('category filter failed');
 return {total,calls,back:document.querySelector('header a').getAttribute('href')};
})()"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const root=()=>document.querySelector('.api-management');
 const until=async f=>{for(let i=0;i<600;i++){if(f())return;await frame()}throw Error('API replay '+JSON.stringify(calls)+' '+root()?.innerText.slice(-280))};
 await until(root);
 const page=root(),one=s=>page.querySelector(s),all=s=>[...page.querySelectorAll(s)];
 const button=t=>all('button').find(n=>n.textContent===t),click=async t=>{button(t).click();await frame()};
 const set=async (n,s)=>{Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(n,s);n.dispatchEvent(new Event('input',{bubbles:true}));await frame()};
 if(one('a.guide-library-link')?.getAttribute('href')!=='/chart?view=api')throw Error('directory link missing');
 if(location.protocol==='http:')return {text:page.innerText,calls};
 async function reply(path,data,status=200){
   await until(()=>waiting.some(w=>w.path===path));waiting.splice(waiting.findIndex(w=>w.path===path),1)[0].reply(data,status);await frame();
 }
 const state=()=>({status:page.lastElementChild.lastElementChild.textContent,fieldset:one('fieldset').disabled,
   create:button('创建凭证').disabled,rows:all('tbody tr').map(n=>n.textContent),
   errors:all('[role=alert]').map(n=>n.textContent),secret:one('.api-secret input')?.value||null,injected:!!one('img')});
 const token={id:'one',name:'测试 <img src=x> &',scopes:['read','manage'],created:1730000000,revoked:false};
 const history=[],save=k=>history.push([k,state()]);
 await until(()=>waiting.length===1);save('initial');
 await reply('tokens',{items:[token]});save('ready');
 const name=one('fieldset input');await set(name,'\uFEFF ');save('blank');await set(name,' 新名字 & ');
 const checks=all('fieldset input[type=checkbox]');checks[0].click();await frame();save('empty scopes');
 checks[3].click();checks[0].click();await frame();
 await click('创建凭证');save('issuing');await reply('tokens',{token:'fixture-only<&>'});await reply('tokens',{items:[token]});save('issued');
 await click('复制新凭证');save('copied');await click('创建凭证');await reply('tokens',{detail:'测试拒绝'},403);save('refused');
 await click('已保存，清除显示');save('cleared');
 await click('撤销');save('revoke');await click('取消');save('cancel');
 await click('撤销');await click('确认撤销');await reply('tokens/one',{detail:['拒绝']},403);save('revoke refused');
 await click('确认撤销');await reply('tokens/one',{});await reply('tokens',{items:[{...token,revoked:true}]});save('revoked');
 // Drawing access moved from the cache panel to authenticated API settings.
 {
  const drawing=()=>one('.drawing-api-access');
  const drawingButton=label=>[...drawing().querySelectorAll('button')].find(e=>e.textContent===label);
  drawingButton('查看画线 Token').click();await until(()=>tokenReplies.length);tokenReplies.shift()(403,{detail:'临时 <拒绝>'});await until(()=>drawing().innerText.includes('临时'));
  drawingButton('查看画线 Token').click();await until(()=>tokenReplies.length);tokenReplies.shift()(200,{token:'fixture<&>token'});await until(()=>drawingButton('显示'));
  const token=drawing().querySelector('[aria-label="画线 API Token"]');token.focus();token.select();
  drawingButton('显示').click();await until(()=>token.type==='text');
  drawingButton('复制 Token').click();await until(()=>drawing().innerText.includes('已复制'));
  window.deny=true;drawingButton('复制 Token').click();await until(()=>drawing().innerText.includes('手动复制'));
  drawingButton('收起凭证').click();await until(()=>drawingButton('查看画线 Token'));
 }
 return {history,copied,calls};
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
                    return inspect_page(origin+path+'?settings=api',width,'dark',REPLAY,secure)
            result=replay(args.dist)
            if secure:
                states=dict(result['history'])
                assert states['initial']['fieldset'] and not states['ready']['fieldset']
                assert states['blank']['create'] and states['empty scopes']['create']
                assert states['issued']['secret']==states['refused']['secret']=='fixture-only<&>' and states['cleared']['secret'] is None
                assert states['revoked']['status']=='凭证已撤销' and states['revoked']['rows'][0].endswith('已撤销')
                assert result['copied']==['fixture-only<&>','fixture<&>token'] and not any(s['injected'] for s in states.values())
                assert all(not call[0].startswith('inventory') for call in result['calls'])
                assert ['tokens','POST','fixture',{'name':' 新名字 & ','scopes':['review:write','read']}] in result['calls']
            else:
                assert result['calls']==[] and '需要登录' in result['text'],result
            with serve(args.dist,MOCK,tls if secure else None) as origin:
                directory=inspect_page(origin+'/chart?view=api',width,'dark',DIRECTORY,secure)
                assert directory['total']>1 and directory['calls']==[] and directory['back']=='?settings=api',directory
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

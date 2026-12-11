"""Replay the cache and drawing-access panels with in-memory data at both chart entries."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK = r"""<script>
const net=fetch.bind(window);
window.pending=[];window.tokenReplies=[];window.requestPaths=[];window.copied=[];window.deny=false;
Object.defineProperty(navigator,'clipboard',{value:{async writeText(value){if(deny)throw Error();copied.push(value)}}});
window.fetch=(path,init)=>{
 if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
 const reply=(code,body)=>new Response(JSON.stringify(body),{status:code,headers:{'Content-Type':'application/json'}});
 if(path.includes('/cache/status')||path==='/api/trade/drawing-token'){
  requestPaths.push(path);
  return new Promise(resolve=>(path.includes('/cache/status')?pending:tokenReplies).push((code,body)=>resolve(reply(code,body))));
 }
 if(path.endsWith('/settings/workspace'))return Promise.resolve(reply(200,{value:{}}));
 if(path.endsWith('/settings/theme'))return Promise.resolve(reply(200,{value:'dark'}));
 if(path==='/api/trade/auth')return Promise.resolve(reply(200,{authenticated:true,csrf:'synthetic'}));
 return new Promise(()=>{});
};
</script>"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async f=>{for(let i=0;i<180;i++){if(f())return;await frame()}throw Error('cache replay '+document.body.innerText.slice(0,280))};
 const box=()=>document.querySelector('.cache-dialog'),drawing=()=>box().querySelector('.drawing-api-access');
 const state=()=>({texts:[...box().children].map(e=>e.innerText),rows:[...box().querySelectorAll('tr')].map(e=>[...e.cells].map(c=>c.textContent)),
   layout:[...box().querySelectorAll('.cache-title,.cache-summary,.drawing-api-access,.cache-table,td')].map(e=>{
      const r=e.getBoundingClientRect();return [r.x,r.y,r.width,r.height]}),
   role:box().getAttribute('role'), injected:!!box().querySelector('img')});
 await until(()=>box()&&pending.length);
 const loading=state();const args=new URLSearchParams(location.search),mode=args.get('fixture');
 const rows=['120m','240m','1d','1w','1mo','<img src=x>'].map((period,i)=>({period,mode:['all','extended','regular','x & y'][i%4],count:i+1,oldest:1741491000,newest:1762069800}));
 pending.shift()(mode==='error'?503:200,{series:mode==='empty'?[]:rows,total_bars:12345,bytes:2516582,
  intraday_retention_days:30,daily_retention_days:1825,long_retention_days:0});
 await until(()=>box().querySelector(mode==='error'?'[role="alert"]':'.cache-summary'));
 const result=state();
 const access=()=>({text:drawing().innerText,inputs:[...drawing().querySelectorAll('input')].map(e=>[e.ariaLabel,e.type,e.value===location.origin?'local-origin':e.value]),
   link:drawing().querySelector('a')?.getAttribute('href')?.replace(/:\d+(?=\/chart)/,':port')||null,
   active:document.activeElement?.getAttribute('aria-label')});
 const button=label=>[...drawing().querySelectorAll('button')].find(e=>e.textContent===label);
 const history=[access()];
 if(location.pathname==='/chart'){
  button('查看画线 Token').click();await until(()=>tokenReplies.length);tokenReplies.shift()(403,{detail:'临时 <拒绝>'});await until(()=>drawing().innerText.includes('临时'));history.push(access());
  button('查看画线 Token').click();await until(()=>tokenReplies.length);tokenReplies.shift()(200,{token:'fixture<&>token'});await until(()=>button('显示'));history.push(access());
  const token=drawing().querySelector('[aria-label="画线 API Token"]');token.focus();token.select();
  button('显示').click();await until(()=>token.type==='text');history.push(access());
  button('复制 Token').click();await until(()=>drawing().innerText.includes('已复制'));history.push(access());
  window.deny=true;button('复制 Token').click();await until(()=>drawing().innerText.includes('手动复制'));history.push(access());
  button('收起凭证').click();await until(()=>button('查看画线 Token'));history.push(access());
 }
 return {loading,result,history,paths:requestPaths,copied};
})()"""


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',type=Path)
    parser.add_argument('--dist',type=Path,default=Path(__file__).resolve().parents[1]/'app/static')
    args=parser.parse_args()
    for route,width,mode in [('/',1100,'rows'),('/chart',1100,'rows'),('/',390,'error'),('/chart',390,'empty')]:
        def replay(dist):
            with serve(dist,mock=MOCK) as origin:
                return inspect_page(origin+route+'?settings=cache&fixture='+mode,width,'dark',REPLAY)
        result=replay(args.dist)
        assert not result['result']['injected']
        assert '正在读取 NAS 缓存…' in result['loading']['texts']
        assert len(result['result']['rows'])=={'empty':1,'error':0,'rows':7}[mode]
        assert result['paths'][0].startswith('/api/market/cache/status' if route=='/chart' else '/api/cache/status')
        assert result['copied']==(['fixture<&>token'] if route=='/chart' else [])
        if args.v1:
            old=replay(args.v1/'app/static')
            for field in old:
                assert result[field]==old[field],(field,result[field],old[field])
        print(f'{route} {width}px {mode} verified')


if __name__=='__main__':
    main()

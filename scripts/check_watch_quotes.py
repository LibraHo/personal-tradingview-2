"""Replay watchlist prices and actions on both chart entry points with synthetic snapshots."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK=r"""<script>
window.fixtureRound=0;
const net=fetch.bind(window);
const market=symbols=>({selectedGroupId:'fixture',groups:[{id:'featured',name:'精选',symbols:[]},
  {id:'fixture',name:'fixture',symbols}],tiles:[{symbol:symbols[0],period:'5m'}],indicators:[]});
const workspace={activeMarket:'US',markets:{US:market(['US.ABC','US.BRK.B','US.X']),CN:market(['SH.600000','SZ.000001','SH.BK123'])}};
window.fetch=(path,init={})=>{
  if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
  const json=v=>Promise.resolve(new Response(JSON.stringify(v),{status:200,headers:{'Content-Type':'application/json'}}));
  if(path.endsWith('/settings/workspace'))return json({value:workspace,drawing_revision:0});
  if(path.endsWith('/settings/theme'))return json({value:'dark'});
  if(path==='/api/trade/auth')return json({authenticated:true,csrf:'fixture'});
  if(path.includes('/quotes?')){
    const symbols=new URL(path,location.origin).searchParams.get('symbols').split(',');
    return json({stale:false,quotes:symbols.map((symbol,i)=>({symbol,
      name: symbol.startsWith('US.')?'Brand <img src=x>':i===0?'行情<&>':i===1?'Alpha':'𠀀',
      update_time:i===1?'':'11:05',price:[2.675,-0.001,null][i],change_percent:[-1.235,0,null][i],
      after_price:i===0?2:0,after_change_percent:fixtureRound?null:3.125,
      overnight_price:i!==2?5:0,overnight_change_percent:i===1?-0.001:2}))});
  }
  return new Promise(()=>{});
};
</script>"""

REPLAY=r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const rows=()=>Array.from(document.querySelectorAll('.quote-list .watch-quote'));
 const until=async fn=>{for(let i=0;i<130;i++){if(fn())return;await frame()}throw Error('watchlist '+document.body.innerText.slice(0,300))};
 const take=()=>rows().map(row=>{
   const box=row.getBoundingClientRect();
   return {active:row.dataset.active,content:row.innerText,text:row.textContent,size:[box.width,box.height],
    buttons:Array.from(row.querySelectorAll('button'),b=>[b.className,b.title,b.getAttribute('aria-label'),b.getAttribute('aria-current'),b.getAttribute('aria-pressed')]),
    colors:Array.from(row.querySelectorAll('[data-tone]'),b=>[b.textContent,b.dataset.tone]),star:row.querySelector('svg').getAttribute('fill'),
    injected:!!row.querySelector('img')};});
 await until(()=>rows()[0]?.querySelector('.watch-price').textContent==='$2.67');
 const openAside=async()=>{if(innerWidth<=700&&!document.querySelector('aside.mobile-open')){
   document.querySelector('.watch-toggle').click();await until(()=>document.querySelector('aside.mobile-open'));}};
 await openAside();
 const list=rows()[0].parentNode,log=[];
 log.push(take());
 const first=rows()[0],star=first.querySelector('.watch-star');
 star.focus();star.click();await until(()=>star.getAttribute('aria-pressed')==='true');
 log.push([star===document.activeElement,star===rows()[0].querySelector('.watch-star'),take()]);
 fixtureRound=1;document.dispatchEvent(new Event('visibilitychange'));
 await until(()=>first.querySelector('.watch-hours b')?.textContent==='—');
 log.push([star===document.activeElement,take()]);
 rows()[1].querySelector('.watch-open').click();await until(()=>rows()[1].dataset.active==='true');
 log.push(take());
 await openAside();rows()[1].querySelector('.watch-remove').click();await until(()=>rows().length===2&&rows()[1].querySelector('.watch-price').textContent==='$-0.00');
 log.push(take());
 document.querySelector('.market-tabs button:nth-child(2)').click();
 await until(()=>rows()[0]?.querySelector('.watch-price').textContent==='¥2.67');
 log.push(take());
 return {log,sameList:list===rows()[0].parentNode};
})()"""

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1', type=Path)
    parser.add_argument('--dist', type=Path, default=Path(__file__).resolve().parents[1]/'app/static')
    args=parser.parse_args()
    for route,width in [('/',1100),('/chart',390)]:
        def replay(dist):
            with serve(dist,mock=MOCK) as origin:
                return inspect_page(origin+route,width,'dark',REPLAY)
        actual=replay(args.dist)
        assert actual['sameList'] and actual['log'][1][0:2]==[True,True]
        assert actual['log'][2][0] and len(actual['log'][4])==2
        assert all(not row['injected'] for row in actual['log'][0]+actual['log'][-1])
        if args.v1:
            expected=replay(args.v1/'app/static')
            assert actual==expected,[(i,a,e) for i,(a,e) in enumerate(zip(actual['log'],expected['log'])) if a!=e][:1]
        print(f'{width}px {route} watchlist quote rows, sessions, focus and group actions verified')

if __name__=='__main__':
    main()

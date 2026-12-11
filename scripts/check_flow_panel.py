"""Replay the order-flow and option profiles at both chart entry points."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK=r"""<script>
const net=fetch.bind(window);
window.requests=[];window.pending=[];
window.fetch=(path,init)=>{
 if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
 const reply=(body,status=200)=>new Response(JSON.stringify(body),{status});
 if(path.includes('/order-flow?')||path.includes('/option-profile?')){
  requests.push(path);return new Promise(resolve=>pending.push({path,send:(body,status)=>resolve(reply(body,status))}));
 }
 if(path.endsWith('/settings/workspace'))return Promise.resolve(reply({value:{}}));
 if(path.endsWith('/settings/theme'))return Promise.resolve(reply({value:'dark'}));
 if(path==='/api/trade/auth')return Promise.resolve(reply({authenticated:true,csrf:'fixture'}));
 return new Promise(()=>{});
};
</script>"""

REPLAY=r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async f=>{for(let i=0;i<180;i++){if(f())return;await frame()}throw Error('flow fixture '+requests+' '+document.body.innerText.slice(-350))};
 const enter=()=>document.querySelector("button[aria-label='订单流与期权成交量']");
 await until(enter);enter().click();
 const section=label=>document.querySelector("section.flow-card[aria-label='"+label+"']");
 const flow=()=>section('订单流'),option=()=>section('期权成交量');
 await until(()=>flow()&&option());
 async function take(path){
  const locate=()=>pending.findIndex(p=>p.path.includes(path));
  await until(()=>locate()>=0);return pending.splice(locate(),1)[0]
 }
 async function reply(path,body,code=200){(await take(path)).send(body,code);await frame()}
 const compact=n=>n.innerText.replace(/\s+/g,' ').trim();
 function card(){
  const f=flow(),o=option();
  return {f:compact(f),o:compact(o),
   tabs:[...f.querySelectorAll('button')].map(b=>b.getAttribute('aria-pressed')),
   selects:[...document.querySelectorAll('.flow-card select')].map(s=>[s.value,[...s.options].map(o=>[o.value,o.text])]),
   button:o.querySelector('button').disabled,
   fills:[...o.querySelectorAll('td')].map(c=>c.style.getPropertyValue('--fill').trim()),
   poc:f.querySelector('.flow-poc')?.textContent??null,poly:f.querySelector('polyline')?.getAttribute('points')??null,
   zero:f.querySelector('line')?.getAttribute('y1')??null,dot:f.querySelector('circle')?.getAttribute('cx')??null,
   geom:[f,o].map(n=>[n.offsetWidth,n.offsetHeight])};
 }
 function pick(select,value){select.value=value;select.dispatchEvent(new Event('change',{bubbles:true}))}
 const tick=(seq,time,price,volume,direction)=>({sequence:seq,time:'2026-10-21 '+time,price,volume,direction});
 const a=tick('90123456789012345','09:30:15.1',12.5,0.25,'BUY'),
       b=tick('90123456789012346','09:31:14',15,1450,'SELL'),
       c=tick('90123456789012347','09:31:24',16,1450,'NEUTRAL');
 const history=[card()];
 await reply('option-profile?',{expirations:['2026-10-23','2026-10-30']});
 const late=await take('expiry=2026-10-23');
 pick(option().querySelector('select'),'2026-10-30');await frame();
 await reply('expiry=2026-10-30',{rows:[{strike:12,call:null,put:0},{strike:15.1234567,call:1450,put:325.25}]});
 late.send({rows:[{strike:123456,call:123456,put:123456}]});await frame();
 await reply('order-flow?',{ticks:[a]});history.push(card());
 await reply('order-flow?',{ticks:[c,b,a,b]});history.push(card());
 flow().querySelectorAll('button')[1].click();await frame();history.push(card());
 const minute=flow().querySelector('select');
 pick(minute,'2026-10-21 09:30');minute.focus();await frame();
 await reply('order-flow?',{detail:'逐笔测试 <错误>'},503);history.push(card());
 const focused=flow().querySelector('select')===document.activeElement;
 await reply('order-flow?',{ticks:[tick('90123456789012400','09:33:03',.45678,32,'BUY')]});history.push(card());
 option().querySelector('button').click();await frame();history.push(card());
 await reply('expiry=2026-10-30',{detail:'期权测试 <错误>'},503);history.push(card());
 option().querySelector('button').click();await reply('expiry=2026-10-30',{rows:[]});history.push(card());
 flow().querySelectorAll('button')[0].click();await frame();history.push(card());
 const back=[...document.querySelectorAll('.flow-heading button')][0];back.click();await until(()=>!flow());
 enter().click();await until(()=>flow()&&option());
 await reply('option-profile?',{expirations:[]});await reply('order-flow?',{detail:'未授权'},403);history.push(card());
 return {history,focused,paths:requests.filter(p=>p.includes('option-profile'))};
})()"""


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',type=Path)
    parser.add_argument('--dist',type=Path,default=Path(__file__).resolve().parents[1]/'app/static')
    args=parser.parse_args()
    for route,width in [('/',1100),('/chart',390)]:
        def capture(dist):
            with serve(dist,mock=MOCK) as origin:
                return inspect_page(origin+route,width,'dark',REPLAY)
        new=capture(args.dist)
        history=new['history']
        assert '1,450' in history[1]['o'] and history[1]['dot']=='10' and history[3]['poc']
        assert new['focused'] and '数据缺口' in history[5]['f'] and '该到期日暂无合约' in history[8]['o']
        assert '暂无可用到期日' in history[-1]['o'] and '未授权' in history[-1]['f']
        if args.v1:
            old=capture(args.v1/'app/static')
            for i,(a,b) in enumerate(zip(new['history'],old['history'],strict=True)):
                assert a==b,(route,i,{k:(a[k],b[k]) for k in a if a[k]!=b[k]})
            assert new==old
        print(f'{route} width {width} order-flow, footprint and option-volume profile matched',flush=True)


if __name__=='__main__':
    main()

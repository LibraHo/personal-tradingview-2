"""Replay depth settings persistence, book refresh and per-side chart levels in Chromium."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK=r"""<script>
const net=fetch.bind(window);window.waiting=[];window.puts=[];
window.fetch=(path,init={})=>{
 if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
 const reply=(obj,status=200)=>new Response(JSON.stringify(obj),{status});
 if(path.includes('/settings/depth-')||path.includes('/depth?')){
  if(init.body)puts.push(JSON.parse(init.body));
  return new Promise(resolve=>waiting.push({path,method:init.method||'GET',send:(body,status)=>resolve(reply(body,status))}));
 }
 if(path.endsWith('/settings/workspace'))return Promise.resolve(reply({value:{}}));
 if(path.endsWith('/settings/theme'))return Promise.resolve(reply({value:'dark'}));
 if(path==='/api/trade/auth')return Promise.resolve(reply({authenticated:true,csrf:'fixture'}));
 return new Promise(()=>{});
};
</script>"""

REPLAY=r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async f=>{for(let i=0;i<220;i++){if(f())return;await frame()}throw Error('depth fixture '+waiting.map(x=>x.path)+' '+document.body.innerText.slice(-600))};
 const open=()=>document.querySelector('button[aria-label="设置"]:not(:disabled)');
 await until(open);open().click();
 const controls=()=>document.querySelector('.depth-controls');
 await until(controls);
 const card=()=>controls().closest('.indicator-card'),details=card().querySelector('details');
 details.open=true;
 const amount=controls().querySelector('input[type=number]'),qty=controls().querySelectorAll('input[type=number]')[1];
 const enabled=card().querySelector('input'),cache=controls().querySelector('input[type=checkbox]'),count=controls().querySelector('select');
 const snap=()=>({text:card().innerText.replace(/\s+/g,' ').trim(),levels:[...card().querySelectorAll('.depth-levels span')].map(n=>[n.className,n.textContent]),values:[enabled.checked,amount.value,qty.value,count.value,cache.checked],disabled:enabled.disabled,
  status:card().querySelector('[role=status]').textContent,dimensions:[controls(),card().querySelector('.depth-levels')].map(n=>[n.offsetWidth,n.offsetHeight])});
 async function take(part,method='GET'){
  const index=()=>waiting.findIndex(r=>r.path.includes(part)&&r.method===method);
  await until(()=>index()>=0);return waiting.splice(index(),1)[0];
 }
 const fill=(el,v)=>{Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(el,String(v));el.dispatchEvent(new Event('input',{bubbles:true}))};
 const history=[snap()];const get=await take('/settings/depth-');
 const symbol=get.path.split('depth-').pop();
 get.send({value:{amount:90,qty:2,count:2,enabled:true,cached:false,custom:'preserve'}});await frame();
 const book={active:true,read_at:1794453412,bid_count:4,ask_count:2,source_time_bid:'<time>',levels:[
 {side:'buy',price:1.25,amount:100,qty:80},{side:'sell',price:.45,amount:120,qty:266.5},
 {side:'buy',price:2.5,amount:1600,qty:640},{side:'sell',price:.75,amount:80,qty:120},
 {side:'buy',price:8,amount:100,qty:12.5},{side:'buy',price:4,amount:10000,qty:1}]};
 (await take('/depth?')).send(book);await frame();history.push(snap());
 amount.focus();fill(amount,110);await frame();history.push(snap());
 const pending=await take('/settings/depth-','PUT');
 count.value='1';count.dispatchEvent(new Event('change',{bubbles:true}));await frame();
 cache.click();await frame();pending.send({},503);
 (await take('/settings/depth-','PUT')).send({});await frame();history.push(snap());
 (await take('/depth?')).send({...book,active:false,source_time_bid:null});await frame();history.push(snap());
 cache.click();await frame();history.push(snap());
 (await take('/settings/depth-','PUT')).send({},503);await frame();history.push(snap());
 (await take('/depth?')).send({detail:'<拒绝>'},502);await frame();history.push(snap());
 enabled.click();await frame();history.push(snap());
 return {history,puts:puts.map(p=>p.value),focused:document.activeElement===amount,open:details.open,local:JSON.parse(localStorage.getItem('depth-settings:'+symbol))};
})()"""

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',type=Path)
    parser.add_argument('--dist',type=Path,default=Path(__file__).resolve().parents[1]/'app/static')
    args=parser.parse_args()
    for route,width in [('/',1100),('/chart',390)]:
        def capture(root):
            with serve(root,mock=MOCK) as origin:
                return inspect_page(origin+route,width,'dark',REPLAY)
        actual=capture(args.dist)
        h=actual['history']
        assert len(h[1]['levels'])==3 and '1.6K' in h[1]['text'] and '&lt;' not in h[1]['text'],h[1]
        assert h[3]['status']=='已保存到 NAS' and '缓存 买' in h[4]['text'] and h[5]['levels']==[]
        assert '保存失败' in h[6]['status'] and '<拒绝>' in h[7]['text'] and actual['local']['custom']=='preserve'
        if args.v1:
            expected=capture(args.v1/'app/static')
            for index,(a,b) in enumerate(zip(h,expected['history'],strict=True)):
                assert a==b,(route,index,a,b)
            assert actual==expected,(actual,expected)
        print(f'{route} width {width} matched book lines and settings persistence',flush=True)

if __name__=='__main__':
    main()

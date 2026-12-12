"""Compare production candle settings interactions with the frozen V1 browser bundle."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve


MOCK = """<script>
const network=window.fetch.bind(window);
window.fetch=(url,init={})=>{
 if(typeof url!=='string'||!url.startsWith('/api/'))return network(url,init);
 const reply=data=>Promise.resolve(new Response(JSON.stringify(data),{status:200}));
 if(url==='/api/trade/auth')return reply({authenticated:true,csrf:'fixture'});
 if(url.includes('/settings/workspace'))return reply({value:{}});
 if(url.includes('/settings/theme'))return reply({value:'dark'});
 if(url.includes('/status?market='))return reply({routes:{},capabilities:{}});
 return new Promise(()=>{});
};
</script>"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const wait=async fn=>{for(let i=0;i<130;i++){if(fn())return;await frame()}throw Error(document.body.innerText.slice(-500))};
 const panel=()=>document.querySelector('.candle-settings');
 const text=el=>el.innerText;
 const button=s=>[...panel().querySelectorAll('button')].find(b=>b.textContent===s);
 const field=s=>[...panel().querySelectorAll('input,select')].find(e=>e.getAttribute('aria-label')===s||e.closest('label')?.textContent===s);
 const state=()=>({
   text:text(panel()), size:[panel().offsetWidth,panel().offsetHeight],
   tabs:[...panel().querySelectorAll('[role=tab]')].map(b=>b.getAttribute('aria-selected')),
   values:[...panel().querySelectorAll('input,select')].map(e=>[e.type,e.value,e.checked??null,e.disabled]),
   preview:[...panel().querySelectorAll('svg g')].map(g=>[...g.children].map(e=>[e.tagName,e.getAttribute('fill'),e.getAttribute('stroke')])),
   focus:panel().contains(document.activeElement)?(document.activeElement.getAttribute('aria-label')||text(document.activeElement)||document.activeElement.type):null
 });
 async function click(el){el.focus();el.click();await frame()}
 async function choose(el,value){
   el.focus();
   Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el),'value').set.call(el,value);
   el.dispatchEvent(new Event('input',{bubbles:true}));el.dispatchEvent(new Event('change',{bubbles:true}));await frame();
 }
 await wait(panel);
 const states=[state()];
 for(const market of ['美股','A 股']){
  await click(button(market));states.push(state());
  await choose(field('K 线样式'),'hollow-up');states.push(state());
  await click(field('显示影线'));states.push(state());
  await choose(field('上涨实体颜色'),'#33aacc');states.push(state());
  await click(button('影线、边框跟随实体'));states.push(state());
  await choose(field('K 线样式'),'hollow');states.push(state());
  await click(button('红涨绿跌'));states.push(state());
  await choose(field('K 线样式'),'solid');states.push(state());
  await click(field('显示边框'));states.push(state());
  await click(button('绿涨红跌'));states.push(state());
  await click(field('十字线按 K 线定位并显示时间'));states.push(state());
 }
 await click(button('美股'));states.push(state());
 await click(button('恢复美股默认样式与配色'));states.push(state());
 return states;
})()"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dist', type=Path, default=Path(__file__).resolve().parents[1]/'app/static')
    parser.add_argument('--v1', type=Path)
    args = parser.parse_args()
    for width in (390, 1100):
        def replay(dist):
            with serve(dist, MOCK) as origin:
                return inspect_page(origin+'/chart?settings=appearance', width, 'dark', REPLAY)
        actual = replay(args.dist)
        assert len(actual) == 25
        assert actual[-1]['values'][1][1] == 'solid'
        if args.v1:
            prior = replay(args.v1/'app/static')
            for i,(old,new) in enumerate(zip(prior,actual,strict=True)):
                assert old == new, (width,i,{k:(old[k],new[k]) for k in old if old[k]!=new[k]})
        print(f'{width}px: verified {len(actual)} candle settings states',flush=True)


if __name__ == '__main__':
    main()

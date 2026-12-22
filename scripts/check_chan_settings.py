"""Bundle regression using the same isolated workspace as the candle settings test."""
import argparse
from pathlib import Path
from check_candle_settings import MOCK, inspect_page, serve

FIXTURE = MOCK.replace("if(url.includes('/settings/workspace'))return reply({value:{}});", """
 if(url.includes('/settings/templates'))return reply({value:{}});
 if(url.includes('/settings/workspace')){
   if(init.method==='PUT')window.saved=JSON.parse(init.body).value;
   return reply({value:window.saved||{},drawing_revision:0});
 }
""")

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const wait=async fn=>{for(let i=0;i<200;i++){if(fn())return;await frame()}throw Error(String(fn)+' '+document.body.innerText.slice(-400))};
 const find=label=>document.querySelector('[aria-label="'+label+'"]');
 const click=async button=>{if(!button||button.disabled)throw Error('control unavailable');button.click();await frame()};
 const config=()=>find('设置 缠论结构');
 const panel=()=>document.getElementById(config().getAttribute('aria-controls'));
 const field=title=>[...panel().querySelectorAll('label')].find(el=>el.textContent.startsWith(title))?.querySelector('select,input');
 const choose=async (title,v)=>{
   const el=field(title);
   Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype,'value').set.call(el,v);
   el.dispatchEvent(new Event('change',{bubbles:true}));await frame();
 };
 await wait(()=>document.querySelector('.add-indicator-panel'));
 await click(document.querySelector('.add-indicator-panel summary'));
 if(!config())await click(find('快速添加 缠论结构'));
 await wait(config);
 if(!panel())await click(config());
 const start=field('结构模式').value;
 await choose('信号口径','early');
 await click(field('六根合并'));
 await choose('结构模式','recursive');
 await choose('中枢层级','2');
 await click(field('区间套提示'));
 const stored=()=>window.saved?.markets.US.indicators.find(x=>x.name==='CHANLUN');
 await wait(()=>stored()&&JSON.parse(stored().params).chanContext);
 const saved=JSON.parse(stored().params);
 await click(config());await click(config());
 const level=field('中枢层级').value,context=field('区间套提示').checked;
 const bounds=panel().getBoundingClientRect();
 const fits=[...panel().querySelectorAll('.indicator-parameters input,.indicator-parameters select')].every(e=>{
   const b=e.getBoundingClientRect();return b.width>0&&b.left>=bounds.left-1&&b.right<=bounds.right+1;
 });
 await choose('结构模式','confirmed');
 const hidden=!field('信号口径')&&!field('中枢层级')&&!field('六根合并');
 await choose('结构模式','reference');
 const early=field('信号口径').value, six=field('六根合并').checked;
 await click([...panel().querySelectorAll('button')].find(b=>b.textContent==='恢复缠论默认参数'));
 await wait(()=>stored()?.params==='{}');
 return {start,saved,level,context,fits,hidden,early,six,policy:field('信号口径').value,reset:!field('六根合并').checked};
})()"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dist', type=Path, default=Path(__file__).resolve().parents[1]/'app/static')
    args = parser.parse_args()
    with serve(args.dist, FIXTURE) as origin:
        for width in (390, 1100):
            state = inspect_page(origin+'/chart?settings=indicators', width, 'dark', REPLAY)
            saved = state.pop('saved')
            assert saved['structureMode'] == 'recursive' and saved['centerLevel'] == 2 and saved['chanContext'], saved
            assert state == dict(start='reference', level='2', context=True, fits=True, hidden=True,
                                 early='early', six=True, policy='strict', reset=True), state
            print(f'Chan settings saved, reopened and reset at {width}px')


if __name__ == '__main__':
    main()

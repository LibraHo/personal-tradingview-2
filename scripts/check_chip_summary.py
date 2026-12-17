"""Replay the chip panel's real mounted browser component with deterministic OpenD responses."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

from check_indicator_guide import inspect_page, serve
from check_main_candles import WEB


REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async f=>{for(let i=0;i<80;i++){if(f())return;await frame()}throw Error('panel state timed out')};
 await until(()=>document.querySelector('summary'));
 const states=[],calls=[],pending=[];
 window.fetch=(url,{signal})=>new Promise(resolve=>{
   calls.push(String(url));pending.push({signal,respond:(ok,data)=>resolve({ok,json:async()=>data})});
 });
 const details=document.querySelector('details'), header=()=>document.querySelector('summary');
 const record=()=>states.push({open:details.open,header:header().textContent,
   children:[...details.children].map(el=>[el.tagName,el.getAttribute('role'),el.className,el.textContent]),
   table:[...details.querySelectorAll('tr')].map(row=>[...row.children].map(cell=>[cell.tagName,cell.textContent])),
   buttons:[...details.querySelectorAll('button')].map(el=>[el.textContent,el.disabled]),
   injected:details.querySelectorAll('img,svg,script').length});
 const respond=async (i,ok,data)=>{pending[i].respond(ok,data);await frame();record()};
 const button=name=>[...details.querySelectorAll('button')].find(b=>b.textContent===name);
 const request=async(action,count)=>{action();await until(()=>calls.length===count);await frame();record()};
 const page={provider:'OpenD <样本> & "行情"',total:21,rows:[
   {symbol:'US.BRK.B',profit_ratio:0,interval_overlap:.125},
   {symbol:'<img src="x">',profit_ratio:null,interval_overlap:.25005}]};
 record();
 await request(()=>header().click(),1);
 await respond(0,true,page);
 await request(()=>button('下一页').click(),2);
 await respond(1,false,{detail:'无权限 <svg> & 重试'});
 await request(()=>button('重试').click(),3);
 await respond(2,true,{provider:'OpenD',rows:[],total:21});
 await request(()=>button('上一页').click(),4);
 header().click();await until(()=>pending[3].signal.aborted);record();
 await request(()=>header().click(),5);
 await respond(3,true,{provider:'迟到',total:0,rows:[]});
 await respond(4,true,page);
 header().focus();header().click();await frame();record();
 window.unmount();await frame();
 return {calls,states,aborted:pending.map(r=>r.signal.aborted),disposed:!document.querySelector('details')};
})()"""

BUILD = """import {build} from 'vite';
await build({root:process.argv[1],logLevel:'warn',esbuild:{jsx:'automatic'},build:{target:'esnext',outDir:process.argv[2],emptyOutDir:true}});"""


def run(source, reference, width, market):
    with tempfile.TemporaryDirectory(dir=WEB) as root, tempfile.TemporaryDirectory() as dist:
        root = Path(root)
        if reference:
            shutil.copyfile(source, root/'Panel.tsx')
            component = './Panel'
        else:
            component = '../src/ChipSummary'
        (root/'index.html').write_text('<meta charset="utf-8"><div id="root"></div><script type="module" src="./main.tsx"></script>')
        (root/'main.tsx').write_text(f"""import {{createRoot}} from 'react-dom/client';
import Panel from '{component}';
const root=createRoot(document.getElementById('root'));root.render(<Panel market="{market}"/>);
window.unmount=()=>root.unmount();""")
        subprocess.run(['node','--input-type=module','-e',BUILD,str(root),dist],cwd=WEB,check=True)
        with serve(Path(dist),'dark') as (origin,_):
            return inspect_page(origin+'/',width,'dark',REPLAY)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',type=Path)
    args=parser.parse_args()
    for market,width in (('US',1100),('CN',390)):
        actual=run(None,False,width,market)
        assert actual['disposed'] and len(actual['states'])==13
        assert all(not s['injected'] for s in actual['states'])
        assert actual['calls']==[f'/api/chips/summary?market={market}&offset={offset}&limit=20' for offset in (0,20,20,0,0)]
        assert actual['states'][2]['table'][2]==[['TD','<img src="x">'],['TD','—'],['TD','25.00%']]
        assert actual['states'][6]['buttons']==[['上一页',False],['下一页',True]]
        assert actual['states'][10]['children'][1][1]=='status'
        if args.v1:
            old=run(args.v1/'web/src/ChipSummary.tsx',True,width,market)
            assert old==actual,[(k,old[k],actual[k]) for k in old if old[k]!=actual[k]]
        print(f'{market} {width}px: {len(actual["states"])} chip panel states and 5 requests verified')


if __name__=='__main__':
    main()

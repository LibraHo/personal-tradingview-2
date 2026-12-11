"""Replay the search combobox in Chromium through the public and authenticated chart."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK = r"""<script>
const net=fetch.bind(window);
window.lookups=[];window.replies=[];
window.fetch=(path,init={})=>{
 if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
 const reply=(status,data)=>new Response(JSON.stringify(data),{status,headers:{'Content-Type':'application/json'}});
 if(path.includes('/symbols/search?')){
   lookups.push(new URL(path,location.origin).search);
   return new Promise(resolve=>replies.push((status,data)=>resolve(reply(status,data))));
 }
 if(path.endsWith('/settings/workspace'))return Promise.resolve(reply(200,{value:{}}));
 if(path.endsWith('/settings/theme'))return Promise.resolve(reply(200,{value:'dark'}));
 if(path==='/api/trade/auth')return Promise.resolve(reply(200,{authenticated:true,csrf:'fixture'}));
 return new Promise(()=>{});
};
</script>"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async f=>{for(let i=0;i<180;i++){if(f())return;await frame()}throw Error('search replay '+lookups+' '+document.body.innerText.slice(0,180))};
 const field=()=>document.querySelector('.stock-search input');
 await until(field);
 const box=field(),root=box.closest('.stock-search'),states=[];
 function input(v){Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(box,v);
   box.dispatchEvent(new Event('input',{bubbles:true}));}
 function key(k){box.dispatchEvent(new KeyboardEvent('keydown',{key:k,bubbles:true,cancelable:true}));}
 const status=()=>root.querySelector('[role=status]')?.textContent||'';
 const options=()=>[...root.querySelectorAll('[role=option]')];
 const sample=()=>states.push({expanded:box.getAttribute('aria-expanded'),status:status(),value:box.value,
  rows:options().map(e=>[e.textContent,e.getAttribute('aria-selected')]),
  active:options().findIndex(e=>e.id===box.getAttribute('aria-activedescendant')),
  injected:!!root.querySelector('img')});
 box.focus();input('fixture');await until(()=>replies.length===1);sample();
 const rows=[{symbol:'US.FIXA',name:'fixture <img src=x>',kind:'stock'},{symbol:'US.FIXB',name:'fixture 二',kind:'etf'}];
 replies.shift()(200,{results:rows,stale:false});await until(()=>options().length===2);sample();
 key('ArrowDown');await until(()=>options()[1].getAttribute('aria-selected')==='true');sample();
 key('Escape');await until(()=>box.getAttribute('aria-expanded')==='false');sample();
 key('ArrowUp');await until(()=>options().length===2);sample();
 input('future');await until(()=>replies.length===1);
 input('fixture');await until(()=>options().length===2);replies.shift()(200,{results:[{symbol:'US.BAD',name:'cancelled'}]});
 await frame();sample();
 input('二');await until(()=>replies.length===1);sample();replies.shift()(503,{});await until(()=>status().includes('暂不可用'));sample();
 input('refresh');await until(()=>replies.length===1);
 replies.shift()(200,{results:[],refreshing:true,stale:true,message:'准备更新'});await until(()=>status()==='准备更新');sample();
 await until(()=>replies.length===1);replies.shift()(200,{results:rows.slice(0,1),stale:true});await until(()=>options().length===1);sample();
 box.dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true}));
 input('拼音');await frame();key('Enter');key('ArrowDown');
 await new Promise(r=>setTimeout(r,90));sample();
 if(replies.length)throw Error('queried during composition');
 box.dispatchEvent(new CompositionEvent('compositionend',{bubbles:true,data:'拼音'}));
 await until(()=>replies.length===1);replies.shift()(200,{results:rows});await until(()=>options().length===2);sample();
 options()[1].dispatchEvent(new MouseEvent('mouseover',{bubbles:true}));
 options()[1].dispatchEvent(new MouseEvent('mouseenter'));
 await until(()=>options()[1].getAttribute('aria-selected')==='true');sample();
 root.querySelector('.add-symbol button').focus();await frame();sample();
 const elsewhere=document.createElement('button');document.body.append(elsewhere);elsewhere.focus();
 root.querySelector('.add-symbol button').dispatchEvent(new FocusEvent('focusout',{bubbles:true,relatedTarget:elsewhere}));
 await until(()=>box.getAttribute('aria-expanded')==='false');sample();elsewhere.remove();
 box.focus();box.dispatchEvent(new FocusEvent('focus'));box.dispatchEvent(new FocusEvent('focusin',{bubbles:true}));
 await until(()=>options().length===2);options()[0].click();
 await until(()=>box.getAttribute('aria-expanded')==='false');sample();
 return {states,lookups};
})()"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1', type=Path)
    parser.add_argument('--dist', type=Path, default=Path(__file__).resolve().parents[1]/'app/static')
    args = parser.parse_args()
    for route, width in [('/', 1100), ('/chart', 1100)]:
        def replay(dist):
            with serve(dist, mock=MOCK) as origin:
                return inspect_page(origin+route, width, 'dark', REPLAY)
        result = replay(args.dist)
        assert len(result['lookups']) == 6, result
        assert not any(s['injected'] for s in result['states'])
        if args.v1:
            assert result == replay(args.v1/'app/static'), result
        print(f'{route} search input, navigation, cache, cancelled responses and retry verified')


if __name__ == '__main__':
    main()

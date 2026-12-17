"""Compare progressive radar rankings, scan selection and constituent dialogs with V1."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK=r"""<script>
const net=fetch.bind(window);
window.queue=[];window.paths=[];Date.now=()=>1762069800000;
window.fetch=(path,init)=>{
 if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
 const reply=(code,body)=>new Response(JSON.stringify(body),{status:code,headers:{'Content-Type':'application/json'}});
 if(/\/radar\/(catalog|members|heatmap)\?/.test(path)||path.includes('/quotes?symbols=US.XL')){
  paths.push(path);return new Promise((resolve,reject)=>{
   queue.push({path,reply:(c,v)=>resolve(reply(c,v))});
   if(!location.search.includes('late=1'))init?.signal?.addEventListener('abort',()=>reject(new DOMException('Aborted','AbortError')),{once:true});
  });
 }
 if(path.endsWith('/settings/workspace'))return Promise.resolve(reply(200,{value:{}}));
 if(path.endsWith('/settings/theme'))return Promise.resolve(reply(200,{value:'dark'}));
 if(path==='/api/trade/auth')return Promise.resolve(reply(200,{authenticated:true,csrf:'fixture'}));
 return new Promise(()=>{});
};
</script>"""

REPLAY=r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async f=>{for(let i=0;i<160;i++){if(f())return;await frame()}throw Error('rankings '+JSON.stringify(paths)+' '+document.body.innerText.slice(-420))};
 const button=(label,n=document)=>[...n.querySelectorAll('button')].find(e=>e.textContent===label);
 const cn=location.search.includes('CN'),prefix=cn?'SH.':'US.';
 await until(()=>button('市场雷达')&&button('A 股'));
 if(cn){button('A 股').click();await frame()}button('市场雷达').click();await until(()=>button('板块行情'));button('板块行情').click();
 const reply=async(kind,body,status=200)=>{await until(()=>queue.some(x=>x.path.includes(kind)));const i=queue.findIndex(x=>x.path.includes(kind));queue.splice(i,1)[0].reply(status,body);await frame()};
 const radar=()=>document.querySelector('.market-radar'),dialog=()=>radar().querySelector('dialog');
 const find=s=>radar().querySelector(s),all=s=>[...radar().querySelectorAll(s)];
 const a=prefix+'BK1',b=prefix+'BK2',c=prefix+'BK3';
 const rows=()=>all('.radar-stocks tbody tr').map(tr=>[...tr.cells].map(td=>td.textContent));
 const state=()=>({rows:rows(),selected:all('tr.selected small').map(e=>e.textContent),buttons:all('.radar-toolbar button,.radar-header button').map(e=>[e.textContent,e.disabled]),
  text:radar().innerText,options:all('select').map(el=>[el.value,...[...el.options].map(o=>[o.value,o.text])]),query:find('[aria-label="搜索板块"]').value,
  injected:!!find('tbody img'),focus:radar().contains(document.activeElement)?(document.activeElement.ariaLabel||document.activeElement.textContent):null});
 const history=[];
 await until(()=>queue.length&&radar());
 history.push(state());
 const cat={source:'目录源',updated:1762069800,rows:[{symbol:a,name:'银行 2',change:null,turnover:2e7},{symbol:b,name:'<股&>',change:2.125,leader:'US.X'}],stale:true};
 await reply('catalog?',cat);history.push(state());
 const heat={source:'热图源',updated:1762069800,rows:[{symbol:b,up:3,flat:1,down:0},{symbol:c,name:'银行 10',change:-1.005,turnover:2.3456e8}],next_page:'二 & /?+'};
 await reply('heatmap?',heat);history.push(state());
 await reply('heatmap?',{...heat,rows:[{symbol:a,change:2.125}],stale:true,error:'上游 <错>'});history.push(state());
 const setSort=async v=>{const e=all('.radar-toolbar select')[1];e.value=v;e.dispatchEvent(new Event('change',{bubbles:true}));await frame()};
 const setKind=async v=>{const e=all('.radar-toolbar select')[0];e.value=v;e.dispatchEvent(new Event('change',{bubbles:true}));await frame()};
 const search=async text=>{const e=find('[aria-label="搜索板块"]');e.focus();Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(e,text);e.dispatchEvent(new Event('input',{bubbles:true}));await frame()};
 for(const sort of ['changeAsc','turnover','name','change']){await setSort(sort);history.push(state())}
 await search('银行');button('全选当前结果',radar()).click();await frame();history.push(state());
 await search('不存在');history.push(state());await search('');
 let check=find('tr.selected input');check.focus();check.click();await frame();history.push(state());
 const favorite=find('button[aria-label^="收藏"]');favorite.focus();favorite.click();await frame();history.push(state());
 button('清空选择',radar()).click();await frame();
 const member=button('成分股',radar());member.focus();member.click();await until(()=>dialog()?.open);
 const modal=()=>({text:dialog().innerText,rows:[...dialog().querySelectorAll('.radar-member-list button')].map(e=>e.textContent),
  buttons:[...dialog().querySelectorAll('button')].map(e=>[e.textContent,e.disabled]),busy:dialog().querySelector('.radar-member-list').ariaBusy,focus:document.activeElement?.ariaLabel||document.activeElement?.textContent});
 const members=[modal()];
 await reply('members?',{detail:'无权限 <&>'},403);members.push(modal());
 button('重试',dialog()).click();await reply('members?',{rows:[{symbol:prefix+'TEST',name:'测试 <股>'}],stale:true,error:'过期'});members.push(modal());
 button('重试',dialog()).click();await reply('members?',{rows:[]});members.push(modal());
 button('关闭',dialog()).click();await frame();
 await setKind('concept');await until(()=>queue.some(r=>r.path.includes('kind=concept')));const stale=queue.shift();
 await setKind('industry');await reply('catalog?',{rows:[],provider:'空目录'});await reply('heatmap?',{rows:[],next_page:''});stale.reply(200,cat);await frame();
 const empty=state();
 if(!cn){
  await setKind('theme');await reply('heatmap?',{rows:[],next_page:''});history.push(state());
  await setKind('etf');await reply('catalog?',{rows:[{symbol:'US.XLK',name:'科技'},{symbol:'US.XLF',name:'金融',change:1}]});
  await reply('quotes?symbols=US.XL',{quotes:[{symbol:'US.XLK',change_percent:5.25,provider:'ETF 源'}],stale:true});history.push(state());
 }else{
  await search('银行');await setSort('name');
  button('打板行情',radar()).click();await frame();button('板块行情',radar()).click();await reply('catalog?',cat);await reply('heatmap?',{...heat,next_page:''});history.push(state());
 }
 button('全选当前结果',radar()).click();await frame();
 const scan=all('.radar-toolbar button').find(e=>e.textContent.startsWith('扫描已选'));const scanned=scan.textContent;
 scan.click();await until(()=>!document.querySelector('.market-radar'));
 return {history,empty,members,scanned,paths};
})()"""


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',type=Path)
    parser.add_argument('--dist',type=Path,default=Path(__file__).resolve().parents[1]/'app/static')
    args=parser.parse_args()
    for route,width,market in [('/',1100,'US'),('/chart',390,'CN')]:
        def capture(dist,late=False):
            with serve(dist,mock=MOCK) as origin:
                return inspect_page(origin+route+'?fixture='+market+('&late=1' if late else ''),width,'dark',REPLAY)
        result=capture(args.dist)
        assert not result['empty']['rows'] and '数据源重复返回分页游标' in result['history'][3]['text']
        assert len(result['history'][3]['rows'])==3 and '成分名单为缓存' in result['members'][2]['text'],(len(result['history'][3]['rows']),result['members'][2]['text'])
        assert '扫描已选（2）'==result['scanned']
        if market=='US':
            assert capture(args.dist,late=True)==result
        if args.v1:
            old=capture(args.v1/'app/static')
            for key in old:
                if key=='history':
                    for index,(current,previous) in enumerate(zip(result[key],old[key],strict=True)):
                        for field in previous:
                            assert current[field]==previous[field],(key,index,field,current[field],previous[field])
                else:
                    assert result[key]==old[key],(key,result[key],old[key])
        print(f'{route} {width}px {market} board pages, sorting, selection, favorites, members and scanning verified')


if __name__=='__main__':
    main()

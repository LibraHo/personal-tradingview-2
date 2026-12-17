"""Replay the A-share limit-up board through its production navigation in local Chromium."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK = """<script>
const net=fetch.bind(window);
window.pending=[];window.paths=[];
window.fetch=(path,init)=>{
 if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
 const reply=(code,data)=>new Response(JSON.stringify(data),{status:code});
 if(path.includes('/radar/limit-up')){
   paths.push([path,init.cache]);
   return new Promise(resolve=>pending.push((code,data)=>resolve(reply(code,data))));
 }
 if(path.endsWith('/settings/workspace'))return Promise.resolve(reply(200,{value:{}}));
 if(path.endsWith('/settings/theme'))return Promise.resolve(reply(200,{value:'dark'}));
 if(path==='/api/trade/auth')return Promise.resolve(reply(200,{authenticated:true,csrf:'fixture'}));
 return new Promise(()=>{});
};
</script>"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async f=>{for(let i=0;i<160;i++){if(f())return;await frame()}throw Error('limit board '+document.body.innerText.slice(0,450))};
 const button=(label,parent=document)=>[...parent.querySelectorAll('button')].find(e=>e.textContent===label);
 await until(()=>button('A 股')&&button('市场雷达'));
 button('A 股').click();await frame();button('市场雷达').click();await until(()=>button('打板行情'));button('打板行情').click();
 const board=()=>document.querySelector('.limit-board');
 const q=s=>board().querySelector(s),all=s=>[...board().querySelectorAll(s)];
 await until(()=>board()&&pending.length);
 const loading=board().innerText;
 const stock=(symbol,name,i)=>({symbol,name,industry:['银行',' 科技 ','科技',null,'金融'][i],
   streak:[2,2,1,3,null][i],change:[1.005,-2.2,null,8.5,0][i],price:[2,10.1,null,12,0][i],
   first_seal:[93001,92959,250404,null,125959][i],last_seal:[94500,94600,96000,59,0][i],
   reopen_count:[0,1,0,2,null][i],sealed_funds:[9000,100_000_000,null,1e11,7654321][i],
   turnover_amount:[12345,2e7,0,null,9.8e7][i],turnover_pct:[0,2,null,-1,10][i],
   seal_to_turnover_pct:[20,null,2,17,-0.5][i],seal_to_float_pct:[10,0,-8,null,4][i]});
 const snapshot={sealed:[stock('SZ.10','深10号',0),stock('SH.2','深2号',1),stock('SH.03','',2),
    stock('SH.9','<测试&>',3),stock('SH.5','深02号',4)],broken:[stock('SZ.8','炸板股',2)],
    dates:['2026-05-02','2026-05-01'],trade_date:'2026-05-02',updated:1762069800,source:'来源 <&>',stale:true,error:'上游 <暂缺>'};
 pending.shift()(200,snapshot);await until(()=>q('tbody tr'));
 const rows=()=>all('tbody tr').map(row=>[...row.cells].map(e=>e.textContent));
 const state=()=>({rows:rows(),text:board().innerText,headers:all('th').map(e=>[e.textContent,e.ariaSort,e.firstElementChild?.title]),injected:!!q('tbody img')});
 const initial=state();
 const geometry=['.lb-heading','.lb-metrics','.lb-filters','.radar-table','tbody tr'].map(s=>{
   const r=q(s).getBoundingClientRect();return [r.x,r.y,r.width,r.height]});
 const orders=[];
 for(let i=0;i<14;i++)for(let n=0;n<2;n++){
   const b=all('.table-sort')[i];b.focus();b.click();await frame();
   orders.push([q('th[aria-sort]').textContent,q('th[aria-sort]').ariaSort,all('tbody small').map(e=>e.textContent),document.activeElement.ariaLabel]);
 }
 async function select(label,v){const e=q('[aria-label="'+label+'"]');e.value=v;e.dispatchEvent(new Event('change',{bubbles:true}));await frame()}
 async function search(text){
   const e=q('input');e.focus();Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(e,text);
   e.dispatchEvent(new Event('input',{bubbles:true}));await frame();
 }
 const subsets=[],record=()=>subsets.push([all('tbody small').map(e=>e.textContent),q('select[aria-label="连板高度"]')?.value??null,q('input').value,all('p.radar-meta').at(-1).textContent]);
 for(const g of ['首封未开','回封','炸板','全部封板']){button(g,board()).click();await frame();record()}
 await select('连板高度','multi');record();
 for(const term of ['  科技 ',' SH.9 ','不会出现','']){await search(term);record()}
 button('炸板',board()).click();await frame();record();
 button('建打板计划',board()).click();await until(()=>document.querySelector('dialog[open].chart-plan-dialog'));
 const plan=document.querySelector('.chart-plan-heading').innerText;
 document.querySelector('[aria-label="关闭交易计划"]').click();await frame();
 button('全部封板',board()).click();await frame();record();
 button('刷新',document.querySelector('.review-page-header')).click();await until(()=>pending.length);
 const refreshing=state();pending.shift()(503,{detail:'读取 <失败>'});await until(()=>board().innerText.includes('读取 <失败>'));const failed=state();
 await select('打板交易日',snapshot.dates[1]);await until(()=>pending.length);
 const old=pending.shift(),changing=board().innerText;
 await select('打板交易日',snapshot.dates[0]);await until(()=>pending.length);
 pending.shift()(200,{...snapshot,trade_date:'新日期',sealed:[],broken:[],stale:false});await until(()=>board().innerText.includes('新日期'));
 old(200,{...snapshot,trade_date:'过期日期'});await frame();const empty=state();
 return {loading,initial,geometry,orders,subsets,plan,refreshing,failed,changing,empty,paths};
})()"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1', type=Path)
    parser.add_argument('--dist', type=Path, default=Path(__file__).resolve().parents[1]/'app/static')
    args = parser.parse_args()
    for route, width in [('/', 1100), ('/chart', 390)]:
        def capture(dist):
            with serve(dist, mock=MOCK) as origin:
                return inspect_page(origin + route, width, 'dark', REPLAY)
        result = capture(args.dist)
        assert len(result['initial']['rows']) == 5 and len(result['orders']) == 28
        assert result['subsets'][0][0] and len(result['subsets'][1][0]) == 2
        assert 'SZ.8' in result['plan'] and '过期日期' not in result['empty']['text']
        assert '读取 <失败>' in result['failed']['text'],result['failed']['text']
        assert not result['empty']['rows'] and all(cache == 'no-store' for _, cache in result['paths'])
        if args.v1:
            baseline = capture(args.v1/'app/static')
            for key in baseline:
                assert result[key] == baseline[key], (key, result[key], baseline[key])
        print(f'{route} {width}px verified all 14 sort columns, filters, plan, refresh and stale replies')


if __name__ == '__main__':
    main()

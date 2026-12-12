"""Compare the scanner history table, controls and delivery receipts in the production UI."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK = r"""<script>
const net=fetch.bind(window);
window.historyRequests=[];
const codes=['running','paused','cancelled','completed','unknown','queued','pausing','cancelling','failed','interrupted','partial'];
const jobs=codes.map((status,i)=>({id:'job'+i,plan_name:i===10?'方案 <b>保留文本</b>':'方案 <'+i+'>',market:['US','CN','mixed'][i%3],
 live:i%2===0,source:['browser','api','monitor','legacy'][i%4],monitor_id:i<5?'m':null,
 status,created:1794453412+i,started:i?0:1794453420,finished:i===2?1794453500:null,
 current_symbol:i===0?'US.AAPL':null,current_period:i===0?'1d':null,done:i,total:i%2?0:12,
 plan_version:i,condition_count:i||null,queue_position:i===5?1:null,
 scope_summary:{selected_groups:i%2?['组 & A','<乙>']:[],missing_groups:i===1?['old']:[]},
 failure_count:i===8?2:0,error:i===4?'上游异常 <错>':null,
 push_counts:i===0?{retry:2,accepted:1,skipped:3,'未知':0}:i%2?null:{},complete:i>0,
 plan:{name:'历史参数',periods:['1d'],rules:[],scope:{kind:'all'}},results:[],failures:[]}));
const receipts=['pending','sending','accepted','retry','failed','unknown','cancelled','其他'];
function detail(job){
 const i=Number(job.id.slice(3));
 const push_audit=i===0?{known:true,signals:[
  {event_id:'e1',symbol:'US.AAPL',period:'1d',confirmation:'confirmed',detected_at:1794453412,reason:'',deliveries:receipts.map((status,n)=>({channel_id:'c'+n,channel:'渠道 <'+n+'>',status,attempts:n,updated:n&&1794453412,error:n===4?'失败 <&>':''}))},
  {event_id:'e2',symbol:'US.MSFT',period:'5m',confirmation:'preview',reason:'未绑定',deliveries:[]}
 ]}:{known:i!==2,signals:[]};
 const results=i===1?[{status:'failed'},{signal_note:'顺序 <A>'},{note:'后项'},{note:'顺序 <A>'}]:[];
 return {...job,push_audit,results};
}
window.fetch=(path,init={})=>{
 if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
 const reply=(data)=>Promise.resolve(new Response(JSON.stringify(data),{status:200}));
 if(path==='/api/trade/auth')return reply({authenticated:true,csrf:'fixture'});
 if(path.endsWith('/settings/theme'))return reply({value:'dark'});
 if(path.endsWith('/settings/workspace'))return reply({value:{}});
 if(!path.includes('/scanner/'))return new Promise(()=>{});
 const key=path.split('/scanner/')[1];
 if(key.startsWith('jobs?'))return reply(key.includes('cursor=')?{items:[]}:{items:jobs,next_cursor:'old'});
 if(key.startsWith('jobs/')){
   const [,id,operation]=key.split('/');
   const job=jobs.find(item=>item.id===id);
   if(operation){historyRequests.push([id,operation,init.method]);job.status=operation==='pause'?'paused':operation==='resume'?'running':'cancelled'}
   return reply(detail(job));
 }
 return reply({items:[],targets:[],groups:[],names:{}});
};
</script>"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async f=>{for(let i=0;i<180;i++){if(f())return;await frame()}throw Error('scanner history '+document.body.innerText.slice(-900))};
 const all=(s,root=document)=>[...root.querySelectorAll(s)];
 const button=(name,root=document)=>all('button',root).find(b=>b.textContent===name);
 await until(()=>button('扫描记录'));button('扫描记录').click();
 const table=()=>document.querySelector('.scan-job-history'),row=i=>table()?.querySelectorAll('tbody tr')[i];
 await until(()=>row(10));
 const snap=()=>({text:table().innerText,buttons:all('button',table()).map(n=>[n.textContent,n.disabled]),selected:all('tr.selected',table()).map(n=>n.rowIndex),size:[table().offsetWidth,table().offsetHeight]});
 const history=[snap()],audits=[],focus=[];
 if(row(10).querySelector('td b'))throw Error('job name parsed as markup');
 const audit=()=>document.querySelector('[aria-label="本次推送记录"]');
 for(const i of [0,1,2,3,4]){
   const link=row(i).querySelector('.scan-job-link');
   link.focus({preventScroll:true});link.click();
   await until(()=>row(i)?.className==='selected'&&audit());
   focus.push([document.activeElement===link,link===row(i).querySelector('.scan-job-link')]);
   audits.push({text:audit().innerText,items:all('li',audit()).map(n=>n.textContent),size:[audit().offsetWidth,audit().offsetHeight]});
 }
 for(const [op,after] of [['暂停任务','继续任务'],['继续任务','暂停任务'],['取消任务',null]]){
   const b=button(op,row(0));b.focus();b.click();
   await until(()=>after?button(after,row(0))&&!button(after,row(0)).disabled:!all('button',row(0)).some(b=>b.textContent==='取消任务'));
   history.push(snap());
 }
 button('更早记录',table()).click();await until(()=>table()&&!row(0)&&button('最新记录',table())&&!button('最新记录',table()).disabled);history.push(snap());
 button('最新记录',table()).click();await until(()=>row(10));history.push(snap());
 return {history,audits,focus,requests:window.historyRequests};
})()"""

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--dist', type=Path, default=Path(__file__).resolve().parents[1]/'app/static')
    parser.add_argument('--v1', type=Path)
    args = parser.parse_args()
    for route,width in [('/',1100),('/chart',390)]:
        def capture(dist):
            with serve(dist,mock=MOCK) as origin:
                return inspect_page(origin+route+'?view=scanner',width,'dark',REPLAY)
        current=capture(args.dist)
        assert current['requests']==[['job0',op,'POST'] for op in ('pause','resume','cancel')]
        assert '接收端已确认' in current['audits'][0]['text']
        assert current['audits'][1]['items']==['行情或条件计算失败（1 项）','顺序 <A>（2 项）','后项（1 项）']
        assert '无法核实' in current['audits'][2]['text'] and '本次没有产生新信号' in current['audits'][3]['text']
        if args.v1:
            prior=capture(args.v1/'app/static')
            for key in current:
                assert prior[key]==current[key],(route,key,prior[key],current[key])
        print(f'{route} at {width}px: 11 job states, pagination, controls and delivery receipts verified',flush=True)

if __name__=='__main__':
    main()

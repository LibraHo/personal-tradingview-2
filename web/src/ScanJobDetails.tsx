import {useMemo} from 'react';
import {useMarkup} from './ScanJobHistory';
import {auditHtml} from './scanRuleModel';

export default function ScanJobDetails({job}:{job:Record<string,any>}){
 if(!job.execution_plan&&!job.plan)return <p>此历史任务未保存条件快照。</p>;
 return <RecordView job={job}/>;
}
function RecordView({job}:{job:Record<string,any>}){
 const html=useMemo(()=>auditHtml(job),[job]);
 const root=useMarkup<HTMLElement>(html);
 const exportRecord=()=>{
  const data={job_id:job.id,source:job.source,market_feed:job.market_feed,market_sources:job.market_sources,monitor_id:job.monitor_id,created:job.created,started:job.started,finished:job.finished,status:job.status,
   plan:job.plan,execution_plan:job.execution_plan,scope_snapshot:job.scope_snapshot,targets:job.targets,failures:job.failures,error:job.error,push_audit:job.push_audit,controls:job.controls};
  const url=URL.createObjectURL(new Blob([JSON.stringify(data,null,2)],{type:'application/json'}));
  const a=document.createElement('a');a.href=url;a.download=`scan-${job.id}.json`;a.click();setTimeout(()=>URL.revokeObjectURL(url),1000);
 };
 return <section ref={root} className="scan-audit" aria-label="本次扫描完整记录" onClick={event=>{
   if(event.target instanceof HTMLButtonElement&&event.target.dataset.action==='export')exportRecord();
 }}/>;
}

import {sessionState,type Market,type MonitorMarket,type Timing} from './monitorSessions';

type JobProgress={id:string;status:string;done?:number;total?:number};
export type MonitorExecution={
 validity_status?:'active'|'triggered'|'expired';
 start_notice_channels?:number;
 schedule_state?:string;
 active_job?:JobProgress|null;
 last_completed_job?:(JobProgress&{matched_count?:number;failure_count?:number;finished?:number|null})|null;
 last_job?:string|null;
 last_run?:number|null;
 last_status?:string|null;
 last_error?:string|null;
};
export function monitorStartNotice(m:{start_notice_channels?:number;push_channel_ids?:string[];push_channels?:number}){
 if((m.start_notice_channels??0)>0)return '开始通知已加入推送队列（'+m.start_notice_channels+' 个渠道）。';
 if(!m.push_channel_ids?.length&&!m.push_channels)return '仅记录信号。';
 return m.start_notice_channels===0?'开始通知未入队。':'';
}
type MonitorState={label:string;kind:'active'|'waiting'|'paused'|'ended';detail?:string};
type LastResult={label:string;tone:'neutral'|'success'|'warning'|'error';time?:number;jobId?:string};
const workStates:Record<string,MonitorState>={
 running:{label:'检查中',kind:'active'},queued:{label:'排队中',kind:'waiting'},
 pausing:{label:'正在暂停检查',kind:'active'},paused:{label:'本次检查已暂停',kind:'paused'},
 cancelling:{label:'正在取消检查',kind:'active'},
};

export function getMonitorState(m:Timing&MonitorExecution&{enabled:boolean},market:MonitorMarket,clocks:Record<Market,string>):MonitorState{
 if(m.validity_status==='triggered')return {label:'已触发失效',kind:'ended'};
 if(m.validity_status==='expired')return {label:'已到期',kind:'ended'};
 const job=m.active_job,state=job&&workStates[job.status];
 if(job&&state){
  const details:string[]=[];
  if(job.total&&job.done!=null)details.push(`已检查 ${job.done}/${job.total} 项`);
  if(!m.enabled)details.push('后续调度已暂停');
  return {...state,detail:details.join(' · ')||undefined};
 }
 if(!m.enabled)return {label:'已暂停',kind:'paused'};
 if(m.schedule_state==='outside_session')return {label:'时段外等待',kind:'waiting'};
 if(m.schedule_state==='market_closed')return {label:'休市等待',kind:'waiting'};
 if(m.schedule_state==='calendar_pending')return {label:'等待确认交易日',kind:'waiting'};
 if(m.schedule_state==='waiting')return {label:'等待检查',kind:'waiting'};
 const clock=sessionState(m,true,market,clocks);
 return {label:clock==='已启用'?'等待检查':clock,kind:'waiting'};
}

export function getMonitorLastResult(m:MonitorExecution):LastResult{
 const job=m.last_completed_job;
 const status=job?.status??m.last_status;
 const jobId=job?.id??(m.last_job&&m.last_job!==m.active_job?.id?m.last_job:undefined);
 const time=job?.finished??m.last_run??undefined;
 const count=job?.matched_count;
 const matches=count==null?'':count>0?` · 命中 ${count} 项`:' · 无命中';
 if(status==='completed')return {label:'已完成'+matches,tone:'success',time,jobId};
 if(status==='partial')return {label:'部分完成'+(count?` · 命中 ${count} 项`:'')+(job?.failure_count?` · ${job.failure_count} 项异常`:''),tone:'warning',time,jobId};
 if(status==='failed')return {label:!time&&!job?'调度失败':'检查失败',tone:'error',time,jobId};
 if(status==='cancelled')return {label:'已取消',tone:'neutral',time,jobId};
 if(status==='interrupted')return {label:'已中断',tone:'warning',time,jobId};
 return {label:'尚无检查结果',tone:'neutral'};
}

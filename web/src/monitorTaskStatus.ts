import type {Market,MonitorMarket,Timing} from './monitorSessions';
import {monitorTiming} from './monitorTimingModel';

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
 const {start_notice_channels,push_channel_ids,push_channels}=m;
 return monitorTiming<string>('notice',{start_notice_channels,push_channel_ids,push_channels});
}
type MonitorState={label:string;kind:'active'|'waiting'|'paused'|'ended';detail?:string};
type LastResult={label:string;tone:'neutral'|'success'|'warning'|'error';time?:number;jobId?:string};

export function getMonitorState(m:Timing&MonitorExecution&{enabled:boolean},market:MonitorMarket,clocks:Record<Market,string>):MonitorState{
 const {enabled,schedule,session_windows,active_job,schedule_state,validity_status}=m;
 const fields=monitorTiming<[string,MonitorState['kind'],(string|null)?]>('monitorState',
  {enabled,schedule,session_windows,active_job,schedule_state,validity_status},market,clocks);
 const [label,kind,detail]=fields;
 return fields.length===2?{label,kind}:{label,kind,detail:detail??undefined};
}

export function getMonitorLastResult(m:MonitorExecution):LastResult{
 const {last_completed_job,last_status,last_job,last_run,active_job}=m;
 const fields=monitorTiming<[string,LastResult['tone'],(number|null)?,(string|null)?]>('lastResult',
  {last_completed_job,last_status,last_job,last_run,active_job});
 const [label,tone,time,jobId]=fields;
 return fields.length===2?{label,tone}:{label,tone,time:time??undefined,jobId:jobId??undefined};
}

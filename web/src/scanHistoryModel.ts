import {browserInstance} from './browserModel';

type Core = {memory: WebAssembly.Memory; scan_history_input(size:number):number;
  scan_history_view(kind:number):number; scan_history_size():number};
let core: Core;
const encoder=new TextEncoder(),decoder=new TextDecoder();
export function project<T>(kind:number, payload:unknown):T {
  core ??= browserInstance() as unknown as Core;
  const bytes=encoder.encode(JSON.stringify(payload));
  const input=core.scan_history_input(bytes.length);
  new Uint8Array(core.memory.buffer,input,bytes.length).set(bytes);
  const output=core.scan_history_view(kind);
  return JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,output,core.scan_history_size())));
}
type Job=Record<string,any>;
export type Operation='pause'|'resume'|'cancel';
type Button=[Operation,string];
type HistoryRow={id:string;name:string;market:string;scope:string;conditions:string;missing:boolean;
  source:string;status:string;progress:string;error:string;push:string|null;current:string;
  created?:number;started?:number;finished?:number;controls:Button[]};
type Audit={message:string;reasons:string[];signals:{id:string;header:string;detected:number;reason:string;
  deliveries:{id:string;prefix:string;updated:number;error:string}[]}[]};

export function historyRows(jobs:Job[]) {
  return project<HistoryRow[]>(0,jobs.map(job=>({...job,push_counts:job.push_counts && Object.entries(job.push_counts)})));
}
export function signalAudit(job:Job) {
  const {push_audit,status,error}=job;
  const results=push_audit?.known && !push_audit.signals?.length
    ?job.results?.map(({status,note,signal_note}:Job)=>({status,note,signal_note})):undefined;
  return project<Audit>(1,{push_audit,status,error,results});
}
export const jobButtons=(status:string)=>project<Button[]>(2,status??'');
export const jobStatus=(status:string)=>project<string>(3,status??'');
export const jobPhase=(phase:string)=>project<string|null>(4,phase??'');
export const scanSourceText=(job:Job)=>project<string>(5,{source:job.source,monitor_id:job.monitor_id});

const formatter = new Intl.DateTimeFormat('zh-CN',{
  timeZone:'Asia/Shanghai', year:'numeric', month:'2-digit', day:'2-digit',
  hour:'2-digit', minute:'2-digit', second:'2-digit', hour12:false,
});
export const formatScanTime = (value?:number) => value ? formatter.format(new Date(value*1000)) : '—';

export function historyHtml(rows:HistoryRow[], selectedId:string|undefined, busy:boolean, hasMore:boolean, isOlder:boolean) {
  return project<string>(6,{selectedId,busy,hasMore,isOlder,rows:rows.map(row=>({...row,
    created:formatScanTime(row.created),started:formatScanTime(row.started),finished:formatScanTime(row.finished)}))});
}
export const controlsHtml=(status:string,busy:boolean)=>project<string>(7,{actions:jobButtons(status),busy});
export function receiptsHtml(job:Job) {
  const audit=signalAudit(job);
  return project<string>(8,{...audit,signals:audit.signals.map(signal=>({...signal,
    detected:formatScanTime(signal.detected),deliveries:signal.deliveries.map(d=>({...d,updated:formatScanTime(d.updated)}))}))});
}

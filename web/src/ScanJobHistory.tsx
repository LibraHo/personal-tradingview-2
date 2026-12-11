import {useMemo} from 'react';
import {historyRows,jobButtons,type Operation} from './scanHistoryModel';

const formatter = new Intl.DateTimeFormat('zh-CN', {
  timeZone:'Asia/Shanghai', year:'numeric', month:'2-digit', day:'2-digit',
  hour:'2-digit', minute:'2-digit', second:'2-digit', hour12:false,
});
export const formatScanTime = (value?:number) => value ? formatter.format(new Date(value*1000)) : '—';
type Job = Record<string,any>;
type Control = (id:string,action:Operation)=>void;

function Controls({id,buttons,busy,onControl}:{id:string;buttons:ReturnType<typeof jobButtons>;busy:boolean;onControl:Control}) {
  return <div className="scan-job-actions" role="group" aria-label="任务操作">
    {buttons.map(([action,label])=><button key={action} disabled={busy} onClick={()=>onControl(id,action)}>{label}</button>)}
  </div>;
}
export function JobControls({job,busy,onControl}:{job:Job;busy:boolean;onControl:Control}) {
  return <Controls id={job.id} buttons={jobButtons(job.status)} busy={busy} onControl={onControl}/>;
}

export default function ScanJobHistory({jobs,selectedId,busy,onSelect,onControl,hasMore,isOlder,onOlder,onLatest}:{
  jobs:Job[];selectedId?:string;busy:boolean;hasMore:boolean;isOlder:boolean;onOlder:()=>void;onLatest:()=>void;onSelect:(id:string)=>void;onControl:Control;
}) {
  const rows=useMemo(()=>historyRows(jobs),[jobs]);
  return <section className="scan-job-history" aria-label="扫描任务记录">
    <h3>扫描记录 <small>北京时间 · 本页 {jobs.length} 次</small></h3>
    {!jobs.length?<p>还没有扫描任务。提交后会在这里记录时间、进度和参数。</p>:
      <div className="scan-job-history-table"><table className="market-table">
        <thead><tr><th>方案 / 任务</th><th>触发来源 / 范围 / 条件</th><th>状态 / 进度</th><th>创建 / 开始</th><th>完成时间</th><th>操作</th></tr></thead>
        <tbody>{rows.map(job=><tr key={job.id} className={selectedId===job.id?'selected':''}>
          <td><button className="scan-job-link" disabled={busy} onClick={()=>onSelect(job.id)}>{job.name}</button>
            <small>{job.market}</small>
            <small className="scan-job-id">{job.id}</small></td>
          <td><strong>{job.source}</strong><small>{job.scope}</small><small>{job.conditions}</small>{job.missing&&<small>有指定分组缺失</small>}</td>
          <td><strong>{job.status}</strong><small>{job.progress}</small><small>{job.error}</small>
            {job.push!==null&&<small>{job.push}</small>}<small>{job.current}</small></td>
          <td>{formatScanTime(job.created)}<small>开始 {formatScanTime(job.started)}</small></td>
          <td>{formatScanTime(job.finished)}</td>
          <td><Controls buttons={job.controls} id={job.id} busy={busy} onControl={onControl}/></td>
        </tr>)}</tbody>
      </table></div>}
    {(hasMore||isOlder)&&<div className="scan-job-actions"><button disabled={busy||!isOlder} onClick={onLatest}>最新记录</button><button disabled={busy||!hasMore} onClick={onOlder}>更早记录</button></div>}
  </section>;
}

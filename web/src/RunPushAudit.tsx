import {formatScanTime} from './ScanJobHistory';

type Delivery={channel_id:string;channel:string;status:string;attempts:number;error:string;updated:number};
type Signal={event_id:string;symbol:string;period:string;confirmation:string;detected_at:number;reason:string;deliveries:Delivery[]};
const states:Record<string,string>={pending:'已触发，排队待发',sending:'发送中',accepted:'接收端已确认',retry:'发送失败，等待重试',failed:'发送失败',unknown:'发送结果未确认',cancelled:'订阅已变更，投递已取消'};

export default function RunPushAudit({job}:{job:Record<string,any>}){
 const audit=job.push_audit;
 const signals:Signal[]=audit?.signals||[];
 const reasons=new Map<string,number>();
 if(!signals.length){
  for(const row of job.results||[]){
   const reason=row.status==='failed'?'行情或条件计算失败':row.signal_note||row.note;
   if(reason)reasons.set(reason,(reasons.get(reason)||0)+1);
  }
 }
 const active=['queued','running','pausing','paused','cancelling'].includes(job.status);
 return <section className="scan-audit" aria-label="本次推送记录">
  <h4>本次推送记录</h4>
  {!audit?.known?<p>这次扫描未保存推送关联记录，无法核实是否发出。</p>:signals.length?
   signals.map(signal=><div key={signal.event_id}>
    <strong>{signal.symbol} · {signal.period} · {signal.confirmation==='confirmed'?'收盘确认':'盘中预览'}</strong>
    <small> · {formatScanTime(signal.detected_at)}</small>
    {signal.reason&&<p>未推送 · {signal.reason}</p>}
    {signal.deliveries.map(d=><p key={d.channel_id}>{d.channel} · {states[d.status]||d.status} · 尝试 {d.attempts} 次 · {formatScanTime(d.updated)} {d.error}</p>)}
   </div>):<>
    <p>{active?'本次尚未触发推送':'本次未触发推送'}{!reasons.size&&' · '+(job.error|| (active?'等待检查结果':job.status==='completed'?'本次没有产生新信号':'扫描未完整执行'))}</p>
    {!!reasons.size&&<ul>{[...reasons].map(([reason,count])=><li key={reason}>{reason}（{count} 项）</li>)}</ul>}
   </>}
 </section>;
}

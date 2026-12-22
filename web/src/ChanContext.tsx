import {useEffect,useState} from 'react';
import {analysisPath} from './marketAnalysisClient';
import type {AnalysisChart} from './MarketAnalysis';
import type {Evidence} from './StructurePanel';
import {frameSummary,type ComparisonFrame} from './chanView';

// Context is optional and potentially expensive. Fetch only after a click.
// Never mix a new primary snapshot into a historical preview.
export default function ChanContext({chart,current}:{chart:AnalysisChart;current:Evidence}){
 const [result,set]=useState<ComparisonFrame[]|string>('正在读取次级别行情…');
 useEffect(()=>{
  const controller=new AbortController();
  const q=new URLSearchParams({symbol:chart.symbol,mode:chart.mode,period:current.period,
   six:String(!!current.six),chan_policy:current.chan_policy??'balanced',context:'true'});
  if(chart.adjustment)q.set('adjustment',chart.adjustment);
  set('正在读取次级别行情…');
  fetch(analysisPath+'/structure?'+q,{signal:controller.signal,cache:'no-store'})
   .then(async r=>{if(!r.ok)throw Error();return (await r.json()).structure as Evidence})
   .then(d=>{
    if(controller.signal.aborted)return;
    const a=current.analysis?.pens.at(-1),b=d.analysis?.pens.at(-1);
    if(!d.analysis?.multi_timeframe){set('暂无区间套数据。');return}
    if(d.stale||current.stale||d.period!==current.period||d.as_of!==current.as_of||
     a?.from!==b?.from||a?.to!==b?.to||a?.p0!==b?.p0||a?.p1!==b?.p1||a?.known_bar!==b?.known_bar){
     set('主周期快照已变化或过期，请重新分析后对照。');return;
    }
    set(d.analysis.multi_timeframe);
   }).catch(()=>{if(!controller.signal.aborted)set('次级别行情暂不可用。')});
  return ()=>controller.abort();
 },[current,chart.symbol,chart.mode,chart.adjustment]);
 if(typeof result==='string')return <p role="status">{result}</p>;
 const clock=new Intl.DateTimeFormat('zh-CN',{timeZone:chart.symbol.startsWith('US.')?'America/New_York':'Asia/Shanghai',
   year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});
 const date=(t:number)=>clock.format(t*1000);
 return <section aria-label="锁笔区间套">
  <small>主周期最后一条锁定笔区间 · 独立核对下级行情，箭头表示区间内最后一笔方向。</small>
  {!result.length&&<p>暂无可核对的下级周期。</p>}
  {result.map(d=><div key={d.period}>
   <strong>{frameSummary(d)}</strong>
   {d.interval&&<div>{date(d.interval[0])} 至 {date(d.interval[1])}</div>}
   {d.status==='observed'&&<details><summary>区间内信号 · {d.inside_signals?.length??0}</summary>
    {d.inside_signals?.map(p=><div key={p.time+p.kind}>{p.kind} · {p.state==='confirmed'?'已确认':p.state==='invalid'?'已失效':'待复核'} · 确认 K 线 {date(p.known_bar)}</div>)}
   </details>}
  </div>)}
 </section>;
}

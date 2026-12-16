import {useEffect,useState} from 'react';
import type {AnalysisChart} from './MarketAnalysis';
import {analysisPath} from './marketAnalysisClient';
import {pointLabel,type Evidence} from './StructurePanel';

type Props={chart:AnalysisChart;current:Evidence};
export default function ChanLevels({chart,current}:Props){
 const [levels,set]=useState<Record<string,Evidence|null>>({});
 const [active,choose]=useState(current.period);
 const periods=current.period==='5m'?['30m','5m','1m']:['1w','1d','30m'];
 useEffect(()=>{
  const ctl=new AbortController();
  for(const period of periods.filter(p=>p!==current.period)){
   const q=new URLSearchParams({symbol:chart.symbol,mode:chart.mode,period,
     six:String(!!current.six),chan_policy:current.chan_policy??'balanced'});
   if(chart.adjustment)q.set('adjustment',chart.adjustment);
   fetch(analysisPath+'/structure?'+q,{signal:ctl.signal,cache:'no-store'})
    .then(async r=>{if(!r.ok)throw Error();return (await r.json()).structure as Evidence})
    .then(d=>{if(!ctl.signal.aborted)set(prev=>({...prev,[period]:d}))})
    .catch(()=>{if(!ctl.signal.aborted)set(prev=>({...prev,[period]:null}))});
  }
  return ()=>ctl.abort();
 },[chart.symbol,chart.mode,chart.adjustment,current]);
 const read=(p:string)=>p===current.period?current:levels[p];
 const selected=read(active);
 const zone=selected?.platforms.at(-1);
 return <div>
  <div className="chan-levels">{periods.map(p=>{
   const d=read(p);
   const last=d&&[...d.candidates,...(d.observations??[]).filter(c=>c.state==='pending')].sort((a,b)=>b.index-a.index)[0];
   return <button type="button" key={p} aria-pressed={active===p} disabled={!d} onClick={()=>choose(p)}>
    <b>{p}</b><span>{d===null?'暂不可用':!d?'读取中':d.stale?'行情过期':d.trend??'—'}</span>
    <small>{last&&!d?.stale?pointLabel(last.kind)+(last.state==='pending'?' 待确认':' 候选'):'—'}</small>
   </button>
  })}</div>
  {selected&&<small>{active} · {zone?selected.close>zone.high?'中枢上方':selected.close<zone.low?'中枢下方':'中枢内':'暂无中枢'} · {new Date(selected.as_of*1000).toLocaleString('zh-CN',{timeZone:chart.symbol.startsWith('US.')?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false})}</small>}
 </div>
}

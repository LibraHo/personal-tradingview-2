import {workspaceView} from './workspaceModel';
import {useState} from 'react';
import {periodNames,type PlanPeriod} from './tradeBookClient';
import type {DrawingStyle} from './drawingTools';
import './drawing-periods.css';

const choices=Object.keys(periodNames) as PlanPeriod[];
export type Scope=Pick<DrawingStyle,'timeframeScope'|'periods'>;
export function DrawingPeriods({period,value,onChange,name}:{period:string;value:Scope;name:string;onChange:(scope:Scope)=>void}){
 const current=period as PlanPeriod;
 const active=value.timeframeScope==='all'?choices:value.periods?.length?value.periods:[current];
 const [draft,setDraft]=useState<string[]|null>(null);
 const label=active.length===choices.length?'所有周期':active.length===1?'仅 '+periodNames[active[0] as PlanPeriod]:active.length+' 个周期';
 return <div className="period-picker">
  <button type="button" aria-label={name+' 周期显示'} aria-expanded={!!draft} title={active.join(' / ')}
   onClick={()=>setDraft(draft?null:[...active])}>{label} ▾</button>
  {draft&&<div className="period-choose" role="group" aria-label="选择显示周期">
   <div><button type="button" onClick={()=>setDraft([current])}>仅当前周期</button>
   <button type="button" onClick={()=>setDraft([...choices])}>全选</button>
   <button type="button" onClick={()=>setDraft([])}>清空选择</button></div>
   <div className="period-grid">{choices.map(p=><button type="button" key={p} aria-pressed={draft.includes(p)}
    onClick={()=>setDraft(draft.includes(p)?draft.filter(v=>v!==p):[...draft,p])}>{periodNames[p]}</button>)}</div>
   {!draft.includes(current)&&draft.length>0&&<small>应用后当前周期将不显示这条画线。</small>}
   <div><button type="button" onClick={()=>setDraft(null)}>取消</button>
   <button type="button" disabled={!draft.length} onClick={()=>{
     const {all,periods}=workspaceView<{all:boolean;periods:string[]}>('market_v2',{op:'periods',catalog:choices,selected:draft});
     onChange({timeframeScope:all?'all':'current',periods:all||draft.length===1&&draft[0]===current?undefined:periods});
     setDraft(null);
   }}>应用 · {draft.length}</button></div>
  </div>}
 </div>
}

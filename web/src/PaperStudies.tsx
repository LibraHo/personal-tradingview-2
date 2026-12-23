import {useMemo,useState,type ReactNode} from 'react';
import {indicatorPane,type Indicator} from './indicators';
import {indicatorDefaults,indicatorLabels} from './IndicatorParameters';
import {tdxAvailable,tdxCatalog} from './tdxIndicators';
import {searchIndicators} from './indicatorSearch';
import {movePane} from './movePane';

type Pane='main'|'separate';
export type PaperPlots={
 indicators:Indicator[];
 onLines:(id:string,hiddenLines:string[])=>void;
 onIndicatorParams:(id:string,params:string)=>void;
 onIndicatorToggle:(id:string,visible:boolean)=>void;
 onPaneMove:(ids:string[],from:string,to:string)=>void;
};
type Props={scope:string;symbol:string;period:string;defaults:Indicator[];names:string[];children:(plots:PaperPlots)=>ReactNode};
const remote=new Set(['CHANLUN','PYTHON','CAPITAL_FLOW','CLASSIFIED_VWAP','ORB5','DEPTH']);
function load(key:string):Indicator[]|null{
 try{
  const saved=JSON.parse(localStorage.getItem(key)??'null');
  if(Array.isArray(saved)&&saved.every(i=>i&&typeof i.name==='string'&&typeof i.params==='string'&&typeof i.id==='string'))return saved;
 }catch{/* Keep chart controls available when site storage is disabled. */}
 return null;
}

export default function PaperStudies({scope,symbol,period,defaults,names,children}:Props){
 const key='nas-market:paper:indicators:v1:'+scope;
 const [local,setLocal]=useState(()=>load(key));
 const [pane,select]=useState<Pane>(),[search,filter]=useState(''),[warning,warn]=useState('');
 const original=useMemo(()=>defaults.map(i=>({...i,charts:undefined})),[defaults]);
 const source=local??original;
 const available=useMemo(()=>new Set([...names,...source.map(i=>i.name)].filter(name=>
  !remote.has(name)&&(!tdxCatalog[name]?.period||tdxCatalog[name].period===period)&&tdxAvailable(name,symbol)
 )),[names,source,period,symbol]);
 const indicators=useMemo(()=>source.filter(i=>available.has(i.name)&&(!i.periods||i.periods.includes(period))),[source,available,period]);
 function save(items:Indicator[]|null){
  setLocal(items);
  try{if(items)localStorage.setItem(key,JSON.stringify(items));else localStorage.removeItem(key);warn('')}
  catch{warn('指标设置仅当前页面有效')}
 }
 function patch(id:string,change:Partial<Indicator>){
  save(source.map(i=>i.id===id?{...i,...change}:i));
 }
 function toggle(name:string,where:Pane){
  const existing=source.find(i=>i.name===name);
  if(existing){
   const enabled=indicators.includes(existing)&&existing.visible&&indicatorPane(existing)===where;
   patch(existing.id,{visible:!enabled,pane:where,periods:undefined});return;
  }
  save([...source,{id:'paper-'+name,name,visible:true,pane:where,params:JSON.stringify(indicatorDefaults[name]??{})}]);
 }
 const results=useMemo(()=>{
  if(!pane)return [];
  const list=[...available].filter(name=>indicatorPane({name,pane})===pane);
  return searchIndicators(list,indicatorLabels,search);
 },[pane,available,search]);
 return <>
  <div className="paper-studies">
   {(['main','separate'] as const).map(where=><button key={where} aria-expanded={pane===where} onClick={()=>{select(pane===where?undefined:where);filter('')}}>
    {where==='main'?'主图指标':'副图指标'} · {indicators.filter(i=>i.visible&&indicatorPane(i)===where).length}
   </button>)}
   {pane&&<div className="paper-study-picker">
    <input aria-label="查找模拟指标" type="search" placeholder="指标名称或简称" value={search} onChange={e=>filter(e.target.value)}/>
    <div>{results.map(name=>{
     const current=indicators.find(i=>i.name===name);
     return <label key={name}><input type="checkbox" aria-label={name} checked={!!current?.visible&&indicatorPane(current)===pane}
      onChange={()=>toggle(name,pane)}/>{current?.title||indicatorLabels[name]||name}</label>
    })}{!results.length&&<small>当前周期没有匹配的指标</small>}</div>
    <button onClick={()=>save(null)}>恢复看盘设置</button> <button onClick={()=>select(undefined)}>完成</button>
   </div>}
   {warning&&<small>{warning}</small>}
  </div>
  {children({indicators,onIndicatorParams:(id,params)=>patch(id,{params}),onLines:(id,hiddenLines)=>patch(id,{hiddenLines}),onIndicatorToggle:(id,visible)=>patch(id,{visible}),
   onPaneMove:(ids,from,to)=>save(movePane(source,ids,from,to))})}
 </>
}

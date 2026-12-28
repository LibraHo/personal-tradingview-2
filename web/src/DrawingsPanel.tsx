import {Layers} from 'lucide-react';
import {DrawingGroupBar} from './DrawingGroupBar';
import type {GroupProps} from './drawingGroups';
import {useEffect,useRef,useState} from 'react';
import {measureNames,measureLabel,type MeasureDrawing,drawingStyle,fibPrices,DEFAULT_FIB_LEVELS,type FibDrawing,type HorizontalDrawing,type TrendDrawing,type DrawingStyle,type DrawingKind,type DrawingSelection} from './drawingTools';
import {patternSegmentName} from './patternTools';
import {DrawingPeriods} from './DrawingPeriods';
import {channelOffset,drawingName,zoneKind,noteId,textNote} from './drawingNames';
const names={horizontal:'水平线',trend:'趋势线',fib:'斐波那契',measure:'测量线'};
function Choices({label,options,value,change}:{label:string;options:string[][];value:string;change:(value:string)=>void}){
 return <div role="group" aria-label={label} className="line-options">
  <span>{label.includes('线宽')?'线宽':label.includes('线型')?'线型':'延长'}</span>
  {options.map(([key,text])=><button type="button" key={key} aria-pressed={key===value} onClick={()=>change(key)}>{text}</button>)}
 </div>;
}
function StyleControls({value,kind,index,onChange}:{value:DrawingStyle;kind:DrawingKind;index:number;onChange:(style:DrawingStyle)=>void}){
 const style=drawingStyle(value,kind),name=names[kind];
 return <><div className="drawing-style-fields"><label>{kind==='fib'?'整组默认颜色':'颜色'}<input type="color" aria-label={`${name}颜色 ${index+1}`} value={style.color} onChange={e=>onChange({color:e.target.value})}/></label><Choices label={name+'线宽 '+(index+1)} options={[1,2,3,4].map(n=>[String(n),n+' px'])} value={String(style.lineWidth)} change={v=>onChange({lineWidth:Number(v) as 1|2|3|4})}/>
 <Choices label={name+'线型 '+(index+1)} options={[['0','实线'],['2','虚线'],['1','点线']]} value={String(style.lineStyle)} change={v=>onChange({lineStyle:Number(v) as 0|1|2})}/></div></>;
}
function FibLevelColors({fib,index,onChange}:{fib:FibDrawing;index:number;onChange:(value:Partial<FibDrawing>)=>void}){
 const [newRatio,setNewRatio]=useState('1.618'),levels=fib.levels||DEFAULT_FIB_LEVELS;
 const toggle=(ratio:number)=>onChange({levels:levels.includes(ratio)?levels.filter(v=>v!==ratio):[...levels,ratio].sort((a,b)=>a-b)});
 const ratio=Number(newRatio),valid=newRatio.trim()!==''&&Number.isFinite(ratio)&&ratio>=0&&ratio<=4.236&&!levels.includes(ratio);
 return <div className="fib-level-colors"><strong>延展位（1.618 = 161.8%）</strong><div className="fib-extension-presets">{[1.272,1.414,1.618,2,2.618,4.236].map(r=><button key={r} aria-label={`斐波那契 ${index+1} 延展 ${r}`} aria-pressed={levels.includes(r)} onClick={()=>toggle(r)}>{r}</button>)}</div><div className="fib-custom-ratio"><input type="number" aria-label={`斐波那契 ${index+1} 自定义比例`} min="0" max="4.236" step="0.001" value={newRatio} onChange={e=>setNewRatio(e.target.value)}/><button disabled={!valid} onClick={()=>toggle(ratio)}>添加比例</button></div><strong>每条比例线的颜色</strong>{fibPrices(fib).map(level=>{const key=String(level.ratio),ratio=`${Number((level.ratio*100).toFixed(3))}%`,custom=Boolean(fib.levelColors?.[key]);return <div className="fib-level-row" key={key}><label><span>{ratio}</span><input type="color" aria-label={`斐波那契 ${index+1} ${ratio} 颜色`} value={level.color} onChange={e=>onChange({levelColors:{...fib.levelColors,[key]:e.target.value}})}/></label><span>{level.price.toFixed(2)}</span><button disabled={!custom} aria-label={`斐波那契 ${index+1} ${ratio} 跟随整组`} onClick={()=>{const colors={...fib.levelColors};delete colors[key];onChange({levelColors:colors})}}>{custom?'恢复整组色':'跟随整组'}</button><button aria-label={`斐波那契 ${index+1} 删除比例 ${ratio}`} onClick={()=>toggle(level.ratio)}>×</button></div>})}</div>;
}
export default function DrawingsPanel({onWatch,groupView:view,onGroup,onClear,period,horizontal,trends,fibos,measures,onMeasures,barTimes,formatTime,onHorizontal,onTrends,onFibos,hidden,onHidden,selected,onSelect,editorRequest}:GroupProps&{onWatch?:()=>void;onClear:()=>void;period:string;horizontal:HorizontalDrawing[];trends:TrendDrawing[];fibos:FibDrawing[];measures:MeasureDrawing[];onMeasures:(v:MeasureDrawing[])=>void;barTimes:number[];formatTime:(time:number)=>string;onHorizontal:(v:HorizontalDrawing[])=>void;onTrends:(v:TrendDrawing[])=>void;onFibos:(v:FibDrawing[])=>void;hidden:boolean;onHidden:(hidden:boolean)=>void;selected:DrawingSelection|null;onSelect:(value:DrawingSelection|null)=>void;editorRequest:number}){
 const [open,setOpen]=useState(false),[expanded,setExpanded]=useState<string|null>(null);
 const row=(kind:DrawingKind,id:string,index:number,item:DrawingStyle,detail:string,label=names[kind])=>{
   const m=view.folders.length?view.member(kind,id):[kind+id,""];
   return [{kind,id,hidden:item.visible===false,key:m?.[0]||kind+id,group:m?.[1]||'',title:drawingName(id)??label+' '+(index+1),detail,color:drawingStyle(item,kind).color}];
 };
 const rows=open?[
  ...horizontal.flatMap((v,i)=>row('horizontal',v.id,i,v,v.price.toFixed(2))),
  ...trends.flatMap((v,i)=>row('trend',v.id,i,v,v.points.slice(0,textNote(v.id)?1:2).map(p=>p.price.toFixed(2)).join(' → '),patternSegmentName(v.id))),
  ...measures.flatMap((v,i)=>row('measure',v.id,i,v,measureLabel(v,barTimes,formatTime),measureNames[v.axis])),
  ...fibos.flatMap((v,i)=>row('fib',v.id||'fib-'+i,i,v,v.points.map(p=>p.price.toFixed(2)).join(' → ')))
 ]:[];
 const manager=useRef<HTMLDetailsElement>(null);
 useEffect(()=>{
  if(!open)return;
  function outside(e:PointerEvent){
   if(manager.current&&!manager.current.contains(e.target as Node))setOpen(false);
  }
  function escape(e:KeyboardEvent){
   if(e.key==='Escape'&&!e.defaultPrevented){
    setOpen(false);
    manager.current?.querySelector('summary')?.focus();
   }
  }
  document.addEventListener('pointerdown',outside);
  document.addEventListener('keydown',escape);
  return ()=>{
   document.removeEventListener('pointerdown',outside);
   document.removeEventListener('keydown',escape);
  };
 },[open]);
 const lastEditorRequest=useRef(editorRequest);
 useEffect(()=>{const requested=editorRequest!==lastEditorRequest.current;lastEditorRequest.current=editorRequest;if(requested&&selected){setExpanded(selected.id);setOpen(true)}},[selected?.id,editorRequest]);
 const positive=(v:string)=>Number.isFinite(Number(v))&&Number(v)>0;
 const active=rows.find(r=>r.id===expanded&&r.kind===selected?.kind&&r.id===selected.id);
 const visible=(kind:DrawingKind,id:string)=>active?.id===id&&active.kind===kind;
 const heading=(kind:DrawingKind,id:string,index:number,value:DrawingStyle,patch:(style:DrawingStyle)=>void,name=names[kind])=><div className="drawing-object-head"><DrawingPeriods name={drawingName(id)??name+' '+(index+1)} value={value} period={period} onChange={patch}/><button aria-label={`${value.visible===false?'显示':'隐藏'}${name} ${index+1}`} onClick={()=>patch({visible:value.visible===false})}>{value.visible===false?'显示':'隐藏'}</button></div>;
 function remove({kind,id}:DrawingSelection){
   if(kind==='horizontal')onHorizontal(horizontal.filter(v=>v.id!==id));
   if(kind==='trend')onTrends(trends.filter(v=>v.id!==id));
   if(kind==='measure')onMeasures(measures.filter(v=>v.id!==id));
   if(kind==='fib')onFibos(fibos.filter((v,i)=>(v.id||'fib-'+i)!==id));
   if(selected?.kind===kind&&selected.id===id){setExpanded(null);onSelect(null)}
 }
 const editor=active?<>
  {onWatch&&<button type="button" onClick={()=>{setOpen(false);onWatch()}}>设置画线提醒</button>}
  {horizontal.map((line,i)=>{if(!visible('horizontal',line.id))return null;const patch=(style:Partial<HorizontalDrawing>)=>onHorizontal(horizontal.map(v=>v.id===line.id?{...v,...style}:v));return <section className={`drawing-object ${selected?.id===line.id?'is-selected':''} ${line.visible===false?'is-hidden':''}`} data-drawing-id={line.id} key={line.id}>
   {heading('horizontal',line.id,i,line,patch)}

   {expanded===line.id&&<div className="drawing-object-editor"><StyleControls value={line} kind="horizontal" index={i} onChange={patch}/><label>价格<input aria-label={'水平线价格 '+(i+1)} type="number" step="0.01" value={line.price} onChange={e=>positive(e.target.value)&&patch({price:Number(e.target.value)})}/></label></div>}
  </section>})}
  {trends.map((line,i)=>{if(!visible('trend',line.id))return null;const patch=(style:Partial<TrendDrawing>)=>onTrends(trends.map(v=>v.id===line.id?{...v,...style}:v));return <section className={`drawing-object ${selected?.id===line.id?'is-selected':''} ${line.visible===false?'is-hidden':''}`} data-drawing-id={line.id} key={line.id}>
   {heading('trend',line.id,i,line,patch,patternSegmentName(line.id))}

   {expanded===line.id&&<div className="drawing-object-editor"><StyleControls value={line} kind="trend" index={i} onChange={patch}/>{textNote(line.id)&&<button type="button" onClick={()=>{
     const text=window.prompt('修改文字标注（最多 60 字节）',textNote(line.id));
     if(!text?.trim())return;
     const id=noteId(line.id,text);
     if(!id){window.alert('标注过长，请缩短后重试');return}
     patch({id});setExpanded(id);onSelect({kind:'trend',id});
   }}>编辑文字</button>}
   {!textNote(line.id)&&!channelOffset(line.id)&&!zoneKind(line.id)&&<Choices label={'趋势线 '+(i+1)+' 延长'} options={[['none','仅线段'],['right','向右延长'],['left','向左延长'],['both','双向延长']]} value={line.extend||'none'} change={v=>patch({extend:v as TrendDrawing['extend']})}/>}{line.points.slice(0,textNote(line.id)?1:2).map((p,k)=><label key={k}>{k?'终点价':'起点价'}<input type="number" step="0.01" aria-label={`趋势线 ${i+1} ${k?'终点价':'起点价'}`} value={p.price} onChange={e=>positive(e.target.value)&&patch({points:line.points.map((q,n)=>n===k?{...q,price:Number(e.target.value)}:q)})}/></label>)}</div>}
  </section>})}
  {measures.map((line,i)=>{if(!visible('measure',line.id))return null;
   const patch=(style:DrawingStyle)=>onMeasures(measures.map(v=>v.id===line.id?{...v,...style}:v));
   return <section className={`drawing-object ${selected?.id===line.id?'is-selected':''} ${line.visible===false?'is-hidden':''}`} data-drawing-id={line.id} key={line.id}>
    {heading('measure',line.id,i,line,patch,measureNames[line.axis])}


   {expanded===line.id&&<div className="drawing-object-editor"><StyleControls value={line} kind="measure" index={i} onChange={patch}/></div>}
   </section>;
  })}
  {fibos.map((fib,i)=>{const id=fib.id||'fib-'+i;if(!visible('fib',id))return null;const patch=(style:Partial<FibDrawing>)=>onFibos(fibos.map(v=>v.id===fib.id?{...v,...style}:v));return <section className={`drawing-object fib-object ${selected?.id===id?'is-selected':''} ${fib.visible===false?'is-hidden':''}`} data-drawing-id={id} key={id}>
   {heading('fib',id,i,fib,patch)}

   {expanded===id&&<div className="drawing-object-editor"><StyleControls value={fib} kind="fib" index={i} onChange={patch}/>{fib.points.map((p,k)=><label key={k}>{k?'终点价':'起点价'}<input aria-label={`斐波那契 ${i+1} ${k?'终点价':'起点价'}`} type="number" step="0.01" value={p.price} onChange={e=>positive(e.target.value)&&patch({points:fib.points.map((q,n)=>n===k?{...q,price:Number(e.target.value)}:q)})}/></label>)}<button onClick={()=>patch({points:[...fib.points].reverse()})}>反转锚点</button><FibLevelColors fib={fib} index={i} onChange={patch}/></div>}
  </section>})}
 </>:null;
 return <details ref={manager} className="drawing-manager" open={open} onToggle={e=>setOpen(e.currentTarget.open)}><summary title="画线管理" aria-label="画线管理"><Layers/><span>画线管理</span> <small>{horizontal.length+trends.length+fibos.length+measures.length}</small></summary><div className="drawing-list" role="region" aria-label="画线对象列表">
  {open&&<DrawingGroupBar key={view.symbol+':'+period} groupView={view} onGroup={onGroup}
    rows={rows} remove={remove} active={active?.key??null} editor={editor} hidden={hidden}
    onHidden={onHidden} onClear={()=>{setExpanded(null);onClear()}} close={()=>setOpen(false)}
    inspect={({kind,id})=>{
      if(visible(kind,id)){setExpanded(null);onSelect(null)}
      else{setExpanded(id);onSelect({kind,id})}
    }}/>}
 </div></details>;
}

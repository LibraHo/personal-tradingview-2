import {Layers,X} from 'lucide-react';
import {DrawingGroupBar} from './DrawingGroupBar';
import type {GroupProps} from './drawingGroups';
import {useEffect,useRef,useState} from 'react';
import {measureNames,measureLabel,type MeasureDrawing,drawingStyle,fibPrices,DEFAULT_FIB_LEVELS,type FibDrawing,type HorizontalDrawing,type TrendDrawing,type DrawingStyle,type DrawingKind,type DrawingSelection} from './drawingTools';
import {patternSegmentName} from './patternTools';
import {DrawingPeriods} from './DrawingPeriods';
import {channelOffset,drawingName,zoneKind,noteId,textNote} from './drawingNames';
const names={horizontal:'水平线',trend:'趋势线',fib:'斐波那契',measure:'测量线'};
function StyleControls({value,kind,index,onChange}:{value:DrawingStyle;kind:DrawingKind;index:number;onChange:(style:DrawingStyle)=>void}){
 const style=drawingStyle(value,kind),name=names[kind];
 return <><div className="drawing-style-fields"><label>{kind==='fib'?'整组默认颜色':'颜色'}<input type="color" aria-label={`${name}颜色 ${index+1}`} value={style.color} onChange={e=>onChange({color:e.target.value})}/></label><label>粗细<select aria-label={`${name}线宽 ${index+1}`} value={style.lineWidth} onChange={e=>onChange({lineWidth:Number(e.target.value) as 1|2|3|4})}>{[1,2,3,4].map(n=><option value={n} key={n}>{n} px</option>)}</select></label><label>线型<select aria-label={`${name}线型 ${index+1}`} value={style.lineStyle} onChange={e=>onChange({lineStyle:Number(e.target.value) as 0|1|2})}><option value={0}>实线</option><option value={2}>虚线</option><option value={1}>点线</option></select></label></div></>;
}
function FibLevelColors({fib,index,onChange}:{fib:FibDrawing;index:number;onChange:(value:Partial<FibDrawing>)=>void}){
 const [newRatio,setNewRatio]=useState('1.618'),levels=fib.levels||DEFAULT_FIB_LEVELS;
 const toggle=(ratio:number)=>onChange({levels:levels.includes(ratio)?levels.filter(v=>v!==ratio):[...levels,ratio].sort((a,b)=>a-b)});
 const ratio=Number(newRatio),valid=newRatio.trim()!==''&&Number.isFinite(ratio)&&ratio>=0&&ratio<=4.236&&!levels.includes(ratio);
 return <div className="fib-level-colors"><strong>延展位（1.618 = 161.8%）</strong><div className="fib-extension-presets">{[1.272,1.414,1.618,2,2.618,4.236].map(r=><button key={r} aria-label={`斐波那契 ${index+1} 延展 ${r}`} aria-pressed={levels.includes(r)} onClick={()=>toggle(r)}>{r}</button>)}</div><div className="fib-custom-ratio"><input type="number" aria-label={`斐波那契 ${index+1} 自定义比例`} min="0" max="4.236" step="0.001" value={newRatio} onChange={e=>setNewRatio(e.target.value)}/><button disabled={!valid} onClick={()=>toggle(ratio)}>添加比例</button></div><strong>每条比例线的颜色</strong>{fibPrices(fib).map(level=>{const key=String(level.ratio),ratio=`${Number((level.ratio*100).toFixed(3))}%`,custom=Boolean(fib.levelColors?.[key]);return <div className="fib-level-row" key={key}><label><span>{ratio}</span><input type="color" aria-label={`斐波那契 ${index+1} ${ratio} 颜色`} value={level.color} onChange={e=>onChange({levelColors:{...fib.levelColors,[key]:e.target.value}})}/></label><span>{level.price.toFixed(2)}</span><button disabled={!custom} aria-label={`斐波那契 ${index+1} ${ratio} 跟随整组`} onClick={()=>{const colors={...fib.levelColors};delete colors[key];onChange({levelColors:colors})}}>{custom?'恢复整组色':'跟随整组'}</button><button aria-label={`斐波那契 ${index+1} 删除比例 ${ratio}`} onClick={()=>toggle(level.ratio)}>×</button></div>})}</div>;
}
export default function DrawingsPanel({groupView:view,onGroup,onClear,period,horizontal,trends,fibos,measures,onMeasures,barTimes,formatTime,onHorizontal,onTrends,onFibos,hidden,onHidden,selected,onSelect,editorRequest}:GroupProps&{onClear:()=>void;period:string;horizontal:HorizontalDrawing[];trends:TrendDrawing[];fibos:FibDrawing[];measures:MeasureDrawing[];onMeasures:(v:MeasureDrawing[])=>void;barTimes:number[];formatTime:(time:number)=>string;onHorizontal:(v:HorizontalDrawing[])=>void;onTrends:(v:TrendDrawing[])=>void;onFibos:(v:FibDrawing[])=>void;hidden:boolean;onHidden:(hidden:boolean)=>void;selected:DrawingSelection|null;onSelect:(value:DrawingSelection|null)=>void;editorRequest:number}){
 const [open,setOpen]=useState(false),[expanded,setExpanded]=useState<string|null>(null);
 const [folder,setFolder]=useState('*');
 const filter=folder&&folder!=='*'&&!view.folders.some(f=>f.id===folder)?'*':folder;
 const visible=(kind:DrawingKind,id:string)=>filter==='*'||(view.member(kind,id)?.[1]??'')===filter;
 const count=horizontal.filter(v=>visible('horizontal',v.id)).length+trends.filter(v=>visible('trend',v.id)).length+
   measures.filter(v=>visible('measure',v.id)).length+fibos.filter((v,i)=>visible('fib',v.id||'fib-'+i)).length;
 const [organizing,organize]=useState(true);
 const row=(kind:DrawingKind,id:string,index:number,item:DrawingStyle,detail:string,label=names[kind])=>{
   const m=view.folders.length?view.member(kind,id):[kind+id,""];
   return m?[{key:m[0],group:m[1],title:drawingName(id)??label+' '+(index+1),detail,color:drawingStyle(item,kind).color}]:[];
 };
 const rows=open&&organizing?[
  ...horizontal.flatMap((v,i)=>row('horizontal',v.id,i,v,v.price.toFixed(2))),
  ...trends.flatMap((v,i)=>row('trend',v.id,i,v,v.points.slice(0,textNote(v.id)?1:2).map(p=>p.price.toFixed(2)).join(' → '),patternSegmentName(v.id))),
  ...measures.flatMap((v,i)=>row('measure',v.id,i,v,measureLabel(v,barTimes,formatTime),measureNames[v.axis])),
  ...fibos.flatMap((v,i)=>row('fib',v.id||'fib-'+i,i,v,v.points.map(p=>p.price.toFixed(2)).join(' → ')))
 ]:[];
 const lastEditorRequest=useRef(editorRequest);
 useEffect(()=>{const requested=editorRequest!==lastEditorRequest.current;lastEditorRequest.current=editorRequest;if(selected){setExpanded(selected.id);if(requested){organize(false);setOpen(true);setFolder('*')}}},[selected?.id,editorRequest]);
 const positive=(v:string)=>Number.isFinite(Number(v))&&Number(v)>0;
 const heading=(kind:DrawingKind,id:string,index:number,value:DrawingStyle,patch:(style:DrawingStyle)=>void,remove:()=>void,name=names[kind])=><div className="drawing-object-head"><div className="drawing-line-title"><span className="drawing-swatch" style={{borderTopColor:drawingStyle(value,kind).color}}/><button className="drawing-object-name" aria-label={`选择${name} ${index+1}`} onClick={()=>{onSelect({kind,id});setExpanded(id)}}>{drawingName(id)??((/(?:^|@)ai-[a-f0-9]{20}$/.test(id)?'AI · ':'')+name+' '+(index+1))}</button></div>
   <DrawingPeriods name={drawingName(id)??name+' '+(index+1)} value={value} period={period} onChange={patch}/><button aria-label={`${value.visible===false?'显示':'隐藏'}${name} ${index+1}`} onClick={()=>patch({visible:value.visible===false})}>{value.visible===false?'显示':'隐藏'}</button><button aria-expanded={expanded===id} aria-label={`编辑${name} ${index+1} 样式`} onClick={()=>{setExpanded(expanded===id?null:id);if(expanded!==id)onSelect({kind,id})}}>样式</button><button className="drawing-delete" aria-label={`删除${name} ${index+1}`} onClick={()=>{remove();if(selected?.id===id)onSelect(null)}}>删除</button></div>;
 return <details className="drawing-manager" open={open} onToggle={e=>{setOpen(e.currentTarget.open);if(!e.currentTarget.open)organize(true)}}><summary title="画线管理" aria-label="画线管理"><Layers/><span>画线管理</span> <small>{horizontal.length+trends.length+fibos.length+measures.length}</small></summary><div className="drawing-list" role="region" aria-label="画线对象列表">
  <div className="drawing-list-heading"><strong>当前股票 · 本周期可见画线</strong>{!organizing&&<><button aria-pressed={hidden} onClick={()=>onHidden(!hidden)}>{hidden?'全部显示':'全部隐藏'}</button>{filter==='*'&&<button className="clear-lines" onClick={onClear}>全部删除</button>}</>}<button type="button" aria-label="关闭画线管理" title="收起" className="drawing-dismiss" onClick={()=>setOpen(false)}><X size={15}/></button></div>
  {open&&<DrawingGroupBar key={view.symbol} groupView={view} onGroup={onGroup} filter={filter} select={setFolder} count={count} organizing={organizing} organize={organize} rows={rows}/>}
  {!organizing&&<>
  {hidden&&<p className="drawing-hidden-note">所有画线已暂时隐藏，位置、样式及单个显隐设置均保留。</p>}
  {!horizontal.length&&!trends.length&&!fibos.length&&!measures.length&&<p>选择画线工具，在主图绘制新对象。</p>}
  {horizontal.map((line,i)=>{if(!visible('horizontal',line.id))return null;const patch=(style:Partial<HorizontalDrawing>)=>onHorizontal(horizontal.map(v=>v.id===line.id?{...v,...style}:v));return <section className={`drawing-object ${selected?.id===line.id?'is-selected':''} ${line.visible===false?'is-hidden':''}`} data-drawing-id={line.id} key={line.id}>
   {heading('horizontal',line.id,i,line,patch,()=>onHorizontal(horizontal.filter(v=>v.id!==line.id)))}<small className="drawing-coordinate">价格 {line.price.toFixed(line.price>=1?2:4)}</small>

   {expanded===line.id&&<div className="drawing-object-editor"><StyleControls value={line} kind="horizontal" index={i} onChange={patch}/><label>价格<input aria-label={'水平线价格 '+(i+1)} type="number" step="0.01" value={line.price} onChange={e=>positive(e.target.value)&&patch({price:Number(e.target.value)})}/></label></div>}
  </section>})}
  {trends.map((line,i)=>{if(!visible('trend',line.id))return null;const patch=(style:Partial<TrendDrawing>)=>onTrends(trends.map(v=>v.id===line.id?{...v,...style}:v));return <section className={`drawing-object ${selected?.id===line.id?'is-selected':''} ${line.visible===false?'is-hidden':''}`} data-drawing-id={line.id} key={line.id}>
   {heading('trend',line.id,i,line,patch,()=>onTrends(trends.filter(v=>v.id!==line.id)),patternSegmentName(line.id))}<small className="drawing-coordinate">{line.points.slice(0,textNote(line.id)?1:2).map(p=>p.price.toFixed(2)).join(' → ')}</small>

   {expanded===line.id&&<div className="drawing-object-editor"><StyleControls value={line} kind="trend" index={i} onChange={patch}/>{textNote(line.id)&&<button type="button" onClick={()=>{
     const text=window.prompt('修改文字标注（最多 60 字节）',textNote(line.id));
     if(!text?.trim())return;
     const id=noteId(line.id,text);
     if(!id){window.alert('标注过长，请缩短后重试');return}
     patch({id});setExpanded(id);onSelect({kind:'trend',id});
   }}>编辑文字</button>}
   {!textNote(line.id)&&!channelOffset(line.id)&&!zoneKind(line.id)&&<label>延长<select aria-label={`趋势线 ${i+1} 延长`} value={line.extend||'none'} onChange={e=>patch({extend:e.target.value as TrendDrawing['extend']})}><option value="none">仅线段</option><option value="right">向右延长</option><option value="left">向左延长</option><option value="both">双向延长</option></select></label>}{line.points.slice(0,textNote(line.id)?1:2).map((p,k)=><label key={k}>{k?'终点价':'起点价'}<input type="number" step="0.01" aria-label={`趋势线 ${i+1} ${k?'终点价':'起点价'}`} value={p.price} onChange={e=>positive(e.target.value)&&patch({points:line.points.map((q,n)=>n===k?{...q,price:Number(e.target.value)}:q)})}/></label>)}</div>}
  </section>})}
  {measures.map((line,i)=>{if(!visible('measure',line.id))return null;
   const patch=(style:DrawingStyle)=>onMeasures(measures.map(v=>v.id===line.id?{...v,...style}:v));
   return <section className={`drawing-object ${selected?.id===line.id?'is-selected':''} ${line.visible===false?'is-hidden':''}`} data-drawing-id={line.id} key={line.id}>
    {heading('measure',line.id,i,line,patch,()=>onMeasures(measures.filter(v=>v.id!==line.id)),measureNames[line.axis])}
    <small className="drawing-coordinate">{measureLabel(line,barTimes,formatTime)}</small>

   {expanded===line.id&&<div className="drawing-object-editor"><StyleControls value={line} kind="measure" index={i} onChange={patch}/></div>}
   </section>;
  })}
  {fibos.map((fib,i)=>{const id=fib.id||'fib-'+i;if(!visible('fib',id))return null;const patch=(style:Partial<FibDrawing>)=>onFibos(fibos.map(v=>v.id===fib.id?{...v,...style}:v));return <section className={`drawing-object fib-object ${selected?.id===id?'is-selected':''} ${fib.visible===false?'is-hidden':''}`} data-drawing-id={id} key={id}>
   {heading('fib',id,i,fib,patch,()=>onFibos(fibos.filter(v=>v.id!==fib.id)))}<small className="drawing-coordinate">{fib.points.map(p=>p.price.toFixed(2)).join(' → ')}</small>

   {expanded===id&&<div className="drawing-object-editor"><StyleControls value={fib} kind="fib" index={i} onChange={patch}/>{fib.points.map((p,k)=><label key={k}>{k?'终点价':'起点价'}<input aria-label={`斐波那契 ${i+1} ${k?'终点价':'起点价'}`} type="number" step="0.01" value={p.price} onChange={e=>positive(e.target.value)&&patch({points:fib.points.map((q,n)=>n===k?{...q,price:Number(e.target.value)}:q)})}/></label>)}<button onClick={()=>patch({points:[...fib.points].reverse()})}>反转锚点</button><FibLevelColors fib={fib} index={i} onChange={patch}/></div>}
  </section>})}
 </>}
 </div></details>;
}

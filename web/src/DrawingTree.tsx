import {useEffect,useRef,useState,type ReactNode} from 'react';
import {ChevronDown,ChevronRight,GripVertical,Folder,Inbox,Trash2} from 'lucide-react';
import type {GroupProps} from './drawingGroups';
import type {DrawingSelection} from './drawingTools';

type Row=DrawingSelection & {key:string;group:string;title:string;detail:string;color:string;hidden:boolean};
type Drag={id:number;row:Row;x:number;y:number;frame:number};
export function DrawingTree({rows,onGroup,groupView,actions,active,inspect,editor,remove}:GroupProps&{
 rows:Row[];actions:(id:string)=>ReactNode;active:string|null;inspect:(row:Row)=>void;editor:ReactNode;remove:(row:Row)=>void;
}){
 const [picked,pick]=useState<string|null>(null);
 const [over,hover]=useState<string|null>(null);
 const [closed,collapse]=useState<string[]>(()=>groupView.folders.map(g=>g.id));
 const tree=useRef<HTMLDivElement>(null);
 const drag=useRef<Drag|null>(null);
 const current=rows.find(r=>r.key===picked);
 const destinations=[{id:'',name:'无分组',keys:[]},...groupView.folders];
 function move(row:Row,id:string){
   if(row.group!==id)onGroup({op:'move',key:row.key,target:id});
   collapse(prev=>prev.filter(k=>k!==id));
   pick(null);
 }
 function hit(x:number,y:number){
   const dest=document.elementFromPoint(x,y)?.closest<HTMLElement>('[data-folder]');
   return dest&&tree.current?.contains(dest)?dest.dataset.folder!:null;
 }
 function scroll(){
   const d=drag.current,el=tree.current;
   if(!d||!el)return;
   const box=el.getBoundingClientRect();
   if(d.y<box.top+32)el.scrollTop-=7;
   else if(d.y>box.bottom-32)el.scrollTop+=7;
   hover(hit(d.x,d.y));
   d.frame=requestAnimationFrame(scroll);
 }
 function cancel(){
   if(drag.current)cancelAnimationFrame(drag.current.frame);
   drag.current=null;hover(null);pick(null);
 }
 useEffect(()=>()=>{if(drag.current)cancelAnimationFrame(drag.current.frame)},[]);
 const activeGroup=rows.find(r=>r.key===active)?.group;
 useEffect(()=>{
   if(activeGroup===undefined)return;
   collapse(prev=>prev.filter(k=>k!==activeGroup));
   const frame=requestAnimationFrame(()=>tree.current?.querySelector('.tree-name[aria-expanded=true]')?.scrollIntoView({block:'nearest'}));
   return ()=>cancelAnimationFrame(frame);
 },[active,activeGroup]);
 return <>
  {!current&&!!groupView.folders.length&&<small className="tree-hint">点线名编辑，拖动左侧手柄或点手柄再选组。</small>}
  {current&&<div className="move-hint" role="status"><span>点目标组移动「{current.title}」</span><button onClick={cancel}>取消</button></div>}
  <div className="line-tree" ref={tree} onKeyDown={e=>{if(e.key==='Escape'&&current){e.stopPropagation();cancel()}}}>
   {destinations.map(({id,name,keys})=>{
    const items=rows.filter(r=>r.group===id),folded=closed.includes(id);
    return <div key={id} data-folder={id} className={over===id?'drop-active':''}>
     <div className="tree-heading"><button type="button" className="tree-folder" aria-expanded={!folded} onClick={()=>{
       if(current)move(current,id);
       else collapse(folded?closed.filter(k=>k!==id):[...closed,id]);
     }}>
      {folded?<ChevronRight size={14}/>:<ChevronDown size={14}/>}{id?<Folder size={16}/>:<Inbox size={16}/>}
      <span>{name}</span><small>{current&&current.group!==id?'移入':keys.length>items.length?items.length+' / '+keys.length:items.length}</small>
     </button>{id&&!folded&&!current&&actions(id)}</div>
     {!folded&&!items.length&&<small className="empty-group">{keys.length?'该组画线在其他周期':'可拖入画线'}</small>}
     {!folded&&items.map(row=><div key={row.key}>
      <div className="tree-line">
      <button type="button" className="line-grip" aria-label={'移动 '+row.title} title="拖动换组，或点此处再点目标组" aria-pressed={current?.key===row.key}
       onPointerDown={e=>{
        if(!e.isPrimary||e.button!==0||drag.current)return;
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current={id:e.pointerId,row,x:e.clientX,y:e.clientY,frame:0};
       }}
       onPointerMove={e=>{
        const d=drag.current;
        if(!d||d.id!==e.pointerId)return;
        if(!d.frame&&Math.hypot(e.clientX-d.x,e.clientY-d.y)<6)return;
        d.x=e.clientX;d.y=e.clientY;
        if(!d.frame)scroll();
       }}
       onPointerUp={e=>{
        const d=drag.current;
        if(!d||d.id!==e.pointerId)return;
        const dest=hit(e.clientX,e.clientY);
        cancel();
        if(!d.frame)pick(current?.key===row.key?null:row.key);
        else if(dest!==null&&rows.some(r=>r.key===d.row.key))move(d.row,dest);
       }}
       onLostPointerCapture={()=>{if(drag.current)cancel()}}
       onClick={e=>{if(e.detail===0)pick(current?.key===row.key?null:row.key)}}><GripVertical size={17}/></button>
      <button type="button" className="tree-name" aria-expanded={active===row.key} onClick={()=>{cancel();inspect(row)}}>
       <i style={{background:row.color}}/><span>{row.title}{row.hidden?' · 已隐藏':''}</span><small>{row.detail}</small>
       {active===row.key?<ChevronDown size={14}/>:<ChevronRight size={14}/>}
      </button>
      <button type="button" title="删除这条画线" aria-label={'删除画线 '+row.title} className="line-remove"
        onClick={()=>{cancel();remove(row)}}><Trash2 size={15}/></button>
      </div>
      {active===row.key&&editor}
     </div>)}
    </div>
   })}
  </div>
 </>;
}

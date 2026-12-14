import {useEffect,useRef,useState} from 'react';
import {ChevronDown,ChevronRight,GripVertical,Folder,Inbox,List} from 'lucide-react';
import type {GroupProps} from './drawingGroups';

type Row={key:string;group:string;title:string;detail:string;color:string};
type Drag={id:number;row:Row;x:number;y:number;frame:number};
export function DrawingTree({rows,onGroup,groupView,inspect}:GroupProps&{rows:Row[];inspect:(id:string)=>void}){
 const [picked,pick]=useState<Row|null>(null);
 const [over,hover]=useState<string|null>(null);
 const [closed,collapse]=useState<string[]>([]);
 const tree=useRef<HTMLDivElement>(null);
 const drag=useRef<Drag|null>(null);
 const touch=useRef<{x:number;y:number}|null>(null);
 const current=rows.find(r=>r.key===picked?.key);
 const destinations=[{id:'',name:'未分组'},...groupView.folders];
 function move(row:Row,id:string){
   if(row.group!==id)onGroup({op:'move',key:row.key,target:id});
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
 return <>
  <small role="status">{current?'移动「'+current.title+'」 · 选择目标组，移出请选未分组':groupView.folders.length?'拖动左侧手柄到目标组，或点画线再点组名。':'先新建一个组，再移入画线。'}</small>
  <div className="line-tree" ref={tree} onKeyDown={e=>{if(e.key==='Escape')cancel()}}>
   {destinations.map(({id,name})=>{
    const items=rows.filter(r=>r.group===id),folded=closed.includes(id);
    return <div key={id} data-folder={id} className={over===id?'drop-active':''}>
     <div className="tree-heading"><button type="button" className="tree-folder" aria-expanded={!folded} onClick={()=>{
       if(current)move(current,id);
       else collapse(folded?closed.filter(k=>k!==id):[...closed,id]);
     }}>
      {folded?<ChevronRight size={14}/>:<ChevronDown size={14}/>}{id?<Folder size={16}/>:<Inbox size={16}/>}
      <span>{name}</span><small>{current&&current.group!==id?'移入':items.length}</small>
     </button><button className="tree-inspect" type="button" aria-label={"查看 "+name+" 画线列表"} title="查看画线与分组操作" onClick={()=>inspect(id)}><List size={16}/></button></div>
     {!folded&&items.map(row=><div className="tree-line" key={row.key}>
      <button type="button" className="line-grip" aria-label={'移动 '+row.title}
       onPointerDown={e=>{
        if(!e.isPrimary||e.button!==0||drag.current)return;
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current={id:e.pointerId,row,x:e.clientX,y:e.clientY,frame:0};
        pick(row);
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
        e.currentTarget.releasePointerCapture(e.pointerId);
        const dest=hit(e.clientX,e.clientY);
        cancel();
        if(!d.frame)pick(row);
        else if(dest!==null&&rows.some(r=>r.key===d.row.key))move(d.row,dest);
       }}
       onLostPointerCapture={()=>{if(drag.current)cancel()}}
       onClick={e=>{if(e.detail===0)pick(row)}}><GripVertical size={18}/></button>
      <button type="button" className="tree-name" aria-pressed={current?.key===row.key} onPointerDown={e=>{touch.current=e.pointerType==='touch'?{x:e.clientX,y:e.clientY}:null}}
       onPointerUp={e=>{
        const start=touch.current;
        if(start&&Math.hypot(e.clientX-start.x,e.clientY-start.y)<8)pick(current?.key===row.key?null:row);
       }}
       onClick={e=>{if(!touch.current||!e.detail)pick(current?.key===row.key?null:row)}}>
       <i style={{background:row.color}}/><span>{row.title}</span><small>{row.detail}</small>
      </button>
     </div>)}
    </div>
   })}
  </div>
 </>;
}

import {GripVertical} from 'lucide-react';
import {useRef,useEffect} from 'react';
import './pane-grip.css';

type Slot={id:string;element:HTMLElement|null};
type Props={id:string;slots:()=>Slot[];move:(ids:string[],from:string,to:string)=>void};
export function PaneGrip({id,slots,move}:Props){
 const drag=useRef<{pointer:number;target?:Slot}|null>(null);
 function finish(commit:boolean){
  const d=drag.current;
  if(!d)return;
  drag.current=null;
  d.target?.element?.removeAttribute('data-pane-drop');
  if(commit&&d.target)move([...new Set(slots().map(s=>s.id))],id,d.target.id);
 }
 useEffect(()=>()=>finish(false),[]);
 return <button type="button" className="chart-pane-grip" title="上下拖动副图，或使用方向键" aria-label="上下移动副图"
  onKeyDown={e=>{
   if(e.key==='Escape'){finish(false);return}
   if(!['ArrowUp','ArrowDown'].includes(e.key))return;
   e.stopPropagation();e.preventDefault();
   const ids=[...new Set(slots().map(s=>s.id))],i=ids.indexOf(id);
   const to=ids[i+(e.key==='ArrowUp'?-1:1)];
   if(i>=0&&to)move(ids,id,to);
  }}
  onMouseDown={e=>e.stopPropagation()} onTouchStart={e=>e.stopPropagation()}
  onPointerDown={e=>{
   if(!e.isPrimary||e.button!==0)return;
   e.stopPropagation();e.preventDefault();
   e.currentTarget.setPointerCapture(e.pointerId);
   drag.current={pointer:e.pointerId};
  }}
  onPointerMove={e=>{
   const d=drag.current;
   if(!d||d.pointer!==e.pointerId)return;
   const menu=e.currentTarget.closest<HTMLElement>('.quick-indicator-panel');
   if(menu){
    const rect=menu.getBoundingClientRect();
    menu.scrollTop+=e.clientY<rect.top+36?-16:e.clientY>rect.bottom-36?16:0;
   }
   d.target?.element?.removeAttribute('data-pane-drop');
   d.target=slots().find(s=>{
    if(!s.element||s.id===id)return false;
    const r=s.element.getBoundingClientRect();
    return e.clientY>=r.top&&e.clientY<r.bottom&&e.clientX>=r.left&&e.clientX<=r.right;
   });
   d.target?.element?.setAttribute('data-pane-drop','true');
  }}
  onPointerUp={e=>{if(e.pointerId===drag.current?.pointer)finish(true)}}
  onLostPointerCapture={()=>finish(false)} onPointerCancel={()=>finish(false)}
  onClick={e=>e.stopPropagation()}><GripVertical size={17}/></button>
}

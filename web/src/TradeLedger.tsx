import {useLayoutEffect,useRef} from 'react';
import type {LedgerView} from './tradeTicket';

type Actions=Record<string,(row:Record<string,any>,arg:any)=>void>;

// The WASM view owns markup and enabled commands. Never read broker IDs,
// quantities or prices from the DOM.
export default function TradeLedger({view,actions}:{view:LedgerView;actions:Actions}){
 const root=useRef<HTMLDivElement>(null);
 const previous=useRef<LedgerView|null>(null);
 useLayoutEffect(()=>{
  const node=root.current!,prior=previous.current;
  previous.current=view;
  if(view.html===prior?.html)return;
  const active=node.contains(document.activeElement)?(document.activeElement as HTMLElement).dataset.slot:undefined;
  const scroll=node.querySelector('.trade-table-wrap')?.scrollLeft??0;
  node.innerHTML=view.html;
  const table=node.querySelector('.trade-table-wrap');
  if(table)table.scrollLeft=scroll;
  if(prior&&active!==undefined){
   const slot=Object.keys(view.kinds).find(i=>view.kinds[i]===prior.kinds[active]
    &&view.rows?.[i]===prior.rows?.[active]&&view.args?.[i]===prior.args?.[active]);
   if(slot!==undefined)node.querySelector<HTMLButtonElement>(`button[data-slot="${slot}"]`)?.focus({preventScroll:true});
  }
 },[view]);
 return <div ref={root} style={{display:'contents'}} onClick={event=>{
  const button=(event.target as Element).closest<HTMLButtonElement>('button[data-slot]');
  if(!button||button.disabled||!event.currentTarget.contains(button))return;
  const slot=button.dataset.slot!;
  if(!Object.hasOwn(view.kinds,slot))return;
  const kind=view.kinds[slot];
  if(Object.hasOwn(actions,kind))actions[kind](view.rows?.[slot]??{},view.args?.[slot]);
 }}/>;
}

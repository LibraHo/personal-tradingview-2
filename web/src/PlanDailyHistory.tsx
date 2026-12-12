import {useLayoutEffect,useRef} from 'react';
import type {ReviewMarket} from './reviewClient';
import {displayTime,ledgerRequest,periodNames,type PlanPeriod} from './tradeBookClient';
import {createPlanHistory,type HistorySource} from './planDraftModel';

type Page={items:{close_time?:number;next_retry?:number}[]};
export default function PlanDailyHistory({market,id,period}:{market:ReviewMarket;id:string;period?:PlanPeriod|null}) {
 const host=useRef<HTMLElement>(null);
 useLayoutEffect(()=>{
  const root=host.current!,history=createPlanHistory();
  const requests=new Map<HistorySource,AbortController>();
  const local=(t?:number)=>t==null?'':displayTime(market,new Date(t*1000).toISOString());
  function send(event:string,fields:Record<string,unknown>={}){
   const effect=history(event,fields);
   if(!effect)return;
   if(effect.cancel){
    requests.get(effect.cancel)?.abort();
    requests.delete(effect.cancel);
   }
   const focus=root.contains(document.activeElement)?(document.activeElement as HTMLElement).dataset.event:undefined;
   const offsets=new Map(Array.from(root.querySelectorAll('table'),table=>[table.className,table.parentElement!.scrollLeft]));
   root.innerHTML=effect.html;
   for(const table of root.querySelectorAll('table'))table.parentElement!.scrollLeft=offsets.get(table.className)??0;
   if(focus)Array.from(root.querySelectorAll('button')).find(b=>b.dataset.event===focus)?.focus({preventScroll:true});
   if(!effect.request)return;
   const {source,path,token}=effect.request;
   const controller=new AbortController();
   requests.set(source,controller);
   const reply=(payload:Record<string,unknown>)=>{
    if(requests.get(source)!==controller)return;
    requests.delete(source);
    send('reply',{source,token,...payload});
   };
   ledgerRequest<Page>(market,path,'GET',undefined,controller.signal)
    .then(data=>{
     if(source==='bars')data.items=data.items.map(row=>({...row,closeTime:local(row.close_time),retryTime:local(row.next_retry)}));
     reply({data});
    }).catch(error=>reply({error:error.message}));
  }
  function click(event:MouseEvent){
   const button=(event.target as Element).closest<HTMLButtonElement>('button[data-event]');
   if(button&&!button.disabled&&root.contains(button))send(button.dataset.event!);
  }
  root.addEventListener('click',click);
  send('open',{id:encodeURIComponent(id),period,periods:periodNames});
  return ()=>{
   root.removeEventListener('click',click);
   for(const controller of requests.values())controller.abort();
   requests.clear();
  };
 },[market,id,period]);
 return <section ref={host}/>;
}

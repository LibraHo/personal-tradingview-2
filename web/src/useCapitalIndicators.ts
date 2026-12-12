import {useEffect,useMemo,useState} from 'react';
import type {Indicator} from './indicators';
import {capitalRequest,capitalPoll,capitalReply,type CapitalReply,type CapitalResult} from './capitalFlow';

export type {CapitalResult};
export function useCapitalIndicators(symbol:string,period:string,indicators:Indicator[]){
 const [results,setResults]=useState<Record<string,CapitalResult>>({});
 const fingerprint=JSON.stringify(indicators.map(({id,name,params})=>({id,name,params})));
 const specs=useMemo(()=>{
  const rows=JSON.parse(fingerprint) as Pick<Indicator,'id'|'name'|'params'>[];
  return rows.map(ind=>({...ind,request:JSON.stringify([symbol,period,ind.name,ind.params])}));
 },[symbol,period,fingerprint]);
 useEffect(()=>{
  const interval=capitalPoll(symbol,period,specs.map(ind=>ind.name));
  let stopped=false,timer:ReturnType<typeof setTimeout>;
  const controller=new AbortController();
  const read=async(url:string):Promise<CapitalReply>=>{
   const response=await fetch(url,{signal:controller.signal,cache:'no-store'});
   return {ok:response.ok,data:await response.json()};
  };
  const poll=async()=>{
   if(!document.hidden){
    const requests=new Map<string,Promise<CapitalReply>>();
    await Promise.all(specs.map(async ind=>{
     let reply:CapitalReply;
     try{
      const url=capitalRequest(ind.name,ind.params,symbol,period);
      if(!requests.has(url))requests.set(url,read(url));
      reply=await requests.get(url)!;
     }catch(e){
      reply={ok:false,failure:e instanceof Error?e.message:String(e)};
     }
     if(!stopped)setResults(old=>({...old,[ind.id]:capitalReply(ind.request,old[ind.id],reply)}));
    }));
   }
   if(!stopped)timer=setTimeout(poll,interval);
  };
  if(specs.length)void poll();
  return()=>{stopped=true;clearTimeout(timer);controller.abort()};
 },[symbol,period,specs]);
 return useMemo(()=>Object.fromEntries(specs.map(ind=>[
  ind.id,results[ind.id]?.request===ind.request?results[ind.id]:undefined,
 ])),[results,specs]);
}

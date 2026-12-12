import {useEffect,useMemo,useState} from 'react';
import type {Indicator} from './indicators';
import {capitalRequest,capitalPoll,type CapitalData} from './capitalFlow';

export type CapitalResult={data?:CapitalData;error?:string;request:string};
export function useCapitalIndicators(symbol:string,period:string,indicators:Indicator[]){
 const [results,setResults]=useState<Record<string,CapitalResult>>({});
 const specs=indicators.map(ind=>({id:ind.id,name:ind.name,params:ind.params}));
 const fingerprint=JSON.stringify(specs);
 useEffect(()=>{
  const specs=JSON.parse(fingerprint) as {id:string;name:string;params:string}[];
  const interval=capitalPoll(symbol,period,specs.map(ind=>ind.name));
  let stopped=false,timer:ReturnType<typeof setTimeout>;
  const controller=new AbortController();
  const poll=async()=>{
   if(!document.hidden){
    const requests=new Map<string,Promise<CapitalData>>();
    await Promise.all(specs.map(async ind=>{
     const request=symbol+':'+period+':'+ind.params;
     try{
      const url=capitalRequest(ind.name,ind.params,symbol,period);
      if(!requests.has(url))requests.set(url,fetch(url,{signal:controller.signal,cache:'no-store'}).then(async r=>{const data=await r.json();if(!r.ok)throw Error(typeof data.detail==='string'?data.detail:'资金指标读取失败');return data}));
      const data=await requests.get(url)!;
      if(!stopped)setResults(old=>({...old,[ind.id]:{request,data,error:data.stale?(data.error||'资金流更新暂停，保留上次结果'):''}}));
     }catch(e){
      if(!stopped)setResults(old=>({...old,[ind.id]:{request,error:e instanceof Error?e.message:String(e),data:old[ind.id]?.request===request?old[ind.id]?.data:undefined}}));
     }
    }));
   }
   if(!stopped)timer=setTimeout(poll,interval);
  };
  if(specs.length)void poll();
  return()=>{stopped=true;clearTimeout(timer);controller.abort()};
 },[symbol,period,fingerprint]);
 return useMemo(()=>Object.fromEntries((JSON.parse(fingerprint) as typeof specs).map(ind=>[ind.id,results[ind.id]?.request===symbol+':'+period+':'+ind.params?results[ind.id]:undefined])),[results,symbol,period,fingerprint]);
}

import {useEffect,useMemo,useState} from 'react';
import type {Indicator} from './indicators';
import {capitalSettings,isCapitalIndicator,type CapitalData} from './capitalFlow';

export type CapitalResult={data?:CapitalData;error?:string;request:string};
export function useCapitalIndicators(symbol:string,period:string,indicators:Indicator[]){
 const [results,setResults]=useState<Record<string,CapitalResult>>({});
 const specs=indicators.filter(ind=>isCapitalIndicator(ind.name)).map(ind=>({id:ind.id,name:ind.name,params:ind.params}));
 const fingerprint=JSON.stringify(specs),long=['1d','1w','1mo'].includes(period)||(!symbol.startsWith('US.')&&period==='240m');
 useEffect(()=>{
  const specs=JSON.parse(fingerprint) as {id:string;name:string;params:string}[];
  let stopped=false,timer:ReturnType<typeof setTimeout>;
  const controller=new AbortController();
  const poll=async()=>{
   if(!document.hidden){
    const requests=new Map<string,Promise<CapitalData>>();
    await Promise.all(specs.map(async ind=>{
     const request=symbol+':'+period+':'+ind.params;
     try{
      const p=capitalSettings(ind.name,ind.params,symbol);
      const query=new URLSearchParams({symbol});
      if(ind.name==='CAPITAL_FLOW')query.set('cycle',long?'day':'intraday');
      else for(const k of ['small','medium','large','direction'])query.set(k,String(p[k]));
      const url='/api/'+(ind.name==='CAPITAL_FLOW'?'capital-flow':'classified-vwap')+'?'+query;
      if(!requests.has(url))requests.set(url,fetch(url,{signal:controller.signal,cache:'no-store'}).then(async r=>{const data=await r.json();if(!r.ok)throw Error(typeof data.detail==='string'?data.detail:'资金指标读取失败');return data}));
      const data=await requests.get(url)!;
      if(!stopped)setResults(old=>({...old,[ind.id]:{request,data,error:data.stale?(data.error||'资金流更新暂停，保留上次结果'):''}}));
     }catch(e){
      if(!stopped)setResults(old=>({...old,[ind.id]:{request,error:e instanceof Error?e.message:String(e),data:old[ind.id]?.request===request?old[ind.id]?.data:undefined}}));
     }
    }));
   }
   if(!stopped)timer=setTimeout(poll,specs.some(ind=>ind.name==='CLASSIFIED_VWAP')&&!long?1000:30000);
  };
  if(specs.length)void poll();
  return()=>{stopped=true;clearTimeout(timer);controller.abort()};
 },[symbol,period,fingerprint,long]);
 return useMemo(()=>Object.fromEntries((JSON.parse(fingerprint) as typeof specs).map(ind=>[ind.id,results[ind.id]?.request===symbol+':'+period+':'+ind.params?results[ind.id]:undefined])),[results,symbol,period,fingerprint]);
}

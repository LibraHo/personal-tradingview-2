import {subscribeCapital} from './capitalSubscriptions';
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
  const dispose=specs.map(ind=>{
   const accept=(reply:CapitalReply)=>setResults(old=>({...old,[ind.id]:capitalReply(ind.request,old[ind.id],reply)}));
   try{
    const url=capitalRequest(ind.name,ind.params,symbol,period);
    return subscribeCapital(url,capitalPoll(symbol,period,[ind.name]),accept);
   }catch(error){
    accept({ok:false,failure:error instanceof Error?error.message:String(error)});
   }
  });
  return ()=>dispose.forEach(stop=>stop?.());
 },[symbol,period,specs]);
 return useMemo(()=>Object.fromEntries(specs.map(ind=>[
  ind.id,results[ind.id]?.request===ind.request?results[ind.id]:undefined,
 ])),[results,specs]);
}

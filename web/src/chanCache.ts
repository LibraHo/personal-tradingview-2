import type {Evidence} from './StructurePanel';

type Entry={at:number;bar:number;data:Evidence};
const cache=new Map<string,Entry>();
const flights=new Map<string,Promise<Evidence>>();
const latest=new Map<string,string>();

// The URL separates symbols, periods, sessions, adjustment, policy and stroke rules.
// Keep only the latest completed snapshot per URL, in this page's memory.
export function readChan(url:string,bar:number,signal:AbortSignal,show:(data:Evidence)=>void){
 const hit=cache.get(url);
 const age=hit?Date.now()-hit.at:Infinity;
 if(hit&&age<600000&&hit.bar<=bar&&!signal.aborted){
  cache.delete(url);cache.set(url,hit);
  const fresh=hit.bar===bar&&age<45000;
  show({...hit.data,stale:!fresh});
  if(fresh)return Promise.resolve();
 }
 const id=url+'#'+bar;
 let request=flights.get(id);
 if(!request){
  latest.set(url,id);
  request=fetch(url,{signal:AbortSignal.timeout(20000)}).then(async res=>{
   if(!res.ok)throw Error('Chan request failed');
   const {structure:data}=await res.json() as {structure:Evidence};
   if(!data?.strokes)throw Error('No structure');
   if(latest.get(url)===id){
    cache.delete(url);
    if(!data.stale&&data.strokes.length)cache.set(url,{at:Date.now(),bar,data});
    if(cache.size>24)cache.delete(cache.keys().next().value!);
   }
   return data;
  }).finally(()=>{
   flights.delete(id);
   if(latest.get(url)===id)latest.delete(url);
  });
  flights.set(id,request);
 }
 return request.then(data=>{if(!signal.aborted)show({...data})});
}

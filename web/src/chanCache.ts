import type {Evidence} from './StructurePanel';

type Entry={at:number;bar:number;data:Evidence;revision:string};
const cache=new Map<string,Entry>();
const flights=new Map<string,Promise<Evidence>>();
const latest=new Map<string,string>();

type Snapshot={structure:Evidence;source_bar?:number;series_revision?:string};
async function snapshot(url:string):Promise<Snapshot>{
 const res=await fetch(url,{signal:AbortSignal.timeout(20000)});
 if(!res.ok)throw Error('Chan request failed');
 const result=await res.json() as Snapshot;
 if(!result.structure?.strokes)throw Error('No structure');
 return result;
}

// Start only for a chart actually being opened. Skip rapid switches and
// reuse one pending read across panes, even if one pane closes early.
const preparing=new Map<string,Promise<Snapshot|{error:unknown}>>();
export function prepareChan(url:string){
 const timer=setTimeout(()=>{
  const hit=cache.get(url);
  if((hit&&Date.now()-hit.at<45000)||preparing.has(url)||latest.has(url))return;
  const task=snapshot(url).catch(error=>({error}));
  preparing.set(url,task);
  setTimeout(()=>{if(preparing.get(url)===task)preparing.delete(url)},20000);
 },60);
 return ()=>clearTimeout(timer);
}

async function forChart(url:string,bar:number,revision:string){
 const task=preparing.get(url);
 if(task)preparing.delete(url);
 if(task){
  const early=await task;
  if('error' in early)throw early.error;
  if(early.source_bar===bar&&(!revision||early.series_revision===revision))return early.structure;
 }
 const result=await snapshot(url);
 if(revision&&result.series_revision&&result.series_revision!==revision)
  throw Error('Chan series revision changed');
 if(result.source_bar!=null&&result.source_bar!==bar)return {...result.structure,stale:true};
 return result.structure;
}

// The URL separates symbols, periods, sessions, adjustment, policy and stroke rules.
// Keep only the latest completed snapshot per URL, in this page's memory.
export function readChan(url:string,bar:number,signal:AbortSignal,show:(data:Evidence)=>void,revision=''){
 const hit=cache.get(url);
 const age=hit?Date.now()-hit.at:Infinity;
 if(hit&&hit.revision===revision&&age<600000&&hit.bar<=bar&&!signal.aborted){
  cache.delete(url);cache.set(url,hit);
  const fresh=hit.bar===bar&&age<45000;
  show({...hit.data,stale:!fresh});
  if(fresh)return Promise.resolve();
 }
 const id=JSON.stringify([url,bar,revision]);
 let request=flights.get(id);
 if(!request){
  latest.set(url,id);
  request=forChart(url,bar,revision).then(data=>{
   if(latest.get(url)===id){
    cache.delete(url);
    if(!data.stale&&(data.strokes.length||data.analysis?.pens.length))cache.set(url,{at:Date.now(),bar,data,revision});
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

type Page={first:number|null;series_revision:string;structure:Evidence|null};
export async function earlierChan(url:string,revision:string,bars:{time:number}[],first:number,
 signal:AbortSignal,add:(data:Evidence,until:number)=>void){
 // Include newer candles to finish the last segment. The old layer stops at
 // the newer layer's left edge, so this overlap is never painted twice.
 let until=first;
 while(!signal.aborted&&bars.length>1&&bars[0].time<until){
  const i=bars.findIndex(b=>b.time>=until);
  const before=bars[i<0?bars.length-1:Math.min(bars.length-1,i+144)].time;
  const q=new URL(url,location.href).searchParams;
  q.delete('context');q.set('archive_before',String(before));
  const response=await fetch('/api/market-analysis/structure?'+q,{signal,cache:'no-store'});
  if(!response.ok)throw Error('历史结构读取失败');
  const page=await response.json() as Page;
  if(signal.aborted)return;
  if(revision&&page.series_revision!==revision)throw Error('复权版本变化');
  if(!page.first||page.first>=until||!page.structure)break;
  add(page.structure,until);
  until=page.first;
 }
}

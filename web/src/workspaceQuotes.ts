import type {StockQuote} from './watchQuoteRows';
import {workspaceView} from './workspaceModel';

type Source={symbol:string;contract:boolean};
type Snapshot={quotes:StockQuote[];stale?:boolean};
type Requests={batches:string[];lookup:boolean;interval:number};
export function quoteSymbols(tiles:Source[],layout:number,symbols:string[]){
  return workspaceView<string>('quote_symbols',{tiles,layout,symbols});
}
export function quoteRequests(market:string,symbols:string){
  return workspaceView<Requests>('quote_requests',{market,symbols});
}
export function searchStockNames(groups:{symbols:string[]}[],quotes:Record<string,StockQuote>,names:Record<string,string>){
  return Object.fromEntries(workspaceView<[string,string][]>('quote_names',{
    groups:groups.map(g=>g.symbols),quotes:Object.values(quotes).map(q=>[q.symbol,q.name]),names:Object.entries(names),
  }));
}
export function snapshots(batches:Snapshot[]){
  const result=workspaceView<{rows:[number,number][];stale:boolean}|null>('quote_snapshots',{
    batches:batches.map(b=>({stale:b.stale,quotes:b.quotes?.map(({symbol})=>({symbol}))})),
  });
  if(!result)throw Error('快照不可用');
  const quotes=Object.fromEntries(result.rows.map(([i,j])=>{
    const q=batches[i].quotes[j];
    return [q.symbol,q];
  }));
  return {quotes,stale:result.stale};
}

export function lookupNames(plan:Requests,update:(names:Record<string,string>)=>void){
  if(!plan.lookup)return;
  const controller=new AbortController();
  const {signal}=controller;
  const read=async(codes:string,preferCache:boolean)=>{
    const r=await fetch('/api/symbols/names?symbols='+encodeURIComponent(codes)+(preferCache?'&prefer_cache=true':''),{signal});
    if(!r.ok)throw Error('名称读取失败');
    const data=await r.json();
    if(!signal.aborted)update(data.names);
    return data.missing as string[]|undefined;
  };
  for(const batch of plan.batches){
    void read(batch,true).then(missing=>{
      if(missing?.length&&!signal.aborted)return read(missing.join(','),false);
    }).catch(()=>{});
  }
  return ()=>controller.abort();
}

export function subscribeQuotes(plan:Requests,update:(result:ReturnType<typeof snapshots>)=>void,fail:(error:string)=>void){
  const controller=new AbortController();
  const {signal}=controller;
  let busy=false;
  const load=async()=>{
    if(signal.aborted||busy||document.visibilityState!=='visible')return;
    busy=true;
    try{
      const batches=await Promise.all(plan.batches.map(async codes=>{
        const r=await fetch('/api/quotes?symbols='+encodeURIComponent(codes),{signal});
        if(!r.ok)throw Error((await r.json()).detail||'快照不可用');
        return r.json();
      }));
      if(!signal.aborted)update(snapshots(batches));
    }catch(e){
      if(!signal.aborted)fail(e instanceof Error?e.message:String(e));
    }finally{busy=false}
  };
  void load();
  const timer=setInterval(load,plan.interval);
  document.addEventListener('visibilitychange',load);
  return ()=>{controller.abort();clearInterval(timer);document.removeEventListener('visibilitychange',load)};
}

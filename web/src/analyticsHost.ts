import {browserInstance} from './browserModel';
type Stock={symbol:string;name:string;change?:number;error?:string};
type Pool={source?:string;trade_date?:string;coverage?:number;stale?:boolean;error?:string;rows?:Stock[]};
type Feedback={quotes?:Stock[];missing?:string[]};
type Result={pools?:Record<string,Pool>;feedback?:Record<string,Feedback>;levels?:{level:number;count:number;stocks:Stock[]}[];
  proxies?:Stock[];rows?:Stock[];failures?:Stock[]};
type Snapshot={updated:number;status:string;done?:number;total?:number;error?:string;result?:Result};
type Engine={memory:WebAssembly.Memory;analytics_begin(cn:boolean):number;analytics_running():boolean;
  analytics_input(n:number):number;analytics_reply(ticket:number,success:boolean):number;
  analytics_render(part:number):number;analytics_size():number};

function displaySnapshot(state:Snapshot){
  const result=state.result;
  // Preserve JSON object iteration order. The full quote histories stay with the HTTP response.
  const pools=Object.entries(result?.pools??{}).map(([k,{rows,...pool}])=>[k,{...pool,count:rows?.length}]);
  const feedback=Object.entries(result?.feedback??{}).map(([k,{quotes:_quotes,missing:_missing,...item}])=>[k,item]);
  const levels=result?.levels?.map(l=>({...l,stocks:l.stocks.map(({symbol,name})=>({symbol,name}))}));
  return JSON.stringify({status:state.status,done:state.done,total:state.total,error:state.error,
    updatedText:new Date(state.updated*1000).toLocaleString(),result:result?{...result,pools,feedback,levels}:null});
}
export function mountMarketAnalytics(root:HTMLElement,market:string,onOpen:(stock:Stock)=>void){
  const core=browserInstance() as unknown as Engine;
  const decoder=new TextDecoder(),encoder=new TextEncoder();
  let active=true,timer:number|undefined,latest:Result|undefined;
  let current=core.analytics_begin(market==='CN');
  const html=(part:number)=>{
    const ptr=core.analytics_render(part);
    return decoder.decode(new Uint8Array(core.memory.buffer,ptr,core.analytics_size()));
  };
  const put=(text:string)=>{
    const bytes=encoder.encode(text),ptr=core.analytics_input(bytes.length);
    new Uint8Array(core.memory.buffer,ptr,bytes.length).set(bytes);
  };
  root.innerHTML=html(0);
  const refresh=root.querySelector<HTMLButtonElement>('button')!;
  const alerts=root.querySelector<HTMLElement>('[data-alerts]')!,result=root.querySelector<HTMLElement>('[data-result]')!;
  let contents='',messages='';
  function render(){
    refresh.disabled=Boolean(core.analytics_running());
    const a=html(1),r=html(2);
    if(a!==messages){messages=a;alerts.innerHTML=a}
    if(r!==contents){
      contents=r;
      const opened=result.querySelector('details')?.open;
      const focus=document.activeElement instanceof HTMLElement&&result.contains(document.activeElement)?document.activeElement:null;
      const focusedSymbol=focus?.dataset.stock!==undefined?focus.textContent:null;
      result.innerHTML=r;
      const details=result.querySelector('details');
      if(details&&opened)details.open=true;
      if(focusedSymbol)[...result.querySelectorAll('button')].find(b=>b.textContent===focusedSymbol)?.focus({preventScroll:true});
      if(focus?.tagName==='SUMMARY')details?.querySelector('summary')?.focus({preventScroll:true});
    }
  }
  async function poll(ticket:number,force:boolean){
    try{
      const res=await fetch('/api/radar/analytics?market='+market+(force?'&refresh=true':''));
      const state=await res.json();
      if(!active||ticket!==current)return;
      if(!res.ok)throw Error(state.detail||'统计请求失败');
      put(displaySnapshot(state));
      const delay=core.analytics_reply(ticket,true);
      if(delay<0)throw Error('统计请求失败');
      latest=state.result;render();
      if(delay)timer=window.setTimeout(()=>void poll(ticket,false),delay);
    }catch(error){
      if(!active||ticket!==current)return;
      put(String(error));core.analytics_reply(ticket,false);render();
    }
  }
  refresh.onclick=()=>{
    clearTimeout(timer);latest=undefined;
    current=core.analytics_begin(market==='CN');
    render();void poll(current,true);
  };
  result.onclick=e=>{
    const b=e.target instanceof Element?e.target.closest('button'):null;
    if(!b||!latest)return;
    const {level,stock}=b.dataset;
    if(stock===undefined)return;
    const rows=level!==undefined?latest.levels?.[Number(level)]?.stocks:latest.proxies;
    const selected=rows?.[Number(stock)];if(selected)onOpen(selected);
  };
  render();void poll(current,false);
  return ()=>{active=false;clearTimeout(timer);refresh.onclick=null;result.onclick=null};
}

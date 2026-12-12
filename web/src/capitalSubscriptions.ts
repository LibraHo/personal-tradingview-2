import {capitalSchedule,type CapitalReply} from './capitalFlow';

type Listener=(reply:CapitalReply)=>void;
type Subscription={interval:number;accept:Listener};
const feeds=new Map<string,ReturnType<typeof createFeed>>();

function createFeed(url:string){
 const listeners=new Set<Subscription>();
 let request:AbortController|undefined,timer:ReturnType<typeof setTimeout>|undefined;
 let latest:CapitalReply|undefined,deadline:ReturnType<typeof setTimeout>|undefined;
 let holdUntil=0;
 const interval=()=>Math.min(...Array.from(listeners,s=>s.interval));
 function cancel(){
  clearTimeout(timer);
  clearTimeout(deadline);
  request?.abort();
  request=undefined;
 }
 function resume(){
  cancel();
  if(document.hidden||!listeners.size)return;
  const remaining=holdUntil-Date.now();
  if(remaining>0)timer=setTimeout(resume,remaining);
  else void read();
 }
 async function read(){
  if(!listeners.size||document.hidden||request)return;
  const active=request=new AbortController();
  const attemptTimeout=deadline=setTimeout(()=>active.abort(),capitalSchedule(interval(),0,true).timeout);
  let reply:CapitalReply,status=0,retry=0;
  try{
   const response=await fetch(url,{signal:active.signal,cache:'no-store'});
   status=response.status;
   const header=response.headers.get('Retry-After');
   if(header)retry=Math.max(0,/^\d+$/.test(header)?Number(header)*1000:Date.parse(header)-Date.now());
   reply={ok:response.ok,data:await response.json()};
  }catch(error){
   reply={ok:false,failure:active.signal.aborted?'资金指标读取超时':error instanceof Error?error.message:String(error)};
  }finally{clearTimeout(attemptTimeout)}
  if(request!==active)return;
  request=undefined;
  const plan=capitalSchedule(interval(),status,reply.ok&&Array.isArray(reply.data?.points),retry);
  holdUntil=Date.now()+plan.hold;
  timer=setTimeout(read,plan.delay);
  latest=reply;
  for(const listener of listeners)listener.accept(reply);
 }
 return (subscription:Subscription)=>{
  listeners.add(subscription);
  if(listeners.size===1){
   document.addEventListener('visibilitychange',resume);
   resume();
  }else if(latest)subscription.accept(latest);
  return ()=>{
   if(!listeners.delete(subscription)||listeners.size)return;
   cancel();
   document.removeEventListener('visibilitychange',resume);
   feeds.delete(url);
  };
 };
}

// Share a network request, never a pane's state or its previous successful sample.
export function subscribeCapital(url:string,interval:number,accept:Listener){
 let subscribe=feeds.get(url);
 if(!subscribe){subscribe=createFeed(url);feeds.set(url,subscribe)}
 return subscribe({interval,accept});
}

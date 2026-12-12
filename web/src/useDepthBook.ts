import {useEffect,useState} from 'react';
import {createDepthPoll} from './depthPanelModel';

type DepthReply={symbol?:string;levels:unknown[];detail?:string};

export function useDepthBook<T extends DepthReply>(symbol:string,enabled:boolean,trade:boolean){
 const [poll]=useState(createDepthPoll);
 const [hidden,setHidden]=useState(document.hidden);
 const [state,setState]=useState<{symbol:string;book:T|null;error:string}>({symbol,book:null,error:''});
 useEffect(()=>{
  const change=()=>setHidden(document.hidden);
  document.addEventListener('visibilitychange',change);
  return ()=>document.removeEventListener('visibilitychange',change);
 },[]);
 useEffect(()=>{
  let timer:ReturnType<typeof setTimeout>|undefined,controller:AbortController|undefined;
  setState({symbol,book:null,error:''});
  async function read(){
   const plan=poll.begin(symbol,trade,enabled,hidden);
   if(!plan)return;
   if('error' in plan){setState({symbol,book:null,error:plan.error});return}
   const request=new AbortController();
   controller=request;
   const timeout=setTimeout(()=>request.abort(),plan.timeout);
   let book:T|null=null,outcome;
   try{
    // Explicit trade URLs bypass the secure chart's relative-path proxy.
    const response=await (plan.noStore
     ?fetch(new URL(plan.url,location.origin),{signal:request.signal,credentials:'same-origin',cache:'no-store'})
     :fetch(plan.url,{signal:request.signal}));
    book=await response.json();
    outcome=poll.finish(plan.id,response.ok,book,request.signal.aborted);
   }catch(error){
    outcome=poll.finish(plan.id,false,null,request.signal.aborted,error instanceof Error?error.message:String(error));
   }finally{clearTimeout(timeout)}
   if(!outcome)return;
   setState({symbol,book:outcome.error?null:book,error:outcome.error});
   timer=setTimeout(read,outcome.delay);
  }
  void read();
  return ()=>{poll.cancel();clearTimeout(timer);controller?.abort()};
 },[poll,symbol,enabled,hidden,trade]);
 return !enabled||hidden||state.symbol!==symbol?{book:null,error:'',hidden}:{...state,hidden};
}

import {browserInstance} from './browserModel';

type Core={memory:WebAssembly.Memory;flow_options_input(n:number):number;
 flow_options_begin_dates():number;flow_options_dates(ticket:number,ok:boolean,timeout:boolean):boolean;
 flow_options_request(change:boolean,refresh:boolean):number;flow_options_reply(ticket:number,ok:boolean,timeout:boolean):boolean;
 flow_options_refresh():number;flow_options_timeout():number;
 flow_options_render(part:number):number;flow_options_size():number};

export type FlowRead=<T>(path:string,params:Record<string,string>,signal:AbortSignal)=>Promise<T>;

export function mountFlowOptions(root:HTMLElement,symbol:string,read:FlowRead){
 const core=browserInstance() as unknown as Core,encoder=new TextEncoder(),decoder=new TextDecoder();
 let pending:AbortController|undefined;
 function input(text:string){
  const bytes=encoder.encode(text),ptr=core.flow_options_input(bytes.length);
  new Uint8Array(core.memory.buffer,ptr,bytes.length).set(bytes);
 }
 function output(part:number){
  const ptr=core.flow_options_render(part);
  return decoder.decode(new Uint8Array(core.memory.buffer,ptr,core.flow_options_size()));
 }
 root.innerHTML=output(0);
 const select=root.querySelector('select')!,button=root.querySelector('button')!,note=root.querySelector('p')!;
 function paint(){
  select.value=output(2);
  button.disabled=core.flow_options_refresh()===0;
  const range=document.createRange();range.setStartAfter(note);range.setEnd(root,root.childNodes.length);
  range.deleteContents();root.insertAdjacentHTML('beforeend',output(3));
 }
 async function load(dates:boolean,change=false,refresh=false){
  const ticket=dates?core.flow_options_begin_dates():core.flow_options_request(change,refresh);
  paint();
  if(!ticket)return;
  pending?.abort();
  const request=pending=new AbortController();
  const timer=window.setTimeout(()=>request.abort(),core.flow_options_timeout());
  let ok=false,text='';
  try {
   const result=await read('option-profile',dates?{symbol}:{symbol,expiry:output(2)},request.signal);
   text=JSON.stringify(result);
   ok=true;
  } catch(error) {
   text=error instanceof Error?error.message:String(error);
  } finally {clearTimeout(timer)}
  if(request!==pending)return;
  pending=undefined;
  input(text);
  if(dates){
   if(!core.flow_options_dates(ticket,ok,request.signal.aborted))return;
   select.innerHTML=output(1);
   void load(false);
  }else if(core.flow_options_reply(ticket,ok,request.signal.aborted))paint();
 }
 const change=()=>{input(select.value);void load(false,true)};
 const refresh=()=>{
  switch(core.flow_options_refresh()){
   case 1:void load(true);break;
   case 2:void load(false,false,true);break;
  }
 };
 select.addEventListener('change',change);button.addEventListener('click',refresh);
 select.innerHTML=output(1);void load(true);
 return ()=>{pending?.abort();pending=undefined;select.removeEventListener('change',change);button.removeEventListener('click',refresh)};
}

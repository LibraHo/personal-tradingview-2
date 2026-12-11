import {browserInstance} from './browserModel';

type Core={memory:WebAssembly.Memory;flow_options_input(n:number):number;flow_options_dates(ok:boolean):void;
 flow_options_request(change:boolean,refresh:boolean):number;flow_options_reply(ticket:number,ok:boolean):boolean;
 flow_options_render(part:number):number;flow_options_size():number};

export type FlowRead=<T>(path:string,params:Record<string,string>,signal:AbortSignal)=>Promise<T>;

export function mountFlowOptions(root:HTMLElement,symbol:string,read:FlowRead){
 const core=browserInstance() as unknown as Core,encoder=new TextEncoder(),decoder=new TextDecoder();
 const dates=new AbortController();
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
  const expiry=output(2);
  select.value=expiry;button.disabled=!expiry;
  const range=document.createRange();range.setStartAfter(note);range.setEnd(root,root.childNodes.length);
  range.deleteContents();root.insertAdjacentHTML('beforeend',output(3));
 }
 async function profile(change:boolean,refresh:boolean){
  const ticket=core.flow_options_request(change,refresh);
  paint();
  if(!ticket)return;
  pending?.abort();
  const request=new AbortController();pending=request;
  try {
   const result=await read('option-profile',{symbol,expiry:output(2)},request.signal);
   if(request.signal.aborted)return;
   input(JSON.stringify(result));
   if(core.flow_options_reply(ticket,true))paint();
  } catch(error) {
   if(request.signal.aborted)return;
   input((error as Error).message);
   if(core.flow_options_reply(ticket,false))paint();
  }
 }
 const change=()=>{input(select.value);void profile(true,false)};
 const refresh=()=>{void profile(false,true)};
 select.addEventListener('change',change);button.addEventListener('click',refresh);
 select.innerHTML=output(1);paint();
 void read('option-profile',{symbol},dates.signal).then(result=>{
  if(dates.signal.aborted)return;
  input(JSON.stringify(result));core.flow_options_dates(true);
  select.innerHTML=output(1);void profile(false,false);
 }).catch(error=>{
  if(dates.signal.aborted)return;
  input(error.message);core.flow_options_dates(false);paint();
 });
 return ()=>{dates.abort();pending?.abort();select.removeEventListener('change',change);button.removeEventListener('click',refresh)};
}

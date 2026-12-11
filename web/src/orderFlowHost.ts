import {browserInstance} from './browserModel';
import type {FlowRead} from './flowOptionsHost';

type Core={memory:WebAssembly.Memory;flow_card_input(n:number):number;flow_card_reply(ok:boolean):void;
 flow_card_select():void;flow_card_tab(footprint:boolean):void;flow_card_render(shell:boolean):number;flow_card_size():number};

export function mountOrderFlow(root:HTMLElement,symbol:string,read:FlowRead,lastTab:{current:boolean}){
 const core=browserInstance() as unknown as Core,encoder=new TextEncoder(),decoder=new TextDecoder();
 let active=true,timer:number|undefined,request:AbortController|undefined,body='';
 function input(text:string){
  const bytes=encoder.encode(text),ptr=core.flow_card_input(bytes.length);
  new Uint8Array(core.memory.buffer,ptr,bytes.length).set(bytes);
 }
 function html(shell:boolean){
  const ptr=core.flow_card_render(shell);
  return decoder.decode(new Uint8Array(core.memory.buffer,ptr,core.flow_card_size()));
 }
 core.flow_card_tab(lastTab.current);
 root.innerHTML=html(true);
 const tabs=root.querySelector('.flow-tabs')!,buttons=tabs.querySelectorAll('button');
 function paint(){
  const next=html(false);
  if(next===body)return;
  body=next;
  const template=document.createElement('template');template.innerHTML=body;
  function slots(elements:Element[]){
   const byKey=new Map<string,Element>();
   for(const element of elements){
    const prefix=element.tagName+':'+(element.getAttribute('role')||'');
    let index=0;
    while(byKey.has(prefix+index))index++;
    byKey.set(prefix+index,element);
   }
   return byKey;
  }
  const desired=slots(Array.from(template.content.children));
  const existing=slots(Array.from(root.children).slice(2));
  for(const [key,node] of existing)if(!desired.has(key))node.remove();
  let previous=tabs;
  for(const [key,node] of desired){
   const current=existing.get(key);
   let element=node;
   if(current){
    if(node.tagName==='LABEL'){
     const select=current.querySelector('select')!,incoming=node.querySelector('select')!;
     if(select.innerHTML!==incoming.innerHTML)select.innerHTML=incoming.innerHTML;
     select.value=incoming.value;
    }else if(current.innerHTML!==node.innerHTML)current.replaceChildren(...Array.from(node.childNodes));
    element=current;
   }
   if(previous.nextElementSibling!==element)previous.after(element);
   previous=element;
  }
 }
 function tab(event:Event){
  const index=Array.from(buttons).indexOf(event.target as HTMLButtonElement);
  if(index<0)return;
  lastTab.current=index===1;core.flow_card_tab(lastTab.current);
  buttons.forEach((b,i)=>b.setAttribute('aria-pressed',String(i===index)));
  paint();
 }
 function change(event:Event){
  if(!(event.target instanceof HTMLSelectElement))return;
  input(event.target.value);core.flow_card_select();paint();
 }
 async function poll(){
  if(!document.hidden){
   const controller=new AbortController();request=controller;
   const timeout=window.setTimeout(()=>controller.abort(),10000);
   try{
    const data=await read('order-flow',{symbol},controller.signal);
    if(active){input(JSON.stringify(data));core.flow_card_reply(true);paint()}
   }catch(error){
    if(active){input(error instanceof Error?error.message:'逐笔行情读取失败');core.flow_card_reply(false);paint()}
   }finally{clearTimeout(timeout)}
  }
  if(active)timer=window.setTimeout(poll,1000);
 }
 tabs.addEventListener('click',tab);root.addEventListener('change',change);
 paint();void poll();
 return ()=>{active=false;clearTimeout(timer);request?.abort();tabs.removeEventListener('click',tab);root.removeEventListener('change',change)};
}

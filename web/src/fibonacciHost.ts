import {browserInstance} from './browserModel';
import {analysisPath} from './marketAnalysisClient';
import {displayTime,periodNames,type PlanPeriod} from './tradeBookClient';
import type {DrawingPoint} from './drawingTools';

type Level = {ratio:number; price:number};
export type Retracement = {points:[DrawingPoint,DrawingPoint]; levels:Level[]; extensions?:Level[]; extend_by_default?:boolean};
export type Actions = {onDefense:(price:number,label:string)=>void;onTarget:(price:number)=>void};
export type Chart = {symbol:string;period:PlanPeriod;mode:string;refresh:number};

const prices=new Intl.NumberFormat('zh-CN',{maximumFractionDigits:8});
const ratios=new Intl.NumberFormat('zh-CN',{style:'percent',maximumFractionDigits:1});
function formatted(wave:Retracement, us:boolean) {
 const level=(l:Level)=>({...l,price_text:prices.format(l.price),ratio_text:ratios.format(l.ratio)});
 return {
  points:wave.points.map(p=>({price:p.price,price_text:prices.format(p.price),
   time:displayTime(us?'US':'CN',new Date(p.time*1000).toISOString()).slice(0,16)})),
  levels:wave.levels.map(level),extensions:(wave.extensions??[]).map(level),extend:!!wave.extend_by_default,
 };
}

type Kernel={
 memory:WebAssembly.Memory;fibonacci_input(n:number):number;fibonacci_begin(open:boolean,symbol:boolean,us:boolean):number;
 fibonacci_result(request:number):boolean;fibonacci_mode(mode:number):void;fibonacci_html(panel:boolean,actions:boolean):number;
 fibonacci_action(index:number,extensions:boolean):number;fibonacci_len():number;
};
export function fibonacciView(){
 const wasm=browserInstance() as unknown as Kernel,encoder=new TextEncoder(),decoder=new TextDecoder();
 function input(value:unknown){
  const bytes=encoder.encode(JSON.stringify(value)),ptr=wasm.fibonacci_input(bytes.length);
  new Uint8Array(wasm.memory.buffer,ptr,bytes.length).set(bytes);
 }
 const text=(ptr:number)=>decoder.decode(new Uint8Array(wasm.memory.buffer,ptr,wasm.fibonacci_len()));
 function begin(key:string,symbol:string,period:PlanPeriod,open:boolean,hasSymbol=!!symbol){
  input([key,periodNames[period]??'']);return wasm.fibonacci_begin(open,hasSymbol,symbol.startsWith('US.'));
 }
 function result(request:number,value:unknown){input(value);return wasm.fibonacci_result(request)}
 function action(target:EventTarget|null,actions:Actions|undefined,panel:boolean){
  if(!actions||!(target instanceof HTMLButtonElement))return;
  const {defense,target:index}=target.dataset;
  if(defense===undefined&&index===undefined)return;
  const value=JSON.parse(text(wasm.fibonacci_action(Number(defense??index),panel))) as [number,string]|null;
  if(value){if(defense!==undefined)actions.onDefense(...value);else actions.onTarget(value[0])}
 }
 return {begin,result,action,mode:(index:number)=>wasm.fibonacci_mode(index),
  html:(panel:boolean,actions:boolean)=>text(wasm.fibonacci_html(panel,actions)),
  levels(value:Retracement,symbol:string,period:PlanPeriod,actions:boolean){
   const ticket=begin('',symbol,period,true,true);
   result(ticket,{wave:formatted(value,symbol.startsWith('US.'))});return text(wasm.fibonacci_html(false,actions));
  }};
}

export function replaceFibonacci(root:HTMLElement,html:string,summary?:HTMLElement){
 const active=document.activeElement;
 const selected=root.contains(active)&&active instanceof HTMLSelectElement;
 const button=root.contains(active)&&active instanceof HTMLButtonElement?active:null;
 const ratio=button?.closest<HTMLElement>('[data-ratio]')?.dataset.ratio;
 if(summary){
  while(summary.nextSibling)summary.nextSibling.remove();
  summary.insertAdjacentHTML('afterend',html);
 }else root.innerHTML=html;
 if(selected)root.querySelector('select')?.focus({preventScroll:true});
 if(button&&ratio!==undefined){
  const field=button.dataset.defense!==undefined?'defense':'target';
  root.querySelector<HTMLButtonElement>(`[data-ratio="${CSS.escape(ratio)}"] button[data-${field}]`)?.focus({preventScroll:true});
 }
}

export function mountPlanFibonacci(root:HTMLDetailsElement,actions:()=>Actions){
 const view=fibonacciView(),summary=root.querySelector('summary')!;
 let current:Chart|undefined,controller:AbortController|undefined,lastHtml:string|undefined;
 function draw(){
  const html=view.html(true,true);
  if(lastHtml===html)return;
  lastHtml=html;
  replaceFibonacci(root,html,summary);
 }
 async function load(){
  controller?.abort();
  const chart=current;
  if(!chart)return;
  const {symbol,period,mode,refresh}=chart;
  const key=[symbol,period,mode,refresh].join(':');
  const ticket=view.begin(key,symbol,period,root.open);
  draw();
  if(!ticket)return;
  const next=new AbortController();controller=next;
  try{
   const response=await fetch(analysisPath+'/fibonacci?'+new URLSearchParams({symbol,period,mode}),{signal:next.signal,cache:'no-store'});
   if(!response.ok)throw Error('回撤行情读取失败，可刷新参考行情重试。');
   const data=await response.json();
   if(!next.signal.aborted && view.result(ticket,{stale:!!data.stale,wave:data.fibonacci?formatted(data.fibonacci,symbol.startsWith('US.')):null}))draw();
  }catch(error){
   if(!next.signal.aborted && view.result(ticket,{error:(error as Error).message}))draw();
  }
 }
 function change(e:Event){if(e.target instanceof HTMLSelectElement){view.mode(e.target.selectedIndex);draw()}}
 function click(e:Event){view.action(e.target,actions(),true)}
 root.addEventListener('toggle',load);root.addEventListener('change',change);root.addEventListener('click',click);
 return {
  chart(value:Chart){current=value;void load()},
  close(){controller?.abort();root.removeEventListener('toggle',load);root.removeEventListener('change',change);root.removeEventListener('click',click)},
 };
}

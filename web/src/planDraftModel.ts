import {browserInstance} from './browserModel';

type Engine={memory:WebAssembly.Memory;plan_draft_input(n:number):number;plan_draft_output():number;plan_draft_len():number;
 plan_anchors(size:number,t1:number,p1:number,t2:number,p2:number):boolean};
let engine:Engine;
const encoder=new TextEncoder(),decoder=new TextDecoder();
const wasm=()=>engine??=browserInstance() as unknown as Engine;

export function planDraftModel<T>(action:string,fields:Record<string,unknown>={}):T{
 return dispatch<T>(wasm(),action,fields);
}
function dispatch<T>(core:Engine,action:string,fields:Record<string,unknown>):T{
 const bytes=encoder.encode(JSON.stringify([action,fields]));
 const input=core.plan_draft_input(bytes.length);
 new Uint8Array(core.memory.buffer,input,bytes.length).set(bytes);
 const ptr=core.plan_draft_output();
 return JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,ptr,core.plan_draft_len())));
}
export function planAnchors(p:Record<string,unknown>){
 const number=(x:unknown)=>typeof x==='number'?x:NaN;
 return Boolean(wasm().plan_anchors(Object.keys(p).length,number(p.time1),number(p.price1),number(p.time2),number(p.price2)));
}

export type HistorySource='bars'|'daily';
type HistoryEffect={html:string;cancel?:HistorySource;request?:{path:string;token:number;source:HistorySource}};
export function createPlanHistory(){
 const core=browserInstance() as unknown as Engine;
 return (event:string,fields:Record<string,unknown>={})=>
  dispatch<HistoryEffect|null>(core,'history',{event,...fields});
}

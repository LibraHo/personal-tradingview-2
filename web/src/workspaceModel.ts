import {browserInstance} from './browserModel';

type Core={
  memory:WebAssembly.Memory;
  workspace_input(len:number):number;
  workspace_loaded(revision:number,saved:boolean):void;
  workspace_save_delay():number;
  workspace_begin():number;
  workspace_commit(revision:number,remote:boolean):void;
  workspace_failed():number;
  workspace_retry():void;
  workspace_poll(hidden:boolean,dragging:boolean):number;
  workspace_receive(revision:number):boolean;
  workspace_view():number;
  workspace_size():number;
};
const encoder=new TextEncoder(),decoder=new TextDecoder();
function write(core:Core,raw:string){
  const bytes=encoder.encode(raw);
  const input=core.workspace_input(bytes.length);
  new Uint8Array(core.memory.buffer,input,bytes.length).set(bytes);
}
let shared:Core;
export function workspaceView<T>(event:string,data:object):T{
  shared??=browserInstance() as unknown as Core;
  write(shared,JSON.stringify({...data,event}));
  const output=shared.workspace_view();
  return JSON.parse(decoder.decode(new Uint8Array(shared.memory.buffer,output,shared.workspace_size())));
}
type Mode='all'|'regular'|'extended';
export function workspaceEntry<P extends string>(search:string,secure:boolean,periods:P[]){
  const query=new URLSearchParams(search);
  const fields=Object.fromEntries(['symbol','period','mode','view','settings','strategy','intent','analysis'].map(key=>[key,query.get(key)]));
  const entry=workspaceView<{
    view:'chart'|'desk'|'paper'|'review'|'api'|'scanner';strategies:boolean;
    settings:'appearance'|'indicators'|'cache'|'connection'|'agents'|'notifications'|null;
    dock:boolean;symbol:string;product:'stocks'|'options';
    link:null|{symbol:string;period:P;mode:Mode;analysis:boolean};
  }>('entry',{...fields,secure,periods});
  if(fields.view==='radar'||fields.view==='emotion')return {...entry,view:'radar' as const};
  if(fields.settings==='cache'||fields.settings==='agents'||fields.settings==='notifications'||fields.settings==='connection')return {...entry,settings:fields.settings} as const;
  return fields.settings==='api'?{...entry,settings:'api' as const}:entry;
}
export function marketDisplay(market:string,raw?:{layout?:number;mode?:Mode}){
  return workspaceView<{layout:number;mode:Mode}>('market',{market,layout:raw?.layout,mode:raw?.mode});
}
export function analysisMode(symbol:string,period:string,mode:Mode){
  return workspaceView<Mode>('mode',{symbol,period,mode});
}
type Drawing={id?:string};
type Batch={horizontal:Drawing[];trends:Drawing[];fibos:Drawing[]};
export function drawingSelection(current:Batch,batch:Batch){
  const ids=(b:Batch)=>Object.fromEntries(Object.entries(b).map(([k,rows])=>[k,rows.map((r:Drawing)=>r.id)]));
  return workspaceView<Record<keyof Batch,number[]>|null>('append',{current:ids(current),batch:ids(batch)});
}

export function createWorkspaceSync(){
  const core=browserInstance() as unknown as Core;
  return {
    loaded(payload:string,revision:number,groupsSaved:boolean){
      write(core,payload);
      core.workspace_loaded(revision,groupsSaved);
    },
    delay(payload:string){write(core,payload);return core.workspace_save_delay()},
    begin(payload:string){write(core,payload);return core.workspace_begin()},
    commit(revision:number,merged?:string){
      if(merged!==undefined)write(core,merged);
      core.workspace_commit(Number.isInteger(revision)?revision:NaN,merged!==undefined);
    },
    failed:()=>core.workspace_failed(),
    retry:()=>core.workspace_retry(),
    poll(payload:string,hidden:boolean,dragging:boolean){
      write(core,payload);
      return core.workspace_poll(hidden,dragging);
    },
    receive(payload:string,revision:number){
      if(!Number.isInteger(revision))return false;
      write(core,payload);
      return !!core.workspace_receive(revision);
    },
  };
}

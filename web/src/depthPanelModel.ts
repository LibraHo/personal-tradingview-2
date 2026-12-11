import {browserInstance} from './browserModel';

export type DepthLevel={side:'buy'|'sell';price:number;qty:number;amount:number;cached?:boolean};
export type DepthSettings={enabled:boolean;amount:number;qty:number;count:number;cached:boolean};
type Book={active:boolean;levels:DepthLevel[]};
type Core={
 memory:WebAssembly.Memory;
 depth_panel_input(bytes:number):number;
 depth_panel_render(shell:boolean):number;
 depth_panel_size():number;
 depth_settings_event(flags:number,event:number):number;
 depth_settings_idle(flags:number):boolean;
 depth_lines_begin(enabled:boolean,hidden:boolean,active:boolean,cached:boolean,amount:number,qty:number,count:number):boolean;
 depth_lines_level(index:number,side:number,amount:number,qty:number):void;
 depth_lines_finish():number;
 depth_lines_index(index:number):number;
};
let engine:Core;
const core=()=>engine??=browserInstance() as unknown as Core;

export const enum DepthEvent {Subscribe, ReadOk, ReadError, Patch, Save, SaveOk, SaveError}
export const enum DepthAction {None, Read, Remote, Local, Changed, Write, Retry, Saved, Failed}

export function depthPreferenceState(){
 let flags=0;
 return {
  event(event:DepthEvent):DepthAction{
   const next=core().depth_settings_event(flags,event);
   flags=next>>>8;
   return next & 255;
  },
  idle:()=>core().depth_settings_idle(flags),
 };
}

export function chartDepthLines(settings:DepthSettings,hidden:boolean,book:Book|null):DepthLevel[]{
 const wasm=core();
 if(!book||!wasm.depth_lines_begin(!!settings.enabled,hidden,!!book.active,!!settings.cached,
                                  Number(settings.amount),Number(settings.qty),Number(settings.count)))return [];
 book.levels.forEach((row,i)=>wasm.depth_lines_level(i,row.side==='buy'?0:row.side==='sell'?1:2,Number(row.amount),Number(row.qty)));
 const length=wasm.depth_lines_finish();
 return Array.from({length},(_,i)=>({...book.levels[wasm.depth_lines_index(i)],cached:!book.active}));
}

const encoder=new TextEncoder(),decoder=new TextDecoder();
export function depthPanelHtml(payload?:unknown){
 const wasm=core();
 if(payload!==undefined){
  const bytes=encoder.encode(JSON.stringify(payload)),ptr=wasm.depth_panel_input(bytes.length);
  new Uint8Array(wasm.memory.buffer,ptr,bytes.length).set(bytes);
 }
 const ptr=wasm.depth_panel_render(payload===undefined);
 return decoder.decode(new Uint8Array(wasm.memory.buffer,ptr,wasm.depth_panel_size()));
}

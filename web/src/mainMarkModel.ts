import {browserInstance} from './browserModel';

export type MarkMode = 'off'|'arrow'|'candle';
export type Mark = {key:string;label:string;up:boolean;color:string;mode:MarkMode};
type Filter = [string,'goldenBelow'|'deadAbove',string];
type Panel = {rows:Mark[];filters:Filter[];clear:string[];note:string};
type Engine = {memory:WebAssembly.Memory; main_mark_catalog():number; main_mark_catalog_size():number;
               main_mark_threshold(value:number,golden:boolean):number};
let instance:Engine, panels:Map<string,Panel>;
const empty:Panel={rows:[],filters:[],clear:[],note:''};
function engine(){return instance??=browserInstance() as unknown as Engine}
export function markPanel(name:string):Panel{
  if(!panels){
    const e=engine(),pointer=e.main_mark_catalog(),size=e.main_mark_catalog_size();
    const bytes=new Uint8Array(e.memory.buffer,pointer,size);
    panels=new Map(JSON.parse(new TextDecoder().decode(bytes)));
  }
  return panels.get(name)??empty;
}
export function markThreshold(value:unknown,golden:boolean){
  return engine().main_mark_threshold(typeof value==='number'?value:NaN,golden);
}

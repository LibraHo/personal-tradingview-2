import {browserInstance} from './browserModel';

type Engine={
 memory:WebAssembly.Memory;
 parameter_input(size:number):number;
 parameter_event():number;
 parameter_output():number;
};
let instance:Engine;
const encoder=new TextEncoder(),decoder=new TextDecoder();
function view<T>(op:string,data:object={}){
 const engine=instance??=browserInstance() as unknown as Engine;
 const bytes=encoder.encode(JSON.stringify({op,...data}));
 const address=engine.parameter_input(bytes.length);
 new Uint8Array(engine.memory.buffer,address,bytes.length).set(bytes);
 const length=engine.parameter_event();
 return JSON.parse(decoder.decode(new Uint8Array(engine.memory.buffer,engine.parameter_output(),length))) as T;
}
type Bounds={min:number;max:number;step:number};
type Field={key:string;label:string;fallback:number}&Bounds;
type Group={name:string;keys:string[];labels:string[]};
type ErrorMessage={error:string};
const catalog=view<{fields:Record<string,Field>;defaults:Record<string,[string,unknown][]>;
 sixPulseGroups:Group[];lists:string[];presets:number[][];lineWidths:number[]}>('catalog');
export const {fields,sixPulseGroups,lists,presets,lineWidths}=catalog;
export const standardDefaults=Object.fromEntries(Object.entries(catalog.defaults).map(([key,pairs])=>[key,Object.fromEntries(pairs)]));
export function editableParameters(params:string):Record<string,any>{
 try{
  const value=JSON.parse(params);
  if(value&&typeof value==='object'&&!Array.isArray(value))return value;
 }catch{/* Retain the raw JSON editor when a legacy parameter is malformed. */}
 return {};
}
export function numberEdit(name:string,key:string,text:string,params:Record<string,unknown>){
 return view<ErrorMessage|{value:number}>('number',{name,key,value:Number(text),
  fast:key==='slow'?Number(params.fast):undefined,slow:key==='fast'?Number(params.slow):undefined});
}
export function periodEdit(text:string|number[],params:Record<string,unknown>){
 const values=typeof text==='string'?text.split(/[,，\s]+/).filter(Boolean).map(Number):text;
 const result=view<ErrorMessage|{value:number[];remove:string}>('periods',{values});
 if('error' in result)return result;
 const next:Record<string,unknown>={...params,periods:result.value};
 delete next[result.remove];
 return {params:JSON.stringify(next)};
}
type Advanced={key:string;label:string;value:number;min?:number;max?:number;step?:number};
export function advancedForm(name:string,fields:Advanced[],current:Record<string,unknown>){
 const rows=fields.map(f=>({...f,current:Number(current[f.key]??f.value)}));
 const form=view<{fields:Bounds[];customized:boolean;sixPulse:boolean}>('advanced',{name,fields:rows});
 return {...form,fields:rows.map((f,i)=>({...f,...form.fields[i]}))};
}
type Votes={enabled:string[];enter:number;leave:number};
export function toggleVote(cfg:Votes,name:string){
 return view<ErrorMessage|{value:{enabled:string[];enterReds:number;exitGreens:number}}>('toggle',{...cfg,name});
}

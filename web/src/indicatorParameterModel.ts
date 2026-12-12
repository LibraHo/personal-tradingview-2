import {browserInstance} from './browserModel';

type Engine={
 memory:WebAssembly.Memory;
 parameter_input(size:number):number;
 parameter_event():number;
 parameter_output():number;
 chart_period(value:number):number;
 chart_factor(value:number):number;
 chart_macd_period(index:number,value:number):number;
 chart_bbi_period(value:number):number;
};
const instance=browserInstance() as unknown as Engine;
const encoder=new TextEncoder(),decoder=new TextDecoder();
function view<T>(op:string,data:object={}){
 const engine=instance;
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
const catalog=view<{advancedFields:Record<string,Advanced[]>;fields:Record<string,Field>;defaults:Record<string,[string,unknown][]>;
 sixPulseGroups:Group[];lists:string[];presets:number[][];lineWidths:number[]}>('catalog');
export const {advancedFields,fields,sixPulseGroups,lists,presets,lineWidths}=catalog;
export const standardDefaults=Object.fromEntries(Object.entries(catalog.defaults).map(([key,pairs])=>[key,Object.fromEntries(pairs)]));
// The catalog is initialized above. Keep chart defaults independent of edits
// to the arrays exposed to the settings controls.
const bbiDefaults = (standardDefaults.BBI.periods as number[]).slice();
export const chartPeriod=(value:unknown)=>instance.chart_period(Number(value));
export const chartFactor=(value:unknown)=>instance.chart_factor(Number(value));
export function chartMacd(p:Record<string,unknown>):[number,number,number] {
 return [instance.chart_macd_period(0,Number(p.fast)),instance.chart_macd_period(1,Number(p.slow)),
   instance.chart_macd_period(2,Number(p.signal))];
}
export function chartBbi(periods:unknown){
 const list = (periods || bbiDefaults) as unknown[];
 return list.map(value=>instance.chart_bbi_period(Number(value)));
}
export const vwapColumn=(reset:unknown)=>view<'trade_date'|'session_date'|null>(
 'vwap_column',{reset:typeof reset==='string'?reset:undefined});

export function editableParameters(params:string):Record<string,any>{
 try{
  const value=JSON.parse(params);
  if(value&&typeof value==='object'&&!Array.isArray(value))return value;
 }catch{/* Retain the raw JSON editor when a legacy parameter is malformed. */}
 return {};
}
type OpeningOptions = {
 width:number; style:number; extend:'regular'|'day'; showHigh:boolean; showLow:boolean; showLabels:boolean;
};
export function openingRangeOptions(raw:string){
 const params=JSON.parse(raw, (key,value) =>
  (key==='lineWidth'||key==='lineStyle') && typeof value==='number' && !Number.isFinite(value) ? 'invalid' : value);
 const result=view<OpeningOptions|ErrorMessage>('opening',{params});
 if('error' in result)throw Error(result.error);
 return result;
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

// Keep unsupported JS values distinct from absent fields. Only known keys
// cross the WASM boundary; the original JSON remains the edit source.
export function advancedValues(name:string,input:Record<string,unknown>,empty=false){
 const fields=advancedFields[name]??[];
 const numbers:Record<string,number|null>={};
 for(const {key} of fields){
  if(Object.hasOwn(input,key)){
   const v=input[key];numbers[key]=typeof v==='number'?v:null;
  }
 }
 const result=view<ErrorMessage|{values:Record<string,number>}>('validate_advanced',{name,input:numbers,empty});
 if('error' in result)throw Error(result.error);
 // Preserve the catalog's order and the original signed zero for bufferRate.
 return Object.fromEntries(fields.map(({key})=>[key,numbers[key]??result.values[key]]));
}

export function signalSettings(input:Record<string,unknown>){
 const values:Record<string,unknown>={};
 for(const key of ['enterReds','exitGreens','enabled','confirm']){
  if(!Object.hasOwn(input,key))continue;
  const v=input[key];
  if(key==='enabled')values[key]=Array.isArray(v)?v.map(s=>typeof s==='string'&&/^[A-Z]+$/.test(s)?s:null):null;
  else if(key==='confirm')values[key]=typeof v==='string'&&/^[a-z_]+$/.test(v)?v:null;
  else values[key]=typeof v==='number'?v:null;
 }
 const result=view<ErrorMessage|(Votes&{confirm:string})>('signal_settings',values);
 if('error' in result)throw Error(result.error);
 return result;
}

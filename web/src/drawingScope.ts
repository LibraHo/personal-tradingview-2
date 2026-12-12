import {browserInstance} from './browserModel';
import type {DrawingStyle} from './drawingTools';

type Drawing=DrawingStyle & {id?:string};
type TextUnits=number[];
type Entry={index:number;set?:TextUnits|null};
type Kernel={
 memory:WebAssembly.Memory;
 drawing_scope_input(size:number):number;
 drawing_scope_run(edit:boolean):number;
 drawing_scope_len():number;
};
const encoder=new TextEncoder(),decoder=new TextDecoder();
let kernel:Kernel;
function units(text:string):TextUnits {
 const encoded=new Array<number>(text.length);
 for(let i=0;i<text.length;i++)encoded[i]=text.charCodeAt(i);
 return encoded;
}
function string(units:TextUnits){
 let out='';
 for(let i=0;i<units.length;i+=4096)out+=String.fromCharCode(...units.slice(i,i+4096));
 return out;
}

function project<T extends Drawing>(buckets:[string,T[]][],symbol:string,period:string,edits?:T[]){
 kernel??=browserInstance() as unknown as Kernel;
 const rows:T[]=[];
 function entry(row:T){
  const index=rows.length;
  rows.push(row);
  return [index,row.id===undefined?null:units(row.id),row.timeframeScope==='all'];
 }
 const data={symbol:units(symbol),period:units(period),
  buckets:buckets.map(([key,values])=>[units(key),values.map(entry)]),edits:(edits??[]).map(entry)};
 const bytes=encoder.encode(JSON.stringify(data));
 const ptr=kernel.drawing_scope_input(bytes.length);
 new Uint8Array(kernel.memory.buffer,ptr,bytes.length).set(bytes);
 const result=kernel.drawing_scope_run(edits!==undefined);
 const value=JSON.parse(decoder.decode(new Uint8Array(kernel.memory.buffer,result,kernel.drawing_scope_len())));
 function materialize(e:Entry):T{
  return e.set===undefined?rows[e.index]:{...rows[e.index],id:e.set===null?undefined:string(e.set)};
 }
 return {value,materialize};
}
export function drawingsForPeriod<T extends Drawing>(records:Record<string,T[]>,symbol:string,period:string):T[]{
 const prefix=symbol+':',key=prefix+period;
 const sources=Object.entries(records).filter(([source])=>source.startsWith(prefix));
 if(!sources.some(([source])=>source!==key))return [...(records[key]??[])];
 const {value,materialize}=project(sources,symbol,period);
 return (value as Entry[]).map(materialize);
}
export function updateDrawingRecords<T extends Drawing>(records:Record<string,T[]>,symbol:string,period:string,rows:T[]):Record<string,T[]>{
 const {value,materialize}=project(Object.entries(records),symbol,period,rows);
 if(value===null)return records;
 return Object.fromEntries((value as [TextUnits,Entry[]][]).map(([key,items])=>[string(key),items.map(materialize)]));
}

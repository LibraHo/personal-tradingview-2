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
function projectPeriod<T extends Drawing>(records:Record<string,T[]>,symbol:string,period:string):T[]{
 const prefix=symbol+':',key=prefix+period;
 const sources=Object.entries(records).filter(([source])=>source.startsWith(prefix));
 if(!sources.some(([source])=>source!==key))return [...(records[key]??[])];
 const {value,materialize}=project(sources,symbol,period);
 return (value as Entry[]).map(materialize);
}
function updatePeriod<T extends Drawing>(records:Record<string,T[]>,symbol:string,period:string,rows:T[]):Record<string,T[]>{
 const {value,materialize}=project(Object.entries(records),symbol,period,rows);
 if(value===null)return records;
 return Object.fromEntries((value as [TextUnits,Entry[]][]).map(([key,items])=>[string(key),items.map(materialize)]));
}

const uid=()=>Array.from(crypto.getRandomValues(new Uint32Array(2)),v=>v.toString(36)).join('-');
const grouped=(id?:string)=>/^grp\.[a-z0-9-]+\./.test(id??'');

// Selected periods use linked local records so the NAS drawing API and the chart
// see the same objects, even on clients that only understand current/all.
export function drawingsForPeriod<T extends Drawing>(records:Record<string,T[]>,symbol:string,period:string):T[]{
 const view=projectPeriod(records,symbol,period);
 return view.map(row=>{
  if(!grouped(row.id))return row;
  const periods=Object.keys(records).filter(key=>key.startsWith(symbol+':')&&records[key].some(v=>v.id===row.id))
    .map(key=>key.slice(symbol.length+1));
  return {...row,periods};
 });
}

export function updateDrawingRecords<T extends Drawing>(records:Record<string,T[]>,symbol:string,period:string,rows:T[]):Record<string,T[]>{
 const key=symbol+':'+period;
 const prior=new Set((records[key]??[]).filter(row=>grouped(row.id)).map(row=>row.id));
 if(!prior.size&&!rows.some(row=>row.periods?.length))return updatePeriod(records,symbol,period,rows);
 const next=updatePeriod(records,symbol,period,rows);
 if(next===records)return records;
 const edited=(next[key]??[]).filter(row=>row.periods?.length||grouped(row.id));
 for(const k of Object.keys(next)){
  if(k.startsWith(symbol+':'))next[k]=next[k].filter(row=>!prior.has(row.id)&&!(k===key&&edited.includes(row)));
 }
 for(const row of edited){
  const {periods,...rest}=row;
  const targets=row.timeframeScope==='all'||!periods?.length?[period]:[...new Set(periods)];
  let id=row.id??'line';
  if(targets.length>1&&!grouped(id))id=('grp.'+uid()+'.'+id).slice(0,128);
  if(targets.length===1&&grouped(id))id=id.replace(/^grp\.[a-z0-9-]+\./,'');
  if(targets.length===1&&next[symbol+':'+targets[0]]?.some(v=>v.id===id))id='copy-'+uid()+'.'+id.slice(0,100);
  for(const target of targets){
   const bucket=next[symbol+':'+target]??=[];
   if(bucket.length>=100)return records;
   if(bucket.some(r=>r.id===id))return records;
   bucket.push({...rest,id} as T);
  }
 }
 return next;
}

import type {Indicator} from './indicators';
import {workspaceView} from './workspaceModel';

export type Templates=Record<string,Indicator[]>;
export function readTemplates(raw:unknown,normalize:(rows:Indicator[])=>Indicator[]):Templates{
 const valid=!!raw&&typeof raw==='object'&&!Array.isArray(raw);
 const entries=valid?Object.entries(raw as Record<string,unknown>):[];
 const result=workspaceView<{error:string}|{accepted:number[]}>('templates',{
  op:'read',valid,lists:entries.map(([,value])=>Array.isArray(value)),
 });
 if('error' in result)throw Error(result.error);
 return Object.fromEntries(result.accepted.map(index=>{
  const [key,rows]=entries[index];
  return [key,normalize(rows as Indicator[])];
 }));
}

export function templateUpdate(templates:Templates,name:string,rows:Indicator[],ready:boolean,saving:boolean){
 const units=Array.from({length:name.length},(_,i)=>name.charCodeAt(i));
 const span=workspaceView<[number,number]|null>('templates',{op:'save',ready,saving,name:units});
 return span?{...templates,[name.slice(...span)]:rows}:null;
}
export async function putTemplates(next:Templates){
 const response=await fetch('/api/settings/templates',{
  method:'PUT',headers:{'Content-Type':'application/json'},body:JSON.stringify({value:next}),
 });
 const result=await response.json().catch(()=>null);
 const ack=workspaceView<{commit:true}|{commit:false;error:string}>('templates',{
  op:'ack',ok:response.ok,saved:result?.ok,status:response.status,detail:result?.detail,
 });
 if(!ack.commit)throw Error(ack.error);
 return next;
}

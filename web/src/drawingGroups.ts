import {workspaceView} from './workspaceModel';
import type {DrawingKind,DrawingStyle,DrawingPoint} from './drawingTools';
import type {AnalysisDrawingBatch} from './AnalysisDrawings';
export type Folder={id:string;name:string;keys:string[]};
type Item=DrawingStyle&{id?:string;points?:DrawingPoint[]};
const fields={horizontal:'drawings',trend:'trends',fib:'fibos',measure:'measures'} as const;
type Store=Record<typeof fields[DrawingKind],Record<string,Item[]>>&{drawingFolders?:Record<string,Folder[]>};
type Summary={periods:string[];all?:boolean;start?:number;end?:number};
type Plan={folders:Folder[];summaries:Summary[];members:[string,string][];remove:number[]};
export type GroupAction={op:'move'|'create'|'rename'|'dissolve'|'delete'|'sync';target:string;name?:string;key?:string;run?:string};
export const folderId=()=>Array.from(crypto.getRandomValues(new Uint32Array(2)),n=>n.toString(36).padStart(7,'0')).join('');
function collect(w:Store,symbol:string){
 const prefix=symbol+':';
 return (Object.keys(fields) as DrawingKind[]).flatMap(kind=>Object.entries(w[fields[kind]]).filter(([k])=>k.startsWith(prefix))
  .flatMap(([k,rows])=>rows.map((row,index)=>({kind,period:k.slice(prefix.length),id:row.id,index,
    times:row.points?.map(p=>p.time),all:row.timeframeScope==='all'}))));
}
function plan(w:Store,symbol:string,action?:GroupAction,before?:Store){
 const rows=collect(w,symbol);
 const result=workspaceView<Plan>('drawing_groups',{rows,folders:w.drawingFolders?.[symbol]??[],...action,before:before&&collect(before,symbol)});
 return {rows,...result};
}
export function groupView(w:Store,symbol:string,period:string){
 if(!w.drawingFolders?.[symbol]?.length)return {symbol,folders:[] as (Folder&Summary)[],member:(_kind:DrawingKind,_id:string):[string,string]|undefined=>undefined};
 const {rows,folders,summaries,members}=plan(w,symbol);
 const lookup=new Map<string,[string,string]>();
 rows.forEach((r,i)=>{
  if(r.period===period||r.all)lookup.set(r.kind+(r.period===period?'':'@'+symbol+':'+r.period+'@')+r.id,members[i]);
 });
 return {symbol,folders:folders.map((f,i)=>({...f,...summaries[i]})),member:(kind:DrawingKind,id:string)=>lookup.get(kind+id)};
}
export type GroupView=ReturnType<typeof groupView>;
export type GroupProps={groupView:GroupView;onGroup:(action:GroupAction)=>void};
export function changeGroup<T extends Store>(w:T,symbol:string,action:GroupAction,before?:T):T{
 const {rows,folders,remove}=plan(w,symbol,action,before);
 const next={...w,drawingFolders:{...w.drawingFolders,[symbol]:folders}};
 const edits=new Map<string,Set<number>>();
 for(const index of remove){
   const {kind,period,index:i}=rows[index],field=fields[kind],bucket=symbol+':'+period;
   const key=field+'@'+bucket;
   if(!edits.has(key))edits.set(key,new Set());
   edits.get(key)!.add(i);
 }
 for(const [key,indices] of edits){
   const [field,bucket]=key.split('@') as [typeof fields[DrawingKind],string];
   Object.assign(next,{[field]:{...next[field],[bucket]:w[field][bucket].filter((_,i)=>!indices.has(i))}});
 }
 return next;
}
// Bulk deletion removes the folder definitions too, including empty folders.
export function clearSymbolDrawings<T extends Store>(w:T,symbol:string):T {
 const drawingFolders={...w.drawingFolders};
 delete drawingFolders[symbol];
 const keep=(records:Record<string,Item[]>)=>Object.fromEntries(
   Object.entries(records).filter(([key])=>!key.startsWith(symbol+':'))
 );
 return {...w,drawingFolders,drawings:keep(w.drawings),trends:keep(w.trends),
   fibos:keep(w.fibos),measures:keep(w.measures)};
}
export function syncGroups<T extends Store>(w:T,symbol:string,patch:Partial<T>):T{
 const next={...w,...patch};
 return w.drawingFolders?.[symbol]?.length?changeGroup(next,symbol,{op:'sync',target:''},w):next;
}
export function stampBatch(batch:AnalysisDrawingBatch,run:string):AnalysisDrawingBatch {
 function stamp<T extends Item>(row:T){
   const id=(row.id||'').replace(/^(note-[a-zA-Z0-9_-]+\.)?/,(prefix)=>prefix+run);
   if(id.length+(row.periods?.length?20:0)>128)throw Error('画线标识过长，无法安全保存。');
   return {...row,id};
 }
 return {horizontal:batch.horizontal.map(stamp),trends:batch.trends.map(stamp),fibos:batch.fibos.map(stamp)};
}

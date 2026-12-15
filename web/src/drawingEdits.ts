import {noteId,textNote,zoneKind} from './drawingNames';
import {workspaceView} from './workspaceModel';
import type {DrawingKind,DrawingSelection,FibDrawing,HorizontalDrawing,MeasureDrawing,TrendDrawing} from './drawingTools';

type Layers={horizontal:HorizontalDrawing[];trend:TrendDrawing[];fib:FibDrawing[];measure:MeasureDrawing[]};
export type DrawingSnapshot=Layers&{hidden:boolean};
type Copy={ [K in DrawingKind]:{kind:K;item:Layers[K][number]} }[DrawingKind];
export type DrawingClipboard={symbol:string;copy:Copy;count:number}|null;
type Writes={ [K in keyof DrawingSnapshot]:(rows:DrawingSnapshot[K])=>void };
type Callbacks=Writes&{
 history:(snapshot:DrawingSnapshot|null)=>void;clear:()=>void;issue:(message:string)=>void;
};
type Step={write:keyof DrawingSnapshot}|{issue:string}|{clear:true}|{forget:true}|{record:true};
function edit<T>(op:string,data:object){
 return workspaceView<T>('drawing_edits',{op,...data});
}
function membership(rows:Layers[DrawingKind]){
 return rows.map(row=>[row.id?.startsWith('@')===true,row.timeframeScope==='all']);
}

export function drawingEdits(current:DrawingSnapshot,callbacks:Callbacks){
 function apply(steps:Step[],values:DrawingSnapshot){
  let written=false;
  const writes:Writes=callbacks;
  function write<K extends keyof DrawingSnapshot>(key:K){
   writes[key](values[key]);
  }
  for(const step of steps){
   if('write' in step){write(step.write);written=true}
   else if('issue' in step)callbacks.issue(step.issue);
   else if('clear' in step)callbacks.clear();
   else if('record' in step)callbacks.history(current);
   else callbacks.history(null);
  }
  return written;
 }
 function save<K extends DrawingKind>(kind:K,rows:Layers[K],pattern=false){
  return apply(edit<Step[]>('save',{kind,rows:membership(rows),pattern}),{...current,[kind]:rows});
 }
 function visibility(hidden:boolean){
  apply(edit<Step[]>('visibility',{hidden}),{...current,hidden});
 }
 function undo(snapshot:DrawingSnapshot|null){
  const rows=snapshot&&{horizontal:membership(snapshot.horizontal),trend:membership(snapshot.trend),fib:membership(snapshot.fib)};
  apply(edit<Step[]>('undo',{available:!!snapshot,rows}),snapshot??current);
 }
 function remove(selection:DrawingSelection){
  const {kind,id}=selection,rows=current[kind];
  const keep=edit<number[]>('delete',{matches:rows.map(row=>row.id===id)});
  save(kind,keep.map(i=>rows[i]) as Layers[typeof kind]);
  callbacks.clear();
 }
 return {save,visibility,undo,remove};
}

export function copyDrawingRow(current:DrawingSnapshot,selection:DrawingSelection|null,symbol:string):DrawingClipboard{
 if(!selection)return null;
 const {kind,id}=selection,rows=current[kind];
 const index=edit<number|null>('copy',{matches:rows.map(row=>row.id===id)});
 if(index===null)return null;
 return {symbol,copy:structuredClone({kind,item:rows[index]}) as Copy,count:0};
}

type Projection={priceToCoordinate(price:number):number|null;coordinateToPrice(y:number):number|null};
type Paste={error:string}|{dy:number;count:number};
export function pasteDrawingRow(current:DrawingSnapshot,clip:DrawingClipboard,symbol:string,
 candle:Projection|null,ready:boolean,newId:()=>string,issue:(message:string)=>void){
 if(!clip||!candle)return null;
 const {copy}=clip;
 const plan=edit<Paste|null>('paste',{same:clip.symbol===symbol,ready,count:clip.count,rows:membership(current[copy.kind])});
 if(!plan)return null;
 const rawId=newId(),source=copy.item.id??'';
 const zone=zoneKind(source),note=textNote(source);
 const id=note?noteId(rawId,note)??rawId:zone?'zone-'+zone+'-'+rawId:(source.match(/parallel\.[-0-9_e+]+\./)?.[0]??'')+rawId;
 if('error' in plan){issue(plan.error);return null}
 issue('');
 const prices=copy.kind==='horizontal'?[copy.item.price]:copy.item.points.map(p=>p.price);
 const y=candle.priceToCoordinate(prices[0]);
 const next=y===null?null:candle.coordinateToPrice(y+plan.dy);
 const shifted=edit<number[]>('shift',{prices,next,count:plan.count});
 const item=copy.kind==='horizontal'?{...copy.item,id,price:shifted[0]}:
  {...copy.item,id,points:copy.item.points.map((p,i)=>({...p,price:shifted[i]}))};
 const rows=[...current[copy.kind],item] as Layers[DrawingKind];
 return {rows,selection:{kind:copy.kind,id},clipboard:{...clip,count:plan.count}};
}

type Point=import('./drawingTools').DrawingPoint;
import {browserInstance} from './browserModel';
type PointerKernel={
 drag_begin(pointer:number,x:number,y:number):number;
 drag_move(id:number,pointer:number,x:number,y:number,width:number,height:number):boolean;
 drag_coord(id:number,y:boolean):number;
 drag_end(id:number,commit:boolean,t:number,p:number,nt:number,np:number):boolean;
 inside_chart(x:number,y:number,w:number,h:number):boolean;
 drawing_tap(dx:number,dy:number):boolean;
};
export const pointerKernel=browserInstance() as unknown as PointerKernel;
export const zoneStyle=(tool:string)=>edit<{prefix:string;color?:string}>('zoneStyle',{tool});
type Tool='text'|'center'|'band'|'channel'|'horizontal'|'trend'|'fib'|'measureTime'|'measurePrice'|import('./patternTools').Pattern;
type Grid={logical:number|null;first:number;last:number;lastIndex:number;step:number};
type Click=
 | {action:'issue';message:string}
 | {action:'anchor';point:Point;finish:boolean}
 | {action:'start';point:Point}
 | {action:'horizontal';price:number}
 | {action:'measure';axis:MeasureDrawing['axis'];end:Point}
 | {action:'trend'|'fib';end:Point};

export function drawingAction(tool:Tool,price:number|null,time:number|null,start:Point|null,
 anchors:Point[]=[],grid?:Grid,preview=false){
 const rounded=price===null?null:Number(price.toFixed(price>=1?2:4));
 const action=edit<Click|null>('click',{tool,price,rounded,time,start,preview,grid,count:anchors.length,lastTime:anchors.at(-1)?.time});
 if(action&&'end' in action){
  if(!start)return null;
  const points:[Point,Point]=[start,action.end];
  return {...action,points};
 }
 return action;
}

export function canFinishPattern(tool:import('./patternTools').Pattern,count:number){
 return edit<boolean>('can_finish',{tool,count});
}

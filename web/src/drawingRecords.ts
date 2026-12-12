import {workspaceView} from './workspaceModel';
import type {DrawingKind,DrawingPoint} from './drawingTools';

type Selected={index:number;id:number;extend?:'none'|'left'|'right'|'both';axis?:'horizontal'|'vertical';levels?:number[]};
const number=(v:unknown)=>typeof v==='number'?v:undefined;
const word=(v:unknown)=>typeof v==='string'&&/^[a-z]+$/.test(v)?v:undefined;
let capacity:number;

export function selectedDrawings(key:string,items:unknown[],kind:DrawingKind){
 capacity??=workspaceView<number>('drawing_records',{op:'capacity'});
 const tokens=new Map<string,number>(),strings:string[]=[];
 function token(text:string){
  if(!tokens.has(text)){
   tokens.set(text,strings.length);
   strings.push(text);
  }
  return tokens.get(text)!;
 }
 // Send only validation fields. Keep original numbers, string units and style
 // objects in the browser, including signed zero and legacy string IDs.
 const input=items.slice(0,capacity).map((item:any,index)=>{
  const raw=item&&typeof item==='object'&&!Array.isArray(item)?item:{};
  const points=Array.isArray(item)?item:raw.points;
  const price=typeof item==='number'?item:raw.price;
  const id=typeof raw.id==='string'?raw.id:'';
  const row={id:token(id),units:id.length,fallback:token(kind+'-'+key+'-'+index),price:number(price),
   axis:word(raw.axis),extend:word(raw.extend),
   points:Array.isArray(points)&&points.length===2?
    [number(points[0]?.time),number(points[0]?.price),number(points[1]?.time),number(points[1]?.price)]:undefined,
   levels:kind==='fib'&&Array.isArray(raw.levels)?raw.levels.map(number):undefined};
  return {row,raw,price,points:points as DrawingPoint[]};
 });
 const selected=workspaceView<Selected[]>('drawing_records',{kind,rows:input.map(v=>v.row)});
 return selected.map(({index,id,levels,...fields})=>{
  const {raw,price,points}=input[index];
  return {id:strings[id],raw,price,points,fields,
   levels:levels?.map(i=>raw.levels[i] as number)};
 });
}

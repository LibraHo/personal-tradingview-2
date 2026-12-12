import {browserInstance} from './browserModel';
import type {Bar} from './indicators';

type Engine = {
  memory: WebAssembly.Memory;
  chart_feed_input(size:number):number;
  chart_feed_output():number;
  chart_feed_event():number;
  chart_feed_numbers(size:number):number;
  chart_feed_select(mode:number):number;
  chart_feed_indices():number;
  chart_feed_page(cursor:number,next:number,more:number,target:number):number;
};
type Snapshot = {error:string} | {
  first:boolean; changed:boolean; supported:boolean; stale:boolean; warning:string;
  feed:{description:string;basis:string;notice:string}; sync:number|null; revalidate:boolean;
};
type StreamAction = {append?:boolean; reload?:boolean; live?:boolean; error?:string; stale?:boolean; disconnect?:boolean};
const encoder = new TextEncoder(), decoder = new TextDecoder();
const engine = () => browserInstance() as unknown as Engine;

export function createChartFeed(){
  const wasm=engine();
  function event<T>(action:string, fields?:object):T {
    const bytes=encoder.encode(JSON.stringify({action,...fields}));
    const ptr=wasm.chart_feed_input(bytes.length);
    new Uint8Array(wasm.memory.buffer,ptr,bytes.length).set(bytes);
    const size=wasm.chart_feed_event();
    return JSON.parse(decoder.decode(new Uint8Array(wasm.memory.buffer,wasm.chart_feed_output(),size)));
  }
  return {
    reset:(symbol:string,period:string,mode:string,raw:boolean,secure:boolean)=>
      event<void>('reset',{symbol:encodeURIComponent(symbol),period:encodeURIComponent(period),mode:encodeURIComponent(mode),raw,secure}),
    begin:(force:boolean)=>event<{id:number;cached:string;url:string}>('begin',{force}),
    snapshot:(id:number,cache:boolean,meta:object)=>event<Snapshot|null>('snapshot',{id,cache,meta}),
    finish:(id:number)=>event<boolean>('finish',{id}),
    stream:()=>event<string|null>('stream'),
    message:(meta:object)=>event<StreamAction|null>('message',{meta}),
    close:()=>event<number|null>('close'),
    poll:()=>event<boolean>('poll'),
    returnLive:()=>event<void>('return'),
    older:(before:number)=>event<string>('older',{before}),
    window:(target:{from:number;to:number})=>event<string>('window',{...target,now:Math.floor(Date.now()/1000)}),
    validate:(revision:string,window=false,empty=false)=>event<string|null>('validate',{revision,window,empty}),
  };
}

// Shared scratch buffers, used only for synchronous operations.
let scratch:Engine;
function selectBars(rows:Bar[],mode:number):Bar[] {
  scratch??=engine();
  const ptr=scratch.chart_feed_numbers(rows.length);
  const input=new Float64Array(scratch.memory.buffer,ptr,rows.length);
  for(let i=0;i<rows.length;i++){
    const row=rows[i];
    input[i]=mode===0?row.time:row.session==='regular'?1:row.session==='overnight'?2:0;
  }
  const size=scratch.chart_feed_select(mode);
  const indices=new Uint32Array(scratch.memory.buffer,scratch.chart_feed_indices(),size);
  return Array.from(indices,i=>rows[i]);
}
export const mergeBars=(older:Bar[],newer:Bar[])=>selectBars(older.concat(newer),0);
export const sessionBars=(rows:Bar[],mode:string)=>mode==='all'?rows:selectBars(rows,mode==='regular'?1:2);
export function pageProgress(cursor:number,next:number,more:boolean,target?:number){
  scratch??=engine();
  return scratch.chart_feed_page(cursor,next,Number(more),target??NaN);
}

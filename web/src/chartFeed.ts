import {browserInstance} from './browserModel';
import type {Bar} from './indicators';

type Engine = {
  memory: WebAssembly.Memory;
  chart_feed_input(size:number):number;
  chart_feed_output():number;
  chart_feed_event():number;
  chart_feed_numbers(size:number):number;
  chart_feed_select(mode:number):number;
  chart_feed_date_window(utc:number,us:boolean):number;
  chart_feed_extremes(from:number,to:number):number;
  chart_feed_indices():number;
  chart_feed_readout(time:number,outside:boolean,ready:boolean):number;
  chart_feed_align(source:number):number;
  chart_feed_page(cursor:number,next:number,more:number,target:number):number;
};
type Snapshot = {error:string} | {
  first:boolean; changed:boolean; supported:boolean; stale:boolean; warning:string;
  feed:{description:string;basis:string;notice:string}; sync:number|null; revalidate:boolean;
};
type HistoryRange={from:number;to:number};
type HistoryQuery={ready:boolean;target:HistoryRange}|{ready:boolean;before:number|null;more:boolean;jump:boolean};
type HistoryResult={error:string}|{notice:string}|{
  replace:boolean;cursor:number;more:boolean;jump:HistoryRange|null;notice?:string;
};
type StreamAction = {append?:boolean; reload?:boolean; live?:boolean; error?:string; stale?:boolean; disconnect?:boolean};
const encoder = new TextEncoder(), decoder = new TextDecoder();
const engine = () => browserInstance() as unknown as Engine;

function dispatch<T>(wasm:Engine,action:string,fields?:object):T {
    const bytes=encoder.encode(JSON.stringify({action,...fields}));
    const ptr=wasm.chart_feed_input(bytes.length);
    new Uint8Array(wasm.memory.buffer,ptr,bytes.length).set(bytes);
    const size=wasm.chart_feed_event();
    return JSON.parse(decoder.decode(new Uint8Array(wasm.memory.buffer,wasm.chart_feed_output(),size)));
}
export function createChartFeed(){
  const wasm=engine();
  const event=<T>(action:string,fields?:object)=>dispatch<T>(wasm,action,fields);
  let cachedBars:Bar[]|undefined;
  return {
    readout(rows:Bar[],time:number|'outside-grid'|null,ready:boolean){
      if(rows!==cachedBars){
        const ptr=wasm.chart_feed_numbers(rows.length*2);
        const pairs=new Float64Array(wasm.memory.buffer,ptr,rows.length*2);
        for(let i=0;i<rows.length;i++){pairs[2*i]=rows[i].time;pairs[2*i+1]=rows[i].close}
        cachedBars=rows;
      }
      const ptr=wasm.chart_feed_readout(typeof time==='number'?time:NaN,time==='outside-grid',ready);
      const [hoverIndex,quoteIndex,change,projected]=new Float64Array(wasm.memory.buffer,ptr,4);
      return {hoverIndex,quoteIndex,projected:!!projected,quoteChange:Number.isNaN(change)?null:change};
    },
    prepareFormula:(base:object,indicators:object[],now=Date.now())=>
      event<{ticket:number;delay:number;jobs:FormulaJob[]}>('prepareFormula',{base,indicators,now}),
    startFormula:(ticket:number,now=Date.now())=>event<boolean>('startFormula',{ticket,now}),
    finishFormula:(ticket:number)=>event<boolean>('finishFormula',{ticket}),
    cancelFormula:(ticket:number)=>event<boolean>('cancelFormula',{ticket}),
    reset:(symbol:string,period:string,mode:string,raw:boolean,secure:boolean)=>
      event<void>('reset',{symbol:encodeURIComponent(symbol),period:encodeURIComponent(period),mode:encodeURIComponent(mode),raw,secure}),
    begin:(force:boolean)=>event<{id:number;cached:string;url:string}>('begin',{force}),
    snapshot:(id:number,cache:boolean,meta:object)=>event<Snapshot|null>('snapshot',{id,cache,meta}),
    finish:(id:number)=>event<{active:boolean;reload:boolean}>('finish',{id}),
    stream:(waiting=false)=>event<string|null>('stream',{waiting}),
    message:(meta:object)=>event<StreamAction|null>('message',{meta}),
    close:()=>event<number|null>('close'),
    poll:()=>event<boolean>('poll'),
    navigate:(query:HistoryQuery)=>event<{id:number;url:string}|null>('navigate',{...query,now:Math.floor(Date.now()/1000)}),
    page:(id:number,data:{bars:Bar[];series_revision:string;next_before?:number;has_more?:boolean})=>
      event<HistoryResult|null>('page',{id,first:data.bars[0]?.time,revision:data.series_revision,next:Number(data.next_before),more:!!data.has_more}),
    endNavigation:(id:number)=>event<boolean>('endNavigation',{id}),
    cancelNavigation:()=>event<void>('cancelNavigation'),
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

type ChartPlan={
  mode:string;isUS:boolean;daily:boolean;long:boolean;step:number;
  detailed:boolean;sessions:boolean;opening:boolean;indicator:object;
};
export function chartPlan(symbol:string,period:string,mode:string,raw:boolean,contract?:boolean){
  return dispatch<ChartPlan>(scratch??=engine(),'plan',{symbol,period,mode,raw,contract});
}
export function openingUpdate(data:{status:string;confirmed_at:number;stale:boolean;error:string}){
  return dispatch<{delay:number;issue:string}>(scratch??=engine(),'opening',{
    status:data.status,confirmed:data.confirmed_at,stale:data.stale,error:data.error,now:Date.now()
  });
}
export function gridAfter(times:unknown,last:number){
  return dispatch<number[]|null>(scratch??=engine(),'grid',{times,last});
}
export function fillWindow(symbol:string,period:string,mode:string,range:{from:number;to:number}){
  return dispatch<string>(scratch??=engine(),'fill',{
    symbol:encodeURIComponent(symbol),period:encodeURIComponent(period),mode:encodeURIComponent(mode),
    ...range,now:Math.floor(Date.now()/1000)
  });
}
type FormulaJob={id:string;body:object}|{id:string;error:string};
export function formulaRequests(base:object,indicators:object[],previous:number){
  return dispatch<{delay:number;jobs:FormulaJob[]}>(scratch??=engine(),'formulas',{base,indicators,previous,now:Date.now()});
}
type Lines=Record<string,(number|null)[]>;
export function alignFormula(bars:Bar[],result:{time:number[];values:Lines}):Lines{
  scratch??=engine();
  const count=result.time.length+bars.length;
  const input=scratch.chart_feed_numbers(count);
  const times=new Float64Array(scratch.memory.buffer,input,count);
  times.set(result.time);
  for(let i=0;i<bars.length;i++)times[result.time.length+i]=bars[i].time;
  const output=scratch.chart_feed_align(result.time.length);
  const indices=new Uint32Array(scratch.memory.buffer,output,bars.length);
  return Object.fromEntries(Object.entries(result.values).map(([key,row])=>[key,Array.from(indices,i=>row[i]??null)]));
}

export function visibleExtremes(bars:Pick<Bar,'time'|'high'|'low'>[],from:number,to:number){
  const wasm=scratch??=engine();
  const ptr=wasm.chart_feed_numbers(bars.length*3);
  const rows=new Float64Array(wasm.memory.buffer,ptr,bars.length*3);
  for(let i=0;i<bars.length;i++){
    rows[3*i]=bars[i].time;
    rows[3*i+1]=bars[i].high;
    rows[3*i+2]=bars[i].low;
  }
  const count=wasm.chart_feed_extremes(from,to);
  return count?{high:rows[0],low:rows[1],count}:null;
}
export function marketDateWindow(date:string,isUS:boolean){
  if(!/^\d{4}-\d{2}-\d{2}$/.test(date))return null;
  const utc=Date.parse(date+'T00:00:00Z');
  if(!Number.isFinite(utc))return null;
  const wasm=scratch??=engine();
  const ptr=wasm.chart_feed_date_window(utc,isUS);
  const [from,to]=new Float64Array(wasm.memory.buffer,ptr,2);
  return {from,to};
}

import {browserInstance} from './browserModel';

export type Tick = {
 sequence: string;
 time: string;
 price: number;
 volume: number;
 direction: string;
};
type Level = {price: number; buy: number; sell: number; neutral: number};
type Bar = {time: string; delta: number; cvd: number; levels: Level[]};
export type Flow = {start: string; last: Tick; cvd: number; bars: Bar[]; gap: boolean};

type FlowEngine = {
 memory: WebAssembly.Memory;
 flow_begin(keep:boolean): void;
 flow_words(length:number): number;
 flow_prior(sequenceLength:number): void;
 flow_tick(sequenceLength:number, price:number, volume:number, side:number, index:number): void;
 flow_select(): number;
 flow_prior_bar(index:number, delta:number): boolean;
 flow_prior_level(price:number, buy:number, sell:number, neutral:number): void;
 flow_finish(cvd:number): number;
 flow_length(): number;
 flow_view_numbers(length:number): number;
 flow_line(): number;
 flow_footprint(): number;
};
let engine: FlowEngine;

function words(engine:FlowEngine,sequence:string,time:string) {
 const count=Math.min(time.length,19);
 const length=sequence.length+count;
 const ptr=engine.flow_words(length);
 const buffer=new Uint16Array(engine.memory.buffer,ptr,length);
 for(let i=0;i<sequence.length;i++)buffer[i]=sequence.charCodeAt(i);
 for(let i=0;i<count;i++)buffer[sequence.length+i]=time.charCodeAt(i);
 return sequence.length;
}

function applySnapshot(engine:FlowEngine, previous:Flow|null, snapshot:Tick[], resident:boolean):Flow|null {
 engine.flow_begin(resident);
 if(previous)engine.flow_prior(words(engine,previous.last.sequence,previous.last.time));
 snapshot.forEach((t,index)=>{
  if(typeof t.sequence!=='string'||typeof t.time!=='string')return;
  engine.flow_tick(words(engine,t.sequence,t.time),t.price,t.volume,t.direction==='BUY'?1:t.direction==='SELL'?2:0,index);
 });
 const merge=engine.flow_select();
 if(merge===0)return previous;
 const base=merge===1?previous:null;
 if(!resident)base?.bars.forEach((bar,i)=>{
  words(engine,'',bar.time);
  if(engine.flow_prior_bar(i,bar.delta)){
   for(const p of bar.levels)engine.flow_prior_level(p.price,p.buy,p.sell,p.neutral);
  }
 });
 const ptr=engine.flow_finish(base?.cvd??0);
 const result=new Float64Array(engine.memory.buffer,ptr,engine.flow_length());
 const [cvd,first,last]=result;
 const bars:Bar[]=[];
 for(let i=3;i<result.length;){
  const origin=result[i++],delta=result[i++],cumulative=result[i++],count=result[i++];
  const old=origin>=0?base!.bars[origin]:null;
  const levels=count<0?old!.levels:[];
  for(let n=0;n<count;n++)levels.push({...old?.levels[n],price:result[i++],buy:result[i++],sell:result[i++],neutral:result[i++]});
  const time=old?old.time:snapshot[-1-origin].time.slice(0,16);
  bars.push({...old,time,delta,cvd:cumulative,levels});
 }
 return {start:base?.start??snapshot[first].time,last:snapshot[last],cvd,bars,gap:merge===2||!!base?.gap};
}

// A caller can replay from any saved state. Mounted panels reuse their own minute index.
export function mergeFlow(previous:Flow|null,snapshot:Tick[]):Flow|null {
 engine ??= browserInstance() as unknown as FlowEngine;
 return applySnapshot(engine,previous,snapshot,false);
}

export function createMarketFlow(){
 const session=browserInstance() as unknown as FlowEngine;
 let current:Flow|null=null;
 return (snapshot:Tick[])=>{
  current=applySnapshot(session,current,snapshot,true);
  return current;
 };
}

export function flowLine(bars:Bar[]) {
 engine ??= browserInstance() as unknown as FlowEngine;
 if(!bars.length)return {points:[],zero:110};
 const ptr=engine.flow_view_numbers(bars.length*2);
 const pairs=new Float64Array(engine.memory.buffer,ptr,bars.length*2);
 bars.forEach((bar,i)=>{
  pairs[i*2]=Number(bar.time.slice(11,13))*60+Number(bar.time.slice(14,16));
  pairs[i*2+1]=bar.cvd;
 });
 const zero=engine.flow_line();
 const points=bars.map((_,i)=>[pairs[i*2],pairs[i*2+1]]);
 return {points,zero};
}

export function footprint(bar:Bar) {
 engine ??= browserInstance() as unknown as FlowEngine;
 const ptr=engine.flow_view_numbers(bar.levels.length*4);
 const numbers=new Float64Array(engine.memory.buffer,ptr,bar.levels.length*4);
 bar.levels.forEach((p,i)=>{numbers.set([p.price,p.buy,p.sell,p.neutral],i*4)});
 const ordered=engine.flow_footprint();
 const indices=new Uint32Array(engine.memory.buffer,ordered,bar.levels.length+1);
 return {levels:bar.levels.map((_,i)=>bar.levels[indices[i]]),poc:bar.levels[indices[bar.levels.length]]};
}

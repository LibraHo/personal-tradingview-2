import {indicatorEngine} from './indicatorMath';

type Side = 'top'|'bottom';
export type MacdStructureEvent = {index:number; side:Side; state:'dull'|'formed'|'cleared'};

function events<T extends string>(count:number, operation:number, states:readonly T[], offset:number,
                                  fill:(rows:Float64Array)=>void) {
 const wasm=indicatorEngine();
 const input=wasm.macd_event_rows(count);
 fill(new Float64Array(wasm.memory.buffer,input,count*3));
 const output=wasm.macd_events(operation);
 const rows=new Uint32Array(wasm.memory.buffer,output,wasm.macd_event_count()*3);
 return Array.from({length:rows.length/3},(_,i)=>({
  index:rows[3*i],side:(rows[3*i+1]===0?'top':'bottom') as Side,state:states[rows[3*i+2]-offset],
 }));
}

export function macdNearCross(hist:readonly (number|null)[]){
 return events(hist.length,2,['nearCross'] as const,4,rows=>{
  for(let i=0;i<hist.length;i++) rows[3*i]=Number.isFinite(hist[i])?hist[i]!:NaN;
 });
}

export function macdCross(hist:readonly (number|null)[],index:number){
 const flags=indicatorEngine().macd_cross(hist[index-1]??NaN,hist[index]??NaN);
 return flags===1?'金叉':flags===2?'死叉':'';
}

function twoDigits(value:number){
 if(value===0)return 0;
 const step=10**(Math.floor(Math.log10(Math.abs(value)))-1);
 return Math.sign(value)*Math.floor(Math.abs(value)/step+1e-10)*step;
}

// Explain only events emitted by the native structure detector. It skips the
// incomplete first wave and compares at most two completed same-side waves.
export function dullEvidence(bars:readonly {close:number}[],dif:number[],hist:number[],events:MacdStructureEvent[]){
 const wanted=new Set(events.filter(e=>e.state==='dull').map(e=>e.index));
 const result=new Map<number,string>();
 if(!wanted.size)return result;
 type Wave={side:number;price:number;level:number};
 const refs=new Map<number,Wave[]>();
 let wave:Wave|undefined,first=true;
 const fmt=(n:number)=>Number(n.toPrecision(8));
 for(let i=0;i<bars.length;i++){
  const side:number=Math.sign(hist[i])||wave?.side||0;
  if(!side)continue;
  const price=side*bars[i].close,level=side*twoDigits(dif[i]);
  if(!wave||side!==wave.side){
   if(wave){
    if(!first)refs.set(wave.side,[wave,...(refs.get(wave.side)??[])].slice(0,2));
    first=false;
   }
   wave={side,price,level};
  }
  wave.price=Math.max(wave.price,price);
  wave.level=Math.max(wave.level,level);
  if(!wanted.has(i))continue;
  let best:Wave|undefined;
  for(const ref of refs.get(side)??[]){
   if(price<=ref.price)break;
   if(wave.level<=ref.level&&(!best||ref.level>best.level))best=ref;
  }
  if(best){
   const top=side>0;
   result.set(i,'收盘 '+fmt(side*price)+(top?' > 前高 ':' < 前低 ')+fmt(side*best.price)+
    (top?' · DIF 峰值 ':' · DIF 谷值 ')+fmt(side*wave.level)+(top?' ≤ ':' ≥ ')+fmt(side*best.level));
  }
 }
 return result;
}

export function macdStructure(bars:readonly {close:number}[],dif:readonly (number|null)[],hist:readonly (number|null)[],strict=false,closedCount=bars.length):MacdStructureEvent[]{
 const count=strict?closedCount:bars.length;
 return events(count,strict?3:0,['dull','formed','cleared'] as const,0,rows=>{
  bars.forEach((bar,i)=>{
   if(i>=count)return;
   const d=dif[i],h=hist[i];
   if(!Number.isFinite(bar.close)||!Number.isFinite(d)||!Number.isFinite(h)){
    rows[3*i]=NaN;
    return;
   }
   rows[3*i]=bar.close;
   rows[3*i+1]=h!;
   rows[3*i+2]=twoDigits(d!);
  });
 });
}

export function macdDivergences(bars:readonly {high:number;low:number}[],dif:readonly (number|null)[]){
 return events(bars.length,1,['divergence'] as const,3,rows=>{
  bars.forEach((bar,i)=>{
   rows[3*i]=Number.isFinite(bar.high)?bar.high:NaN;
   rows[3*i+1]=Number.isFinite(bar.low)?bar.low:NaN;
   rows[3*i+2]=Number.isFinite(dif[i])?dif[i]!:NaN;
  });
 });
}

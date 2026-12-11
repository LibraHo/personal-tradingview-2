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
 const before=hist[index-1],now=hist[index];
 if(before==null||now==null)return '';
 return before<=0&&now>0?'金叉':before>=0&&now<0?'死叉':'';
}

function twoDigits(value:number){
 if(value===0)return 0;
 const step=10**(Math.floor(Math.log10(Math.abs(value)))-1);
 return Math.sign(value)*Math.floor(Math.abs(value)/step+1e-10)*step;
}

export function macdStructure(bars:readonly {close:number}[],dif:readonly (number|null)[],hist:readonly (number|null)[]):MacdStructureEvent[]{
 return events(bars.length,0,['dull','formed','cleared'] as const,0,rows=>{
  bars.forEach((bar,i)=>{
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

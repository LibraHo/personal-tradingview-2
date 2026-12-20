import type {Bar} from './indicators';
import {indicatorEngine,sixPulseLines} from './indicatorMath';
type V=(number|null)[];
export const sixPulseRows=['MACD','KDJ','RSI','LWR','BBI','MTM'] as const;
export function computeSixPulse(bars:Bar[],params:Record<string,number>):Record<string,V>{
  return sixPulseLines(bars,params);
}

type MotionEngine=ReturnType<typeof indicatorEngine>&{
 six_motion_buffer(count:number):number;
 six_motion(relative:boolean):void;
};
type Lines=Record<string,(number|null)[]>;

// Copy flags out of the shared WASM scratch buffer once per data update.
export function sixMotion(bars:Bar[],values:Lines){
 const wasm=indicatorEngine() as MotionEngine;
 const pairs=[['DIFF','DEA'],['K','D'],['RSI1','RSI2'],['LWR1','LWR2'],['','BBI_VALUE'],['MMS','MMM']];
 const flags=new Uint8Array(bars.length);
 const ptr=wasm.six_motion_buffer(bars.length);
 const data=new Float64Array(wasm.memory.buffer,ptr,2*bars.length);
 pairs.forEach(([left,right],j)=>{
  for(let i=0;i<bars.length;i++){
   data[2*i]=(left?values[left]?.[i]:bars[i].close)??NaN;
   data[2*i+1]=values[right]?.[i]??NaN;
  }
  wasm.six_motion(!left);
  for(let i=0;i<bars.length;i++)flags[i]|=data[2*i]<<j;
 });
 return flags;
}

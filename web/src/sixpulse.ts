import type {Bar} from './indicators';
import {sixPulseLines} from './indicatorMath';
type V=(number|null)[];
export const sixPulseRows=['MACD','KDJ','RSI','LWR','BBI','MTM'] as const;
export function smooth(v:V,n:number,exponential=false):V{let last:number|null=null;const alpha=exponential?2/(n+1):1/n;return v.map(x=>{if(x===null)return null;last=last===null?x:last+(x-last)*alpha;return last})}
export function computeSixPulse(bars:Bar[],params:Record<string,number>):Record<string,V>{
  return sixPulseLines(bars,params);
}

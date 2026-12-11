import type {Bar} from './indicators';
import {sixPulseLines} from './indicatorMath';
type V=(number|null)[];
export const sixPulseRows=['MACD','KDJ','RSI','LWR','BBI','MTM'] as const;
export function computeSixPulse(bars:Bar[],params:Record<string,number>):Record<string,V>{
  return sixPulseLines(bars,params);
}

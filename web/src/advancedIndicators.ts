import {advancedLines, aroon, rma} from './indicatorMath';
export {rma};
import type {Bar} from './indicators';
import {signalValues} from './sixpulseSignals';
import {computeSixPulse} from './sixpulse';
import {nineTurnCounts} from './nineTurn';
import {computeMSIGM8} from './msigm8';
import {advancedParams} from './advancedCatalog';
type V=(number|null)[];
export function computeAdvanced(b:Bar[],name:string,input:Record<string,unknown>):Record<string,V>|null{
 const p=advancedParams(name,input);if(!p)return null;
 if(name==='NINE')return nineTurnCounts(b);
 if(name==='MSIGM8')return computeMSIGM8(b,p);
 if(name==='SIXPULSE'||name==='SIXPULSE_SIGNAL'){const values=computeSixPulse(b,p);return name==='SIXPULSE_SIGNAL'?signalValues(values,input):values}
 if(name==='AROON')return {up:aroon(b.map(x=>x.high),p.period,true),down:aroon(b.map(x=>x.low),p.period,false)};
 return advancedLines(b,name,p);
}

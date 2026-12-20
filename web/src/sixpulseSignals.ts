import type {Bar} from './indicators';
import {sixMotion,sixPulseRows} from './sixpulse';
import {signalSettings} from './indicatorParameterModel';
export {signalSettings};
import {sixPulseSignals} from './indicatorMath';
export function signalValues(values:Record<string,(number|null)[]>,input:Record<string,unknown>){
 const {enabled,enter,leave,confirm}=signalSettings(input);
 const signals=sixPulseSignals(enabled.map(name=>values[name]),enter,leave,confirm==='live');
 return {...values,SCORE:signals.REDS,...signals};
}

export const usesMotionVotes=(input:Record<string,unknown>)=>input.voteMode==='motion';

// Only ENTRY and EXIT change on the main chart. Keep color-based marks and
// trial-close levels independent of the user's circle fill and theme.
export function chartPulseVotes(bars:Bar[],values:Record<string,(number|null)[]>,input:Record<string,unknown>){
 if(!usesMotionVotes(input)||!values.DIFF)return values;
 const motion=sixMotion(bars,values);
 const {enabled,enter,leave,confirm}=signalSettings(input);
 const votes=enabled.map(name=>{
  const mask=1<<sixPulseRows.findIndex(row=>row===name);
  return values[name].map((color,i)=>color==null?null:(motion[i]&mask)?1-color:color);
 });
 const {ENTRY,EXIT,STATE}=sixPulseSignals(votes,enter,leave,confirm==='live');
 return {...values,ENTRY,EXIT,STATE};
}

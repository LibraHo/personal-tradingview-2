import {signalSettings} from './indicatorParameterModel';
export {signalSettings};
import {sixPulseSignals} from './indicatorMath';
export function signalValues(values:Record<string,(number|null)[]>,input:Record<string,unknown>){
 const {enabled,enter,leave,confirm}=signalSettings(input);
 const signals=sixPulseSignals(enabled.map(name=>values[name]),enter,leave,confirm==='live');
 return {...values,SCORE:signals.REDS,...signals};
}

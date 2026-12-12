import {extraLines, indicatorEngine, rollingSum, rollingAverage, rollingExtreme} from './indicatorMath';
import type {Bar} from './indicators';

export const sum = rollingSum;
export const average = rollingAverage;
export const extreme = rollingExtreme;

type Fields = Record<string,number>;
type Definition = [string, number, string[], number, [string,number][]];
const wasm = indicatorEngine();
const ptr = wasm.extra_catalog_ptr();
const catalog: Definition[] = JSON.parse(new TextDecoder().decode(
  new Uint8Array(wasm.memory.buffer,ptr,wasm.extra_catalog_len())));
const projections = new Map(catalog.map(row=>[row[0],row]));
export const extraDefaults: Record<string,Fields> =
  Object.fromEntries(catalog.map(([name,,,,fields])=>[name,Object.fromEntries(fields)]));

export function period(p:Record<string,unknown>,key:string,fallback:number){
  const n=Object.hasOwn(p,key)?p[key]:fallback;
  if(typeof n!=='number'||!wasm.valid_extra_period(n))throw Error(key+' 须为 1–2000 的整数');
  return n;
}

export function computeExtra(b:Bar[],name:string,p:Record<string,unknown>):Record<string,(number|null)[]>|null {
  const spec = projections.get(name);
  if (!spec) return null;
  const [,operation,lines,fallback] = spec;
  const n = period(p,'period',fallback);
  const fields = extraDefaults[name];
  const k = fields.smoothK === undefined ? 1 : period(p,'smoothK',fields.smoothK);
  const d = fields.smoothD === undefined ? 1 : period(p,'smoothD',fields.smoothD);
  return extraLines(b,operation,lines,n,k,d);
}

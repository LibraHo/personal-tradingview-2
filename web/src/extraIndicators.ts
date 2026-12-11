import {extraLines} from './indicatorMath';
import type {Bar} from './indicators';
type Values=(number|null)[];
export const extraDefaults:Record<string,Record<string,number>>={VORTEX:{period:14},WMA:{period:20},VWMA:{period:20},DC:{period:20},STOCH:{period:14,smoothK:3,smoothD:3},CCI:{period:20},WR:{period:14},ROC:{period:9},MOM:{period:10},OBV:{},CMF:{period:20}};
export function period(p:Record<string,unknown>,key:string,fallback:number){const n=Object.hasOwn(p,key)?p[key]:fallback;if(typeof n!=='number'||!Number.isInteger(n)||n<1||n>2000)throw Error(`${key} 须为 1–2000 的整数`);return n}
export function sum(v:Values,n:number):Values{let total=0,valid=0;return v.map((x,i)=>{if(x!==null){total+=x;valid++}if(i>=n&&v[i-n]!==null){total-=v[i-n]!;valid--}return i>=n-1&&valid===n?total:null})}
export function average(v:Values,n:number):Values{return sum(v,n).map(x=>x===null?null:x/n)}
export function extreme(v:number[],n:number,high:boolean):Values{const q:number[]=[];let head=0;return v.map((x,i)=>{while(q.length>head&&(high?v[q[q.length-1]]<=x:v[q[q.length-1]]>=x))q.pop();q.push(i);while(q[head]<=i-n)head++;return i>=n-1?v[q[head]]:null})}
// Operation indices match Indicator::ALL in native/indicators.
const projections: Record<string, [number, string[]]> = {
 WMA: [0, ['main']], VWMA: [1, ['main']], DC: [2, ['upper', 'mid', 'lower']],
 STOCH: [3, ['k', 'd']], CCI: [4, ['main']], WR: [5, ['main']], ROC: [6, ['main']],
 MOM: [7, ['main']], OBV: [8, ['main']], CMF: [9, ['main']], VORTEX: [10, ['VI+', 'VI-']],
};

export function computeExtra(b:Bar[],name:string,p:Record<string,unknown>):Record<string,Values>|null {
 if (!Object.hasOwn(projections, name)) return null;
 const n = period(p, 'period', extraDefaults[name].period ?? 14);
 const k = name === 'STOCH' ? period(p, 'smoothK', 3) : 1;
 const d = name === 'STOCH' ? period(p, 'smoothD', 3) : 1;
 const [operation, lines] = projections[name];
 return extraLines(b, operation, lines, n, k, d);
}

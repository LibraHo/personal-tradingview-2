import {nineTurn} from './indicatorMath';
import type {Bar} from './indicators';

export function nineTurnCounts(bars:Pick<Bar,'close'>[]){
 const counts = nineTurn(bars.map(bar => bar.close));
 return {
   '上涨计数': counts.map(n => n !== null && n > 0 ? n : null),
   '下跌计数': counts.map(n => n !== null && n < 0 ? -n : null),
 };
}

// Only completed groups and the still-forming tail receive chart labels.
// The underlying per-bar counts remain available as they were known at the time.
export function nineTurnLabels(counts:(number|null)[]){
 const labels:{index:number;count:number}[]=[];
 counts.forEach((count,index)=>{
  if(count===null||count<6||(count!==9&&index!==counts.length-1))return;
  for(let n=1;n<=count;n++)labels.push({index:index-count+n,count:n});
 });
 return labels;
}

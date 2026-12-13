export type Metric='turnover'|'share'|'change'|'relative';
export type Row={symbol:string;name:string}&Record<Metric,number|null>;
export type Snapshot={day:string;source:string;captured:number;rows:Row[]};

export function rankWindow(days:Snapshot[],selected:Snapshot,count:number,key:Metric){
 const dates=days.filter(d=>d.day<=selected.day&&d.source===selected.source)
  .sort((a,b)=>b.day.localeCompare(a.day)).slice(0,count).reverse();
 const industries=new Map<string,string>();
 const columns=dates.map(d=>{
  const sorted=d.rows.filter(r=>Number.isFinite(r[key])).sort((a,b)=>b[key]!-a[key]!);
  const ranks=new Map<string,{rank:number;value:number}>();
  let rank=0;
  sorted.forEach((row,i)=>{
   if(!i||row[key]!==sorted[i-1][key])rank=i+1;
   ranks.set(row.symbol,{rank,value:row[key]!});
  });
  for(const r of d.rows)industries.set(r.symbol,r.name);
  return ranks;
 });
 const rows=Array.from(industries,([symbol,name])=>{
  const cells=columns.map(c=>c.get(symbol));
  const first=cells[0],last=cells.at(-1);
  return {symbol,name,cells,rank:last?.rank??Infinity,delta:first&&last&&dates.length>1?first.rank-last.rank:null};
 }).sort((a,b)=>a.rank-b.rank||a.name.localeCompare(b.name,'zh'));
 return {dates,rows,columns};
}

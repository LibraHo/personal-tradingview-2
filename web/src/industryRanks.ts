import {workspaceView} from './workspaceModel';
export type Metric='turnover'|'share'|'change'|'relative'|'flow';
export type Row={symbol:string;name:string;rise?:number|null}&Record<Metric,number|null>;
export type Snapshot={day:string;source:string;captured:number;rows:Row[]};

export function rankWindow(days:Snapshot[],selected:Snapshot,count:number,key:Metric){
 const dates=days.filter(d=>d.day<=selected.day&&d.source===selected.source)
  .sort((a,b)=>b.day.localeCompare(a.day)).slice(0,count).reverse();
 const industries=new Map<string,string>();
 const indexed=workspaceView<[number,number][][]>('market_v2',{op:'ranks',columns:dates.map(d=>d.rows.map(r=>r[key]))});
 const breadth=workspaceView<{up:number;down:number;flat:number;share:number|null;colors:string[]}[]>('market_v2',{
  op:'breadth',columns:dates.map(d=>d.rows.map(r=>[r.rise,r.turnover]))});
 const columns=dates.map((d,i)=>{
  const ranks=new Map<string,{rank:number;value:number;rise?:number|null;backgroundColor:string}>();
  for(const [index,rank] of indexed[i]){
   const row=d.rows[index];ranks.set(row.symbol,{rank,value:row[key]!,rise:row.rise,backgroundColor:breadth[i].colors[index]});
  }
  for(const r of d.rows)industries.set(r.symbol,r.name);
  return ranks;
 });
 const rows=Array.from(industries,([symbol,name])=>{
  const cells=columns.map(c=>c.get(symbol));
  const first=cells[0],last=cells.at(-1);
  const sum=cells.every(c=>c!=null)?cells.reduce((s,c)=>s+c!.value,0):null;
  let streak=0;
  for(const cell of cells.slice().reverse()){
   if(!cell||!cell.value||Math.sign(cell.value)!==Math.sign(last?.value??0))break;
   streak+=Math.sign(cell.value);
  }
  return {symbol,name,cells,sum,streak,rank:last?.rank??Infinity,delta:first&&last&&dates.length>1?first.rank-last.rank:null};
 }).sort((a,b)=>a.rank-b.rank||a.name.localeCompare(b.name,'zh'));
 return {dates,rows,columns,breadth};
}

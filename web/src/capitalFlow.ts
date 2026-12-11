import type {Bar} from './indicators';

export type CapitalPoint={time:number;trade_date:string;values:Record<string,number|null>;weights?:Record<string,{amount:number;volume:number}>};
export type CapitalData={symbol?:string;cycle:string;points:CapitalPoint[];daily_points?:CapitalPoint[];current_price?:number|null;price_asof?:string|null;trade_date?:string|null;currency?:string;stale?:boolean;error?:string;partial?:boolean;gap?:boolean;coverage_start?:number|null;coverage_end?:number|null;sample_count?:number;excluded_count?:number;thresholds?:number[]};
type Candle=Pick<Bar,'time'|'trade_date'|'session'> & {bar_label?:string};
export const isCapitalIndicator=(name:string)=>name==='CAPITAL_FLOW'||name==='CLASSIFIED_VWAP';
export const capitalLines=(name:string)=>name==='CAPITAL_FLOW'?['整体','主力','特大单','大单','中单','小单']:['全部','特大单','大单','中单','小单'];
export function capitalDefaults(name:string,symbol='SH.600519'):Record<string,any>{
 return name==='CAPITAL_FLOW'?{display:'cumulative',lines:['主力','特大单','大单','中单','小单']}:
  {small:symbol.startsWith('US.')?10000:40000,medium:symbol.startsWith('US.')?50000:200000,large:symbol.startsWith('US.')?200000:1000000,direction:'all',lines:['全部','特大单','大单','中单','小单']};
}
export function capitalSettings(name:string,params:string,symbol:string){
 const parsed=JSON.parse(params);
 if(!parsed||typeof parsed!=='object'||Array.isArray(parsed))throw Error('资金指标参数 JSON 无效');
 const p={...capitalDefaults(name,symbol),...parsed};
 if(name==='CLASSIFIED_VWAP'&&(![p.small,p.medium,p.large].every(v=>typeof v==='number'&&Number.isFinite(v)&&v>0&&v<=1e12)||!(p.small<p.medium&&p.medium<p.large)))throw Error('分类金额门槛须递增且大于零');
 if(name==='CLASSIFIED_VWAP'&&!['all','buy','sell'].includes(p.direction))throw Error('成交方向参数无效');
 if(name==='CAPITAL_FLOW'&&!['cumulative','delta'].includes(p.display))throw Error('资金显示方式参数无效');
 if(!Array.isArray(p.lines)||p.lines.some((v:unknown)=>typeof v!=='string'||!capitalLines(name).includes(v)))throw Error('资金指标线条参数无效');
 return p;
}
function dateKey(date:string,period:string){
 if(period==='1mo')return date.slice(0,7);
 if(period==='1w'){
  const d=new Date(date+'T00:00:00Z');d.setUTCDate(d.getUTCDate()-(d.getUTCDay()+6)%7);return d.toISOString().slice(0,10);
 }
 return date;
}
export function projectCapital(bars:Candle[],source:CapitalData,period:string,name:string,p:Record<string,any>):Record<string,(number|null)[]>{
 const labels=Array.isArray(p.lines)?p.lines:capitalLines(name);
 const result:Record<string,(number|null)[]>=Object.fromEntries(labels.map((label:string)=>[label,bars.map(()=>null)]));
 const long=['1d','1w','1mo'].includes(period)||bars[0]?.bar_label==='date';
 const points=(name==='CLASSIFIED_VWAP'&&long?(source.daily_points??[]):source.points).map(point=>name==='CLASSIFIED_VWAP'&&!long&&bars[0]?.bar_label==='end'?{...point,time:point.time+60}:point).sort((a,b)=>a.time-b.time);
 const seconds=(Number.parseInt(period)||1)*60;
 bars.forEach((bar,i)=>{
  if(long){
   if(name==='CLASSIFIED_VWAP'){
    const found=points.filter(point=>dateKey(point.trade_date,period)===dateKey(bar.trade_date,period));
    for(const label of labels){const weights=found.map(point=>point.weights?.[label]).filter((v):v is {amount:number;volume:number}=>!!v);const volume=weights.reduce((s,v)=>s+v.volume,0);result[label][i]=volume?weights.reduce((s,v)=>s+v.amount,0)/volume:null}
    return;
   }
   const first=points[0]?.trade_date;
   if(first&&['1w','1mo'].includes(period)&&dateKey(first,period)===dateKey(bar.trade_date,period)){
    const start=period==='1mo'?first.slice(0,7)+'-01':dateKey(first,period);
    if(first>start)return; // Never label a truncated source window as a full week/month.
   }
   const found=points.filter(point=>dateKey(point.trade_date,period)===dateKey(bar.trade_date,period));
   for(const label of labels){const values=found.map(point=>point.values[label]);result[label][i]=values.length&&values.every(v=>v!==null&&v!==undefined)?values.reduce<number>((a,v)=>a+v!,0):null}
   return;
  }
  if(bar.session!=='regular')return;
  const endLabel=bar.bar_label==='end';
  const start=endLabel?bar.time-seconds:bar.time,end=endLabel?bar.time:bar.time+seconds;
  const day=points.filter(point=>point.trade_date===bar.trade_date);
  const found=day.filter(point=>endLabel?point.time>start&&point.time<=end:point.time>=start&&point.time<end);
  const last=found.at(-1);
  if(!last)return;
  for(const label of labels){
   let value=last.values[label]??null;
   if(name==='CAPITAL_FLOW'&&p.display==='delta'&&value!==null){
    const before=day.filter(point=>endLabel?point.time<=start:point.time<start).at(-1);
    value=before?(before.values[label]==null?null:value-before.values[label]!):value;
   }
   result[label][i]=value;
  }
 });
 return result;
}

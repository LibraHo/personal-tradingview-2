import type {RadarItem} from './MarketRadar';

export type Stock = RadarItem & {price:number|null;streak:number|null;reopen_count:number|null;industry:string|null;
  first_seal:number|null;last_seal:number|null;sealed_funds:number|null;
  turnover_amount:number|null;turnover_pct:number|null;float_market_cap:number|null;
  seal_to_turnover_pct:number|null;seal_to_float_pct:number|null};
export const groups = {sealed:'全部封板',first:'首封未开',resealed:'回封',broken:'炸板'};
export type Group = keyof typeof groups;
export const columns=[
  ['name','股票','text'],['status','封板状态','text'],['streak','连板','number'],['price','现价','number'],['change','涨跌幅','number'],
  ['first_seal','首封时间','time'],['last_seal','最近封板','time'],['reopen_count','开板次数','number'],
  ['sealed_funds','封单金额','number'],['turnover_amount','成交额','number'],['seal_to_turnover_pct','封单 / 成交额','number'],
  ['seal_to_float_pct','封单 / 流通市值','number'],['turnover_pct','换手率','number'],['industry','行业','text'],
] as const;
type SortKey=typeof columns[number][0];
export type Sort={key:SortKey;direction:'ascending'|'descending'};
const collator=new Intl.Collator('zh-CN',{numeric:true});
export function boardStatus(stock:Stock,group:Group){
  return group==='broken'?'炸板':stock.reopen_count==null?'封板':stock.reopen_count>0?'回封':'首封未开';
}
function sortValue(stock:Stock,key:SortKey,group:Group){
  if(key==='status')return boardStatus(stock,group);
  if(key==='name')return stock.name||stock.symbol;
  if(key==='industry')return stock.industry?.trim()||null;
  const value=stock[key];
  if(key==='first_seal'||key==='last_seal')return validSealTime(stock[key]);
  return typeof value==='number'&&Number.isFinite(value)?value:null;
}
export function compareRows(a:Stock,b:Stock,sort:Sort,group:Group){
  const left=sortValue(a,sort.key,group),right=sortValue(b,sort.key,group);
  if(left==null&&right!=null)return 1;
  if(right==null&&left!=null)return -1;
  if(left!=null&&right!=null){
    const delta=typeof left==='number'&&typeof right==='number'?left-right:collator.compare(String(left),String(right));
    if(delta)return sort.direction==='ascending'?delta:-delta;
  }
  if(sort.key==='streak'){
    const time=validSealTime(a.first_seal)??Infinity;
    const next=validSealTime(b.first_seal)??Infinity;
    if(time!==next)return time-next;
  }
  return collator.compare(a.symbol,b.symbol);
}
export function clock(value:number|null){
  if(validSealTime(value)===null)return '—';
  const t=String(value).padStart(6,'0');
  return [t.slice(0,2),t.slice(2,4),t.slice(4)].join(':');
}

function validSealTime(value:number|null){
  if(!value)return null;
  return /^([01]\d|2[0-3])([0-5]\d){2}$/.test(String(value).padStart(6,'0'))?value:null;
}

import {planDraftModel} from './planDraftModel';
import {reviewModel,reviewRequest, type ReviewMarket} from './reviewClient';
import type {PlanDetails} from './tradePlanAnalysis';

export type Side='BUY'|'SELL'|'SELL_SHORT'|'BUY_BACK';
export type Reflection={why:string;outcome:string;next_step:string};
export type PlanVersion={
 reflection?:Reflection;
 id:string; symbol:string; period:PlanPeriod; side:'BUY'|'SELL';
 trigger:string; size:string; stop:number|null; status:'draft'|'active'|'skipped'|'closed'; details?:PlanDetails|null;
 revision:number; updated_at:string;
};
export type Plan=PlanVersion & {created_at:string; history:PlanVersion[];fill_ids?:string[]};
export type Instrument={kind:'stock'|'option';code:string;symbol:string;expiry?:string;strike?:number;right?:'C'|'P'};
export type FillReview={execution:string;quality:string;note:string;group_ids:string[]};
export type Fill=Instrument & {
 id:string; at:string; side:Side; qty:number; price:number; account:string;
 source:string; broker_id?:string; broker_status?:string; review:FillReview|null;
 revision:number; plan_id?:string; plan_snapshot?:PlanVersion|null; candidate_ids:string[]; aliases?:string[];
};
export type Holding=Instrument & {qty:number;cost?:number|null;account:string;as_of:string;source:string};
export type Account={account:string;as_of:string;complete:boolean;source:string};
export type BookPage={plans:Plan[];fills:Fill[];positions:Holding[];accounts:Account[];next_offset:number|null};
export type RecordTarget={kind:'plan'|'fill';id:string;symbol?:string};
export type Backlink={kind:'day'|'week';day:string};
export type SyncStatus={provider?:string;state:'disabled'|'idle'|'queued'|'running'|'ready'|'error';last_success?:string|null;message?:string;accounts:{account:string;through?:string;as_of?:string}[];interval_seconds:number};

export const sideNames:Record<string,string>={BUY:'买入',SELL:'卖出',SELL_SHORT:'卖空',BUY_BACK:'买入平仓'};
export const periodNames={ '1m':'1 分钟','5m':'5 分钟','15m':'15 分钟','30m':'30 分钟','60m':'1 小时','120m':'2 小时','240m':'4 小时','1d':'日线','1w':'周线','1mo':'月线' };
export type PlanPeriod=keyof typeof periodNames;
export const statusNames={draft:'草稿',active:'进行中',skipped:'未交易',closed:'已结束'};
export const sourceNames:Record<string,string>={manual:'手动录入',opend:'OpenD',screenshot:'截图同步',agent:'Agent'};
export function ledgerSymbol(raw:string,market:ReviewMarket){
 const result=planDraftModel<{error?:string;code:string}>('symbol',{raw,market});
 if(result.error)throw Error(result.error);
 return result.code;
}
export function unit(item:Instrument){return item.kind==='option'?'张':'股'}
export function description(item:Instrument){
 return item.kind==='option'?`${item.symbol} · ${item.expiry} · ${item.strike} ${item.right==='C'?'看涨':'看跌'}`:item.symbol;
}
export function requestId(){
 return Array.from(crypto.getRandomValues(new Uint8Array(16)),v=>v.toString(16).padStart(2,'0')).join('');
}
export function ledgerRequest<T>(market:ReviewMarket,path:string,method='GET',body?:unknown,signal?:AbortSignal){
 const delimiter=path.includes('?')?'&':'?';
 return reviewRequest<T>('ledger/'+path+delimiter+'market='+market,{method,body:body===undefined?undefined:JSON.stringify(body),signal,cache:'no-store'});
}
export function zone(market:ReviewMarket){return market==='US'?'America/New_York':'Asia/Shanghai'}
export function localStamp(market:ReviewMarket,date=new Date()){
 const parts=new Intl.DateTimeFormat('en-CA',{timeZone:zone(market),year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit',hourCycle:'h23'}).formatToParts(date);
 const part=(type:string)=>parts.find(p=>p.type===type)?.value;
 return `${part('year')}-${part('month')}-${part('day')}T${part('hour')}:${part('minute')}:${part('second')}`;
}
export function displayTime(market:ReviewMarket,at?:string|null){
 if(!at)return '—';
 const date=new Date(at);
 return Number.isFinite(date.valueOf())?localStamp(market,date).replace('T',' '):'—';
}
export function absoluteTime(market:ReviewMarket,wall:string){
 const {normalized,candidates}=bookModel<{normalized:string;candidates:string[]}>('wall',{market,wall});
 const dates=candidates.map(value=>new Date(value)).filter(date=>Number.isFinite(date.valueOf()))
  .map(date=>({iso:date.toISOString(),local:localStamp(market,date)}));
 return bookModel<string>('absolute',{normalized,dates});
}

export function bookModel<T>(action:string,fields:Record<string,unknown>):T{
 return reviewModel<T>('book',{action,...fields});
}
export type BookGroup={group:string[];versions:Record<string,number>};
export type BrokerControls={interval:number;provider:string;message:string;changed:boolean;label:string;lastDay:string;current:string|null;history:string|null};
export function bookWrite<T>(market:ReviewMarket,action:'link'|'entry'|'review'|'reconcile',fields:Record<string,unknown>){
 const request=bookModel<{path:string;method:string;body:unknown}>(action,{...fields,market});
 return ledgerRequest<T>(market,request.path,request.method,request.body);
}
export function mergeBookRows<T extends {id:string}>(existing:T[],page:T[]){
 const rows=existing.concat(page);
 return bookModel<number[]>('merge',{ids:rows.map(row=>row.id)}).map(i=>rows[i]);
}
export function bookCandidates(plans:Plan[],fills:Fill[],fields:Record<string,unknown>){
 const indices=bookModel<{plans:number[];fills:number[]}>('candidates',{...fields,
  plans:plans.map(({symbol,side})=>({symbol,side})),
  fills:fills.map(({symbol,account,id,side,plan_id,broker_status})=>({symbol,account,id,side,plan_id,broker_status})),
 });
 return {plans:indices.plans.map(i=>plans[i]),fills:indices.fills.map(i=>fills[i])};
}
export function projectBook(book:BookPage,market:ReviewMarket,currentSymbol:string,symbol:string,asset:string){
 const view=bookModel<{fills:number[];positions:number[];accounts:string[];symbol:string}>('view',{
  market,currentSymbol,symbol,asset,accounts:book.accounts,
  fills:book.fills.map(({kind,account})=>({kind,account})),positions:book.positions.map(({kind})=>({kind})),
 });
 return {accountNames:view.accounts,defaultSymbol:view.symbol,visibleFills:view.fills.map(i=>book.fills[i]),visiblePositions:view.positions.map(i=>book.positions[i])};
}

export const sourceName = (source:string) => source.startsWith('broker:') ? source.slice(7) : sourceNames[source] || source;

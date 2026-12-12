import {browserInstance} from './browserModel';
export type ReviewMarket='CN'|'US';
export type Discipline={id:string;market:ReviewMarket;title:string;active:boolean;revision:number};
export type ReviewSymbol={symbol:string;name:string;note:string};
export type MentionedSymbol=Pick<ReviewSymbol,'symbol'|'name'>;
export type DailyDraft={revision:number;traded:boolean;violations:string[];symbols:ReviewSymbol[];context:string;reason:string;lesson:string;plan:string};
export type DailyEntry=Omit<DailyDraft,'violations'>&{day:string;updated:number;violations:{id:string;title:string}[];mentioned_symbols?:MentionedSymbol[]};
export type WeeklyDraft={revision:number;focus_rule_id:string;action:string;summary:string};
export type WeeklyEntry=WeeklyDraft&{week:string;focus_title:string};
export type ReviewDashboard={market:ReviewMarket;day:string;rules:Discipline[];entry:DailyEntry|null;week_start:string;week_end:string;weekly:WeeklyEntry;previous_weekly:WeeklyEntry|null;
 stats:{reviewed_days:number;trading_days:number;clean_days:number;violation_days:number;previous_reviewed_days:number;ranking:{id:string;title:string;count:number;previous_count:number}[]};
 history:{day:string;traded:boolean;violation_count:number;symbol_count:number;lesson:string}[]};

export function marketToday(market:ReviewMarket,now=new Date()){
 const parts=new Intl.DateTimeFormat('en-US',{timeZone:market==='CN'?'Asia/Shanghai':'America/New_York',year:'numeric',month:'2-digit',day:'2-digit'}).formatToParts(now);
 const get=(type:string)=>parts.find(p=>p.type===type)!.value;
 return `${get('year')}-${get('month')}-${get('day')}`;
}
export function shiftDay(day:string,offset:number){return reviewModel<string>('shift',{day,offset})}
type ReviewEngine={memory:WebAssembly.Memory;review_input(n:number):number;review_output():number;review_len():number};
let engine:ReviewEngine;
const encoder=new TextEncoder(),decoder=new TextDecoder();
export function reviewModel<T>(action:string,fields:Record<string,unknown>):T{
 const core=engine??=browserInstance() as unknown as ReviewEngine;
 // DOM selection and maxlength can split a surrogate pair. Preserve its single
 // position when sending a projection to UTF-8, leaving the source draft intact.
 const bytes=encoder.encode(JSON.stringify([action,fields],(_,v)=>typeof v==='string'?v.replace(/[\ud800-\udfff]/gu,'\ufffd'):v));
 const input=core.review_input(bytes.length);
 new Uint8Array(core.memory.buffer,input,bytes.length).set(bytes);
 const ptr=core.review_output();
 const result=JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,ptr,core.review_len())));
 if(result?.error)throw Error(result.error);
 return result;
}
type Range={index:number;length:number};
export type Citation=Range&{kind:'plan'|'fill';id:string;label:string};
export type Mention=Range&MentionedSymbol;
type Journal={mentioned:MentionedSymbol[];symbolCount:number;rules:(Pick<Discipline,'title'|'id'|'active'>&{checked:boolean})[];citations:Citation[]};
export function normalizeReviewSymbol(raw:string,market:ReviewMarket){return reviewModel<string>('normalize',{raw,market})}
export function reviewMentions(text:string,market:ReviewMarket){return reviewModel<Mention[]>('mentions',{text,market})}
export function reviewLinks(text:string,market:ReviewMarket){return reviewModel<(Mention|Citation)[]>('links',{text,market})}
export function reviewJournal(value:Partial<DailyDraft>,market:ReviewMarket,data?:ReviewDashboard){
 return reviewModel<Journal>('journal',{value,market,rules:data?.rules,previous:data?.entry?.violations});
}
export function collectReviewMentions(value:DailyDraft,market:ReviewMarket){return reviewJournal(value,market).mentioned}
export type StoredReviewDraft<T>={version:1;value:T;saved?:boolean;owner?:string;lineage?:string};
export function readReviewDraft<T extends {revision:number}>(raw:string|null):StoredReviewDraft<T>|null{
 try{const parsed=JSON.parse(raw||'null');return parsed?.version===1&&parsed.value&&typeof parsed.value.revision==='number'?parsed:null}catch{return null}
}
export function draftDecision<T extends {revision:number}>(stored:StoredReviewDraft<T>|null,base:number,owner:string,lineage?:string,equal=false){
 const latest=stored&&{revision:stored.value.revision,owner:stored.owner,lineage:stored.lineage,saved:stored.saved};
 return reviewModel<{ack:'commit'|'advance'|'keep';dirty:boolean;reuse:boolean;restore:boolean;discard:boolean;revision:number}>('draft',{latest,base,owner,lineage,equal});
}
export function acknowledgeReviewDraft<T extends {revision:number}>(raw:string|null,snapshot:T,revision:number,owner:string,lineage:string):StoredReviewDraft<T>{
 const latest=readReviewDraft<T>(raw);
 const {ack}=draftDecision(latest,snapshot.revision,owner,lineage,JSON.stringify(latest?.value)===JSON.stringify(snapshot));
 if(ack==='keep')return latest!;
 return {version:1,value:{...(ack==='advance'?latest!.value:snapshot),revision},saved:ack==='commit',owner,lineage};
}
export async function reviewRequest<T>(path:string,init?:RequestInit):Promise<T>{
 const response=await fetch('/api/review/'+path,{...init,headers:{'Content-Type':'application/json',...init?.headers}});
 const data=await response.json().catch(()=>null);
 if(!response.ok)throw Error(reviewModel<string>('failure',{detail:data?.detail,status:response.status}));
 return data;
}
export function journalRequest<T>(kind:'daily'|'weekly'|'rule'|'addRule'|'export',market:ReviewMarket,key?:string,body?:unknown){
 const {path,method}=reviewModel<{path:string;method:string}>('request',{kind,market,key});
 return reviewRequest<T>(path,{method,body:JSON.stringify(body)});
}

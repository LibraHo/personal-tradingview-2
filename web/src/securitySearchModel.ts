import {browserInstance} from './browserModel';

type Row={symbol:string;name:string};
type Market='US'|'CN';
type SearchEngine={
 memory:WebAssembly.Memory;
 search_view_flags():number;
 search_view_selected():number;
 search_view_open(open:boolean):void;
 search_view_compose(active:boolean):void;
 search_view_input(nonempty:boolean):void;
 search_view_move(down:boolean,count:number):void;
 search_view_hover(index:number):void;
 search_view_begin(nonempty:boolean,cached:boolean):number;
 search_view_receive(ticket:number,count:number,success:boolean):boolean;
 search_input(len:number):number;
 search_cache_lookup(now:number):number;
 search_cache_save(now:number,rows:number,stale:boolean):number;
 search_candidate_save():number;
 search_candidate_order():number;
 search_candidate_count():number;
 search_retry_delay(refreshing:boolean,rows:number):number;
 search_keyword():number;
 search_key_ptr():number;
 search_known(us:boolean):boolean;
 search_rank(codeLength:number):number;
 search_submit(queryLength:number,codeLength:number,us:boolean,hasRow:boolean,navigated:boolean):number;
};

export function securitySearch<T extends Row = Row>(){
 const snapshots:T[][]=[], candidates:T[]=[];
 const engine=browserInstance() as unknown as SearchEngine;
 function input(...fields:string[]){
  const length=fields.reduce((n,field)=>n+field.length,0);
  const ptr=engine.search_input(length);
  const buffer=new Uint16Array(engine.memory.buffer,ptr,length);
  let offset=0;
  for(const field of fields)for(let i=0;i<field.length;i++)buffer[offset++]=field.charCodeAt(i);
 }
 function keyword(query:string){
  input(query);
  const length=engine.search_keyword();
  const data=new Uint16Array(engine.memory.buffer,engine.search_key_ptr(),length);
  let key='';
  for(const code of data)key+=String.fromCharCode(code);
  return key;
 }
 function lookup(key:string,now:number){
  input(key);
  const slot=engine.search_cache_lookup(now);
  return slot<0?undefined:snapshots[slot];
 }
 function received(key:string,rows:T[],now:number,stale:boolean,refreshing:boolean){
  for(const row of rows){
   input(row.symbol);
   candidates[engine.search_candidate_save()]=row;
  }
  input(key);
  const slot=engine.search_cache_save(now,rows.length,stale);
  if(slot>=0)snapshots[slot]=rows;
  return engine.search_retry_delay(refreshing,rows.length);
 }
 function local(market:Market,known:Record<string,string>):(Row|T)[]{
  const pool=new Map<string,Row|T>();
  for(const [symbol,name] of Object.entries(known)){
   input(symbol);
   if(engine.search_known(market==='US'))pool.set(symbol,{symbol,name});
  }
  const start=engine.search_candidate_order();
  const order=new Uint32Array(engine.memory.buffer,start,engine.search_candidate_count());
  for(const slot of order){
   const row=candidates[slot];
   pool.set(row.symbol,row);
  }
  const hits:{rank:number;row:Row|T}[]=[];
  for(const row of pool.values()){
   input(row.symbol,row.name);
   const rank=engine.search_rank(row.symbol.length);
   if(rank)hits.push({rank,row});
  }
  hits.sort((a,b)=>b.rank-a.rank||a.row.symbol.localeCompare(b.row.symbol));
  return hits.slice(0,12).map(hit=>hit.row);
 }
 // Preserve provider ranking among securities. Reserve room for matching
 // boards even when the security endpoint already returned twelve hits.
 function withBoards(query:string,rows:T[],boards:T[]){
  keyword(query);
  const rank=(row:T)=>{input(row.symbol,row.name);return engine.search_rank(row.symbol.length)};
  const matches=boards.map(row=>({row,score:rank(row)})).filter(v=>v.score)
    .sort((a,b)=>b.score-a.score).map(v=>v.row);
  if(!matches.length)return rows;
  const pool=new Map<string,T>();
  for(const row of [...rows.filter(r=>rank(r)===2),...matches.slice(0,3),...rows,...matches]){
   if(!pool.has(row.symbol))pool.set(row.symbol,row);
   if(pool.size===12)break;
  }
  return [...pool.values()];
 }
 function submit(query:string,market:Market,row:Row|undefined,navigated:boolean){
  const symbol=row?.symbol??'';
  input(query,symbol,row?.name??'');
  return engine.search_submit(query.length,symbol.length,market==='US',!!row,navigated);
 }
 function state(){
  const flags=engine.search_view_flags();
  return {open:!!(flags&1),composing:!!(flags&2),loading:!!(flags&4),navigated:!!(flags&8),selected:engine.search_view_selected()};
 }
 return {keyword,local,withBoards,submit,lookup,received,state,open:engine.search_view_open,compose:engine.search_view_compose,
  input:engine.search_view_input,move:engine.search_view_move,hover:engine.search_view_hover,
  begin:engine.search_view_begin,receive:(ticket:number,count:number,ok:boolean)=>!!engine.search_view_receive(ticket,count,ok)};
}

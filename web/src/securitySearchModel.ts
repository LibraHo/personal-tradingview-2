import {browserInstance} from './browserModel';

type Row={symbol:string;name:string};
type Market='US'|'CN';
type SearchEngine={
 memory:WebAssembly.Memory;
 search_input(len:number):number;
 search_keyword():number;
 search_key_ptr():number;
 search_known(us:boolean):boolean;
 search_rank(codeLength:number):number;
 search_submit(queryLength:number,codeLength:number,us:boolean,hasRow:boolean,navigated:boolean):number;
};

export function securitySearch(){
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
 function local<T extends Row>(market:Market,known:Record<string,string>,candidates:Map<string,T>):(Row|T)[]{
  const pool=new Map<string,Row|T>();
  for(const [symbol,name] of Object.entries(known)){
   input(symbol);
   if(engine.search_known(market==='US'))pool.set(symbol,{symbol,name});
  }
  for(const [symbol,row] of candidates)pool.set(symbol,row);
  const hits:{rank:number;row:Row|T}[]=[];
  for(const row of pool.values()){
   input(row.symbol,row.name);
   const rank=engine.search_rank(row.symbol.length);
   if(rank)hits.push({rank,row});
  }
  hits.sort((a,b)=>b.rank-a.rank||a.row.symbol.localeCompare(b.row.symbol));
  return hits.slice(0,12).map(hit=>hit.row);
 }
 function submit(query:string,market:Market,row:Row|undefined,navigated:boolean){
  const symbol=row?.symbol??'';
  input(query,symbol,row?.name??'');
  return engine.search_submit(query.length,symbol.length,market==='US',!!row,navigated);
 }
 return {keyword,local,submit};
}

import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import ts from 'typescript';
import {loadTS} from './test-load-ts.mjs';

const reference=process.env.NAS_MARKET_V1_REFERENCE;
const {securitySearch}=await loadTS('securitySearchModel');
const model=securitySearch();
const board={name:'半导体',symbol:'SH.LIST0002',kind:'industry'};
const stocks=Array.from({length:12},(_,i)=>({name:'半导体'+i,symbol:'SZ.'+i}));
assert.deepEqual(model.withBoards('半导体',stocks,[board,board]),[board,...stocks.slice(0,11)]);
assert.deepEqual(model.withBoards('list0002',[],[board]),[board]);
assert.deepEqual(model.withBoards('银行',[],[board]),[]);
function bind(path){
 const source=readFileSync(path,'utf8');
 function section(a,b){
  const first=source.indexOf(a),last=source.indexOf(b,first);
  assert.ok(first>=0&&last>first,a);
  return source.slice(first,last);
 }
 const fromTS=(args,body)=>Function(...args,ts.transpileModule(body,{compilerOptions:{target:ts.ScriptTarget.ES2022}}).outputText);
 const keyword=section('    const keyword=','    if(!open');
 const match=section('    const pool=new Map','    const controller=');
 const local=fromTS(['market','query','knownNames','rows'],`
  const cn=market==='CN', candidates={current:rows};
  let result;const setResults=r=>{result=r};
  ${keyword}
  if(keyword){${match}}
  return {keyword,result};
 `);
 const submit=fromTS(['market','query','results','selected','loading','moved','add'],`
  const cn=market==='CN',example=cn?'SH.000001':'US.AAPL',navigated={current:moved},effects=[];
  const onAdd=(...args)=>effects.push(['add',args]),onView=(...args)=>effects.push(['view',args]);
  const setOpen=v=>effects.push(['open',v]),setMessage=v=>effects.push(['message',v]);
  ${section('  function submit(','  return <div')}
  submit(add);return effects;
 `);
 return {local,submit};
}
const live={
 local(market,query,names,candidates){
  const box=securitySearch();box.received('fixture',[...candidates.values()],0,false,false);
  const keyword=box.keyword(query);
  return {keyword,result:keyword?box.local(market,names):undefined};
 },
 submit(market,query,rows,selected,loading,moved,add){
  const row=!loading||moved?rows[selected]:undefined;
  const choice=model.submit(query,market,row,moved);
  if(!choice)return [];
  if(choice===1||choice===2)return [[add?'add':'view',choice===1?[row.symbol,row.name]:[]],['open',false]];
  return [['open',true],['message',loading?'正在搜索…':'请从结果中选择，或输入完整代码，如 '+(market==='CN'?'SH.000001':'US.AAPL')+'。']];
 }
};
const old=reference&&bind(resolve(reference,'web/src/StockSearch.tsx'));
const queries=['','  ','B',' a Ap l ','US.B','US.BRK.B','sz.000001','000001','SH.BK123','SH.0000000',
 '半体','半 导 体','AAPL','BRK.B','苹果','apple','012345678901','0123456789012','ß','Σ','ΟΣ','\ud800','\ufefffoo\u00a0','\u0085','etf'];
const names={'US.B':'AAPL','US.AAPL':'苹果 Apple','SH.600001':'半 导体','SZ.000001':'平安银行','SH.BK123':'板块',
 'US.Σ':'ΟΣ','US.ς':'测试','US.UNPAIRED':'云\ud800端','US.ß':'数字','SH.1234567':'无效沪股代码','US.BAD-':'ETF'};
for(let i=20;i>=0;i--)names['US.B'+i]='Branch ETF '+i;
const rows=[{symbol:'US.AAPL',name:'苹果公司',kind:'stock'},{symbol:'SH.BK123',name:'半导体',kind:'index'},
 {symbol:'US.BRK.B',name:'Berkshire Hathaway',kind:'stock'},{symbol:'US.ß',name:'ß',kind:'etf'}];
const hash=createHash('sha256');let lookups=0,submissions=0;
for(const market of ['US','CN'])for(const query of queries){
 for(const candidates of [new Map(),new Map(rows.map(row=>[row.symbol,row]))]){
  const args=[market,query,names,candidates];
  const result=live.local(...args);
  if(old)assert.deepEqual(result,old.local(...args),JSON.stringify([market,query]));
  hash.update(JSON.stringify(result));lookups++;
 }
 for(const selected of [0,1,2,3,7])for(const loading of [true,false])
  for(const moved of [true,false])for(const add of [true,false]){
   const args=[market,query,rows,selected,loading,moved,add],result=live.submit(...args);
   if(old)assert.deepEqual(result,old.submit(...args),JSON.stringify(args));
   hash.update(JSON.stringify(result));submissions++;
  }
}
const digest=hash.digest('hex');
console.log(lookups+' local directory lookups, '+submissions+' submit decisions '+digest);
assert.equal(digest,"3e8e7aa6d2b0af4b7ed83573996d1ceaa9cebbd99aa6e8b6689c597c266b7e50");

// V1 bounded Maps retain insertion order on replacement. Check both expiry boundaries,
// empty refreshes, candidate evictions, repeated responses and independent search boxes.
const lifecycle=securitySearch(),isolated=securitySearch();
const cache=new Map(), candidates=new Map();
function deliver(key,rows,now,stale,refreshing){
 for(const row of rows){
  candidates.set(row.symbol,row);
  if(candidates.size>512)candidates.delete(candidates.keys().next().value);
 }
 if(rows.length||!stale){
  if(cache.size>=64)cache.delete(cache.keys().next().value);
  cache.set(key,{rows,expires:now+(stale?3000:60000)});
 }
 assert.equal(lifecycle.received(key,rows,now,stale,refreshing),refreshing&&!rows.length?2500:0);
}
function verify(now){
 for(let i=0;i<77;i++){
  const key='US/'+i,entry=cache.get(key);
  assert.deepEqual(lifecycle.lookup(key,now),entry&&entry.expires>now?entry.rows:undefined);
  assert.equal(isolated.lookup(key,now),undefined);
 }
}
for(let i=0;i<180;i++){
 const key='US/'+(i%77), rows=i%7===0?[]:Array.from({length:8},(_,j)=>({
  symbol:'US.'+((i*8+j)%603),name:'Stock '+i+' display',kind:j%2?'stock':'etf'}));
 deliver(key,rows,i*10,i%3===0,i%2===0);
 for(const dt of [0,2999,3000,59999,60000])verify(i*10+dt);
 for(const n of [i*8%603,(i+110)%603]){
  lifecycle.keyword('US.'+n);
  const ranked=[...candidates.values()].filter(r=>r.symbol.includes('US.'+n));
  ranked.sort((a,b)=>Number(b.symbol==='US.'+n)-Number(a.symbol==='US.'+n)||a.symbol.localeCompare(b.symbol));
  assert.deepEqual(lifecycle.local('US',{}),ranked.slice(0,12));
 }
}
console.log('Directory result caching, retry delays, candidate retention and instance isolation matched');


// Only the active request may replace a selection after the user edits the box or starts IME.
const box=securitySearch();
box.input(true);
const outdated=box.begin(true,false);
box.move(true,4);box.move(true,4);
box.compose(true);assert.equal(box.begin(true,false),0);assert.equal(box.receive(outdated,1,true),false);
box.compose(false);const current=box.begin(true,false);
assert.equal(box.receive(current,2,true),true);
assert.deepEqual(box.state(),{open:true,composing:false,loading:false,navigated:true,selected:1});
box.open(false);box.begin(true,false);assert.equal(box.receive(current,8,true),false);
box.input(false);assert.equal(box.state().selected,0);assert.equal(box.state().navigated,false);

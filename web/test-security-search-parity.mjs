import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import ts from 'typescript';
import {loadTS} from './test-load-ts.mjs';

const reference=process.env.NAS_MARKET_V1_REFERENCE;
const {securitySearch}=await loadTS('securitySearchModel');
const model=securitySearch();
function bind(path,searchModel){
 const source=readFileSync(path,'utf8');
 function section(a,b){
  const first=source.indexOf(a),last=source.indexOf(b,first);
  assert.ok(first>=0&&last>first,a);
  return source.slice(first,last);
 }
 const fromTS=(args,body)=>Function(...args,ts.transpileModule(body,{compilerOptions:{target:ts.ScriptTarget.ES2022}}).outputText);
 const keyword=section('    const keyword=','    if(!open');
 const match=section(searchModel?'    setResults(searchModel.local':'    const pool=new Map','    const controller=');
 const local=fromTS(['market','query','knownNames','rows','searchModel'],`
  const cn=market==='CN', candidates={current:rows};
  let result;const setResults=r=>{result=r};
  ${keyword}
  if(keyword){${match}}
  return {keyword,result};
 `);
 const submit=fromTS(['market','query','results','selected','loading','moved','add','searchModel'],`
  const cn=market==='CN',example=cn?'SH.000001':'US.AAPL',navigated={current:moved},effects=[];
  const onAdd=(...args)=>effects.push(['add',args]),onView=(...args)=>effects.push(['view',args]);
  const setOpen=v=>effects.push(['open',v]),setMessage=v=>effects.push(['message',v]);
  ${section('  function submit(','  return <div')}
  submit(add);return effects;
 `);
 return {local:(...args)=>local(...args,searchModel),submit:(...args)=>submit(...args,searchModel)};
}
const live=bind(new URL('./src/StockSearch.tsx',import.meta.url),model);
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

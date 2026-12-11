import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import ts from 'typescript';
import {loadTS} from './test-load-ts.mjs';

const {formula} = await loadTS('formula');
const bars = Array.from({length:64}, (_,i)=>({open:i+0.5,high:i%7,low:-(i%5),close:i,volume:i%8===0?null:i*4}));
const result = (fn, source, input) => {
  let compiled;
  try { compiled=fn(source); } catch(e) { return {compile:e.message}; }
  try { return {values:compiled(input)}; } catch(e) { return {evaluate:e.message}; }
};
assert.deepEqual(formula('SMA(C,2)')(bars.slice(0,4)), [null,.5,1.5,2.5]);
assert.deepEqual(formula('EMA(C,2)')(bars.slice(0,2)), [0,2/3]);
assert.deepEqual(formula('REF(C,1)/V')(bars.slice(0,3)), [null,0,1/8]);
assert.deepEqual(formula('HHV(L,3)+LLV(H,3)')(bars.slice(0,4)), [null,null,0,0]);
assert.deepEqual(formula('MAX(ABS(-O),MIN(C,4))')(bars.slice(0,3)), [.5,1.5,2.5]);
assert.deepEqual(result(formula,'1@2',bars), {compile:'公式含不支持的字符'});
assert.deepEqual(result(formula,'HHV(C,C)',bars), {evaluate:'HHV 必须是 1–500 的整数'});
assert.deepEqual(result(formula,'SMA(C,0)',[]), {values:[]});
const first = formula('HIGH - LOW'), second = formula('CLOSE');
assert.deepEqual(second(bars),bars.map(b=>b.close));
assert.throws(()=>formula('2 ** 2'));
assert.deepEqual(first(bars),bars.map(b=>b.high-b.low));

let v1;
if (process.env.NAS_MARKET_V1_REFERENCE) {
  const path=join(process.env.NAS_MARKET_V1_REFERENCE,'web/src/formula.ts');
  const js=ts.transpileModule(readFileSync(path,'utf8'),{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
  ({formula: v1}=await import('data:text/javascript;base64,'+Buffer.from(js).toString('base64')));
}
{
  const expressions=new Set(['', ' ', '2.', '.5', '.', '1e3', '1..2', 'CLOSE()', '1/0', 'c+☀',
    '1💹'.repeat(81), 'C\u00a0+\ufeffC', 'K', 'sMa(C,2)', '1 2','--C','((C)','-',
    'SMA(1)', 'MAX(1)', 'MIN(C,MAX(L))','ABS()', 'BAD(C)', 'C + * V', 'SMA(C,501)',
    'SMA(C,1.5)', 'EMA(C,V)', 'HHV(REF(C,2),C-C+2)', '2-3-4/2*7', '1/+1',
    '9'.repeat(240), '('.repeat(115)+'C'+')'.repeat(115)]);
  const ops=['SMA','EMA','REF','HHV','LLV','MAX','MIN'];
  const inputs=['O','OPEN','H','HIGH','L','LOW','C','CLOSE','V','VOL','VOLUME','-.001','C/0','-MAX(H,C)'];
  for(const op of ops) for(const field of inputs) for(const n of ['1','3','500','C','1/0','ABS(-2)'])
    expressions.add(op+'('+field+','+n+')');
  for (const a of inputs) for(const b of inputs) for(const op of ['+','-','*','/'])
    expressions.add(a+op+b);
  const odd=[{},...[-0,0,NaN,Infinity,-Infinity,Number.MIN_VALUE,2**52].map(x=>({open:x,high:x,low:x,close:x,volume:x}))];
  const digest=createHash('sha256');
  const float=Buffer.alloc(8);
  function record(outcome) {
    if (!outcome.values) return JSON.stringify(outcome);
    return outcome.values.map(v=>{
      if (v===null) return 'gap';
      if (Number.isNaN(v)) return 'nan';
      float.writeDoubleBE(v);
      return float.toString('hex');
    }).join(',');
  }
  for(const source of expressions) for(const sample of [[],bars,odd]) {
    const actual=result(formula,source,sample);
    const expected=v1 ? result(v1,source,sample) : actual;
    assert.deepEqual(actual,expected,source);
    digest.update(source+'\n'+record(expected)+'\n');
  }
  const checksum=digest.digest('hex');
  assert.equal(checksum,'3b7d0775c532f1855a94c363ad2bf4cf09e6b112272a6ac8135b71544e1957e8');
  console.log(expressions.size*3,'V1 formula comparisons');
}

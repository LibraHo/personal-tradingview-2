import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import ts from 'typescript';
import {loadTS} from './test-load-ts.mjs';

const {bookLimit} = await loadTS('bookLimit');
const reference = process.env.NAS_MARKET_V1_REFERENCE;

function replay(evaluate) {
  const traces = [];
  const levels = prices => prices.map((price,i) => ({
    side: i % 2 ? 'sell' : 'buy', qty: 100, price,
  }));
  const cases = [
    null, {active:false}, {symbol:'US.OTHER'}, {read_at:93.999}, {read_at:94}, {read_at:102}, {read_at:102.001},
    {read_at:NaN}, {read_at:'100'}, {bid_at:93}, {ask_at:103}, {bid_at:null, ask_at:100},
    {bid_at:NaN}, {ask_at:Infinity}, {bid_at:'99'}, {levels:[]}, {levels:levels([1])},
    {levels:levels([2,1])}, {levels:levels([0.1234,0.1235,0.1234,0.1235])},
    {levels:levels([0.99994,0.99995,0.99995,1.005])}, {levels:levels([0.000001,0.000049])},
    {levels:levels([NaN,Infinity,-1,-0,0.9988,1.01])}, {levels:levels([1e308,1e308])},
    {levels:[{side:'buy',qty:0,price:8},{side:'sell',qty:-1,price:1},{side:'unknown',qty:1,price:2},
             {side:'buy',qty:NaN,price:2},{side:'sell',qty:10,price:'1'},{side:'buy',qty:Infinity,price:1}]},
  ];
  // Repeated and out-of-order levels test ranking across all 60 UI depth choices.
  let seed = 261127;
  const random = () => (seed = (Math.imul(seed,1664525) + 1013904223) >>> 0);
  for (let i=0;i<32;i++) {
    const rows = Array.from({length:140},(_,j) => ({side:j % 2 ? 'sell':'buy',
      price:(5000+(j%2?1000:0)+random()%1000)/(i%2?100:10000), qty:random()%5}));
    cases.push({levels:rows});
  }
  for (const fields of cases) {
    const book = fields && {symbol:'US.TEST',active:true,read_at:100,levels:levels([98,101,100,100.01]),...fields};
    for (const source of ['buy','sell','mid','manual']) {
      for (const rank of [0,1,2,3,12,30,59,60,61,1.5,NaN]) {
        traces.push(evaluate(book,'US.TEST',{source,rank},100));
      }
    }
  }
  return traces;
}

const actual = replay(bookLimit);
const checksum = values => createHash('sha256').update(JSON.stringify(values)).digest('hex');
if (reference) {
  const file = readFileSync(resolve(reference,'web/src/bookLimit.ts'),'utf8');
  const js = ts.transpileModule(file,{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
  const legacy = await import('data:text/javascript;base64,'+Buffer.from(js).toString('base64'));
  const expected = replay(legacy.bookLimit);
  assert.deepEqual(actual,expected);
  console.log('V1 digest',checksum(expected));
}
assert.equal(checksum(actual),'1e28bd610d78e5ea329c9b2b411a3f4c515bee6ffe180d4a6ca08d5df3217c26');
console.log(actual.length,'book price and message pairs match frozen V1');

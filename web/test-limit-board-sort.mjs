import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {clock,columns,compareRows}=await loadTS('limitBoardSort');
const rows=[
 {symbol:'SH.1',name:'样本1',sealed_funds:9e4,change:-2,first_seal:93001,streak:2},
 {symbol:'SH.2',name:'样本2',sealed_funds:2e8,change:0,first_seal:100100,streak:2},
 {symbol:'SH.3',name:'样本3',sealed_funds:null,change:null,first_seal:999999,streak:null},
];
const sorted=(key,direction='descending')=>[...rows].sort((a,b)=>compareRows(a,b,{key,direction},'sealed')).map(r=>r.symbol);
assert.deepEqual(sorted('sealed_funds'),['SH.2','SH.1','SH.3']);
assert.deepEqual(sorted('sealed_funds','ascending'),['SH.1','SH.2','SH.3']);
assert.deepEqual(sorted('change'),['SH.2','SH.1','SH.3']);
assert.deepEqual(sorted('first_seal'),['SH.2','SH.1','SH.3']);
assert.deepEqual(sorted('first_seal','ascending'),['SH.1','SH.2','SH.3']);
assert.deepEqual(sorted('streak'),['SH.1','SH.2','SH.3']);
assert.equal(clock(93001),'09:30:01');
assert.equal(clock(0),'—');
assert.equal(clock(126099),'—');
assert.equal(new Set(columns.map(([key])=>key)).size,columns.length);
console.log('Limit board raw values, both directions, ties and missing times passed.');

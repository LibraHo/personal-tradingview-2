import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {browserInstance}=await loadTS('browserModel');
const {snapshotInput}=await loadTS('limitBoardHost');
const model=browserInstance();
function input(value){
 const bytes=new TextEncoder().encode(value),ptr=model.board_input(bytes.length);
 new Uint8Array(model.memory.buffer,ptr,bytes.length).set(bytes);
}
function render(part){
 const ptr=model.board_render(part);
 return new TextDecoder().decode(new Uint8Array(model.memory.buffer,ptr,model.board_len()));
}
const rows=[
 {symbol:'SH.1',name:'样本1',sealed_funds:9e4,change:-2,first_seal:93001,streak:2},
 {symbol:'SH.2',name:'样本2',sealed_funds:2e8,change:0,first_seal:100100,streak:2},
 {symbol:'SH.3',name:'样本3',first_seal:126099,last_seal:0},
];
const stale=model.board_begin(true),current=model.board_begin(true);
input(snapshotInput({sealed:rows,broken:[],dates:[],trade_date:'',updated:0}));
assert.equal(model.board_reply(stale,true),0);
assert.equal(model.board_reply(current,true),1);
const symbols=()=>[...render(6).matchAll(/<small>(.*?)<\/small>/g)].map(m=>m[1]);
assert.deepEqual(symbols(),['SH.1','SH.2','SH.3']);
assert.equal(render(3).match(/data-sort=/g).length,14);
assert.ok(render(6).includes('09:30:01'));
assert.match(render(6),/样本3.*?<td>—<\/td><td>—<\/td>/);
for(const [column,expected] of [[8,[2,1,3]],[8,[1,2,3]],[4,[2,1,3]],[5,[1,2,3]],[5,[2,1,3]]]){
 model.board_action(2,column);
 assert.deepEqual(symbols(),expected.map(n=>'SH.'+n));
}
console.log('Rust limit board sorted raw values, nulls, times and stale replies.');

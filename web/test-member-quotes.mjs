import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {browserInstance}=await loadTS('browserModel');
const core=browserInstance();
function write(data){
  const bytes=new TextEncoder().encode(JSON.stringify(data));
  const ptr=core.members_input(bytes.length);
  new Uint8Array(core.memory.buffer,ptr,bytes.length).set(bytes);
}
function html(part){
  const ptr=core.members_render(part);
  return new TextDecoder().decode(new Uint8Array(core.memory.buffer,ptr,core.members_size()));
}
const order=()=>Array.from(html(3).matchAll(/data-index='(\d+)'/g),m=>Number(m[1]));
write('board');
const ticket=core.members_begin();
write({rows:['A','B','C','D'].map(symbol=>({symbol,name:'<'+symbol+'>'}))});
assert.ok(core.members_reply(ticket,true));
write({quotes:[{symbol:'B',price:4,change_percent:-2},{symbol:'C',price:1,change_percent:0}]});
assert.ok(core.members_update(ticket,2,0));
assert.match(html(4),/2\/4/);
write({stale:true,quotes:[{symbol:'A',price:3,change_percent:1}]});
assert.ok(core.members_update(ticket,2,0));
assert.deepEqual(order(),[0,2,1,3]);
assert.match(html(4),/缺报价 1.*过期/);
assert.match(html(3),/\+1.00%/);
assert.doesNotMatch(html(3),/<A>/);
core.members_update(ticket,0,1);
assert.deepEqual(order(),[1,2,0,3]);
core.members_update(ticket,0,2);
assert.deepEqual(order(),[1,0,2,3]);
core.members_begin();
assert.equal(core.members_update(ticket,2,0),0);
assert.equal(html(3),'');
console.log('PASS member quotes, sorting, partial/stale batches and board isolation');

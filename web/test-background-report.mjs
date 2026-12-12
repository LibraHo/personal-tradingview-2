import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {createBackgroundReport}=await loadTS('backgroundReport');
const chart={symbol:'US.AAPL',period:'5m',mode:'extended',adjustment:'none'};
const task={id:'report-a',chart}, newer={id:'report-b',chart:{...chart,symbol:'US.MSFT'}};

for(const saved of [null,{}, {id:1,chart}, {id:'a',chart:{}}, {id:'a',chart:{symbol:''}}]){
  const {initial}=createBackgroundReport(saved);
  assert.equal(initial.busy,false);
  assert.equal(initial.pending,null);
}
const {step}=createBackgroundReport(null);
assert.equal(step('start').effect,'submit');
assert.equal(step('start').effect,'ignore'); // Second click before POST resolves.
const accepted=step('submitted',task);
assert.equal(accepted.busy,true);
assert.equal(accepted.pending,task);
assert.equal(step('start').effect,'ignore'); // Before React paints or if storage is disabled.
assert.equal(step('start',task).effect,'ignore');
assert.equal(step('failed',task,true,task.id).effect,'ignore');
assert.equal(step('done',newer,false,newer.id).effect,'ignore');
assert.equal(step('start').effect,'ignore');
assert.deepEqual(step('done',task,false,task.id),{effect:'done',busy:false,clear:true,pending:null});
assert.equal(step('done',task,false,task.id).effect,'ignore');
assert.equal(step('start').effect,'submit');
assert.equal(step('rejected').busy,false);
assert.equal(step('start',newer).effect,'watch'); // Another visit persisted its POST.

const restored=createBackgroundReport(task);
assert.equal(restored.initial.pending,task);
assert.equal(restored.step('start').effect,'ignore');
assert.deepEqual(restored.step('failed',task,false,newer.id),
  {effect:'failed',busy:false,clear:false,pending:null});
assert.equal(restored.step('start').effect,'submit');
assert.equal(restored.step('submitted',{chart}).effect,'invalid');
assert.equal(restored.step('start').effect,'submit');
console.log('Background analysis restoration, duplicate submits and late poll receipts passed.');

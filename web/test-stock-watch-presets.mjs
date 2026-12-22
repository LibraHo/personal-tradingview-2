import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {loadTS,loadFrozenTS} from './test-load-ts.mjs';

const {signalGroups:{缠论:chan,...signalGroups}}=await loadTS('stockWatchSignals');
const {catalog,operators,operand}=await loadTS('scannerEditor');
const reference=process.env.NAS_MARKET_V1_REFERENCE;
if(reference){
  const v1=await loadFrozenTS(reference,'stockWatchSignals');
  assert.deepEqual(Object.entries(signalGroups),Object.entries(v1.signalGroups));
  assert.equal(JSON.stringify(signalGroups),JSON.stringify(v1.signalGroups));
}
// Frozen from V1, including the order of groups, rules and parameter keys.
const hash=createHash('sha256').update(JSON.stringify(signalGroups)).digest('hex');
assert.equal(hash,'b454e6e63869f5e44f7aacb134103a6b699febee053bb621d1b470ee332b37f9');
assert.equal(Object.keys(signalGroups).length,16);
assert.deepEqual(chan.map(s=>s.rule.left.line),catalog.CHANLUN.lines);
for(const {rule} of chan) {
 assert.equal(rule.left.name,'CHANLUN');assert.equal(rule.op,'gte');assert.equal(rule.right.value,1);
}
const {createScanner}=await loadTS('scanPanelModel');
const panel=createScanner();
for(const signal of chan){
 const draft=panel.watchPlan({tab:'signals',group:'缠论',signal,period:'5m',live:true});
 assert.equal(draft.live,!signal.rule.left.line.endsWith('_LOCKED'));
 assert.equal(draft.rules[0].left.line,signal.rule.left.line);
}
assert.deepEqual(chan.slice(-6).map(s=>s.label),['顶背驰','底背驰','趋势顶背驰','趋势底背驰','盘整顶背驰','盘整底背驰']);
const signals=Object.values(signalGroups).flat();
assert.equal(signals.length,42);
const parameters=new Set();
for(const {rule:{left,op,right}} of [...signals,...chan]){
  assert.ok(Object.hasOwn(operators,op));
  for(const item of [left,right]){
    const standard=operand(item.name);
    assert.deepEqual(item.params,standard.params);
    assert.ok(!parameters.has(item.params),'preset edits must not leak to another operand');
    parameters.add(item.params);
    if(item.name!=='NUMBER'){
      assert.ok(catalog[item.name].lines.includes(item.line));
      assert.equal(item.value,standard.value);
    }
  }
}
console.log('16 stock watch groups and 42 rules match the frozen V1 catalog and order.');

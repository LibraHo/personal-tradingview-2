import {loadTS} from './test-load-ts.mjs';import assert from 'node:assert/strict';
const {normalizeDrawingRecords,drawingsForPeriod,updateDrawingRecords}=await loadTS('drawingTools');
const records=normalizeDrawingRecords({'US.SNDK:5m':[{id:'same',price:100,timeframeScope:'all'},{id:'local',price:110}],'US.SNDK:15m':[{id:'same',price:120}],'US.AAPL:5m':[{id:'other',price:200,timeframeScope:'all'}]},'horizontal');
assert.equal(records['US.SNDK:5m'][0].timeframeScope,'all');
let view=drawingsForPeriod(records,'US.SNDK','15m');assert.equal(view.length,2);assert.equal(new Set(view.map(x=>x.id)).size,2,'same IDs in different source periods remain distinct');
let edited=updateDrawingRecords(records,'US.SNDK','15m',view.map(x=>x.price===100?{...x,price:105}:x));
assert.equal(edited['US.SNDK:5m'][0].price,105);assert.equal(edited['US.SNDK:15m'][0].price,120);assert.equal(edited['US.SNDK:5m'][1].id,'local');
const shared=drawingsForPeriod(edited,'US.SNDK','15m').find(x=>x.price===105);
edited=updateDrawingRecords(edited,'US.SNDK','15m',drawingsForPeriod(edited,'US.SNDK','15m').filter(x=>x.id!==shared.id));assert.equal(edited['US.SNDK:5m'].length,1,'delete shared line at its source');
edited=updateDrawingRecords(edited,'US.SNDK','15m',view);assert.equal(edited['US.SNDK:5m'][1].price,100,'undo restores shared source identity');
// Restrict a shared line to the current viewing period; a collision must not overwrite a local line.
edited=updateDrawingRecords(records,'US.SNDK','15m',view.map(x=>x.price===100?{...x,timeframeScope:'current'}:x));
assert.equal(edited['US.SNDK:15m'].length,2);assert.equal(new Set(edited['US.SNDK:15m'].map(x=>x.id)).size,2);
assert.equal(drawingsForPeriod(edited,'US.SNDK','60m').length,0);assert.equal(edited['US.AAPL:5m'][0].price,200);
console.log('Drawing scope migration, cross-period display/edit/delete/undo, identity collisions and stock isolation passed');
// All editor kinds must preserve their original prices and timestamps after reload.
for(const kind of ['horizontal','trend','fib','measure']){
 const points=[{time:1700000000,price:100},{time:1700000300,price:kind==='measure'?100:110}];
 const geometry=kind==='horizontal'?{price:100}:kind==='measure'?{axis:'horizontal',points}:{points};
 const stock='SH.000001';
 const base=normalizeDrawingRecords({[stock+':5m']:[{id:'a',...geometry}]},kind);
 const local=drawingsForPeriod(base,stock,'5m');
 assert.equal(local.length,1);
 assert.equal(drawingsForPeriod(base,stock,'30m').length,0);
 const saved=updateDrawingRecords(base,stock,'5m',[{...local[0],timeframeScope:'all'}]);
 const restored=normalizeDrawingRecords(JSON.parse(JSON.stringify(saved)),kind);
 for(const period of ['5m','30m','60m','1d']){
   const visible=drawingsForPeriod(restored,stock,period);
   assert.equal(visible.length,1);
   assert.deepEqual(visible[0].points??visible[0].price,geometry.points??geometry.price);
 }
 const restricted=updateDrawingRecords(restored,stock,'5m',local);
 assert.equal(drawingsForPeriod(restricted,stock,'30m').length,0);
 assert.deepEqual(drawingsForPeriod(restricted,stock,'5m'),local);
}
const many=normalizeDrawingRecords({'US.SNDK:5m':Array.from({length:80},(_,i)=>({id:`shared-${i}`,price:100+i,timeframeScope:'all'}))},'horizontal');
const expanded=updateDrawingRecords(many,'US.SNDK','15m',[...drawingsForPeriod(many,'US.SNDK','15m'),{id:'new-local',price:200,timeframeScope:'current'}]);
assert.equal(expanded['US.SNDK:5m'].length,80);assert.equal(expanded['US.SNDK:15m'].length,1,'aggregate count must not delete shared objects');
const full=normalizeDrawingRecords({'US.SNDK:15m':Array.from({length:100},(_,i)=>({id:`local-${i}`,price:100+i}))},'horizontal');
assert.equal(updateDrawingRecords(full,'US.SNDK','15m',[...drawingsForPeriod(full,'US.SNDK','15m'),{id:'overflow',price:300}]),full,'full source bucket rejects update without trimming data');
const {measureLabel}=await loadTS('drawingTools');
const testTimes=[Date.parse('2025-04-03T15:00:00+08:00')/1000,Date.parse('2025-04-07T10:30:00+08:00')/1000,Date.parse('2025-04-07T11:30:00+08:00')/1000];
const measure=(a,b)=>measureLabel({id:'measure',axis:'horizontal',points:[{time:a,price:10},{time:b,price:10}]},testTimes,t=>new Date(t*1000).toISOString().slice(0,16));
assert.equal(measure(testTimes[2],testTimes[0]),'相隔 2 根 K 线 · 2025-04-07T03:30 → 2025-04-03T07:00');
assert.match(measure(testTimes[0],testTimes[0]),/相隔 0 根/);
assert.match(measure(testTimes[0]-1000,testTimes[1]),/区间未覆盖/);

const reference=process.env.NAS_MARKET_V1_REFERENCE||process.env.NAS_MARKET_V1_TRADE_REFERENCE;
if(reference){
 const {loadFrozenTS}=await import('./test-load-ts.mjs');
 const baseline=await loadFrozenTS(reference,'drawingTools'),actual=await loadTS('drawingTools');
 let checks=0;
 for(const symbol of ['US.Q','US.😀','SH.600000']){
  for(const period of ['1m','240m','1mo']){
   for(const id of [undefined,'','same','@'+symbol+':1m@deep@'+symbol+':1w@id',
                    'tail\n','line\u2028id','\udbff','a'.repeat(109)+'😀middle','市@1m']){
    const source={['other:'+period]:[{id,timeframeScope:'all'}],
      [symbol+':'+period]:[{id:'own',timeframeScope:'current'},{id:id,timeframeScope:'all'}],
      [symbol+':15m']:[{id:id,timeframeScope:'all'},{id:'local',timeframeScope:'current'}],
      [symbol+':unknown']:[{id:'legacy',timeframeScope:'all'}]};
    const a=baseline.drawingsForPeriod(source,symbol,period),b=actual.drawingsForPeriod(source,symbol,period);
    assert.deepEqual(b,a);assert.equal(b[0],a[0]);checks++;
    const operations=[[],[...a],[...a].reverse(),a.map(r=>({...r,timeframeScope:'current'})),
     [...a,{id,timeframeScope:'all'},{id,timeframeScope:'current'}],
     [...a,...Array.from({length:102},()=>({id,timeframeScope:'current'}))]];
    for(const edits of operations){
     const expected=baseline.updateDrawingRecords(source,symbol,period,edits);
     const got=actual.updateDrawingRecords(source,symbol,period,edits);
     assert.deepEqual(got,expected);assert.equal(got===source,expected===source);
     if(expected!==source)assert.equal(got['other:'+period][0],source['other:'+period][0]);
     checks++;
    }
   }
  }
 }
 console.log(checks+' drawing scope projections and updates matched frozen V1');
}

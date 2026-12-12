import assert from 'node:assert/strict';
import {loadTS,loadFrozenTS} from './test-load-ts.mjs';

const {copyDrawingRow,pasteDrawingRow,drawingEdits,drawingAction,canFinishPattern}=await loadTS('drawingEdits');
const first={time:1,price:100},last={time:2,price:120};
const state={
 horizontal:[{id:'h',price:100},{id:'j',price:120}],
 trend:[{id:'t',points:[first,last],extend:'right'}],
 measure:[{id:'m',axis:'vertical',points:[first,{...last,time:1}]}],
 fib:[{id:'f',points:[first,last],levels:[0,1],levelColors:{1:'#FF0000'}}],hidden:true
};
const symbol='US.AAPL',issues=[];
const candle={priceToCoordinate:v=>200-v,coordinateToPrice:y=>200-y};
const paste=(clip,overrides={})=>pasteDrawingRow(overrides.state??state,clip,overrides.symbol??symbol,
 overrides.candle??candle,overrides.ready??true,()=>'new',error=>issues.push(error));
assert.equal(copyDrawingRow(state,{kind:'trend',id:'missing'},symbol),null);
for(const kind of ['horizontal','trend','fib','measure']){
 const item=state[kind][0];
 const clip=copyDrawingRow(state,{kind,id:item.id},symbol);
 assert.deepEqual(clip.copy.item,item);
 assert.notEqual(clip.copy.item,item);
 assert.equal(paste(clip,{symbol:'US.MSFT'}),null);
 assert.equal(paste(clip,{ready:false}),null);
 const one=paste(clip),two=paste(one.clipboard);
 assert.equal(one.rows[0],item);
 assert.equal(one.clipboard.count,1);
 assert.equal(two.clipboard.count,2);
 assert.deepEqual(one.selection,{kind,id:'new'});
 const fallback=paste(clip,{candle:{priceToCoordinate:()=>null}});
 const prices=r=>kind==='horizontal'?[r.rows.at(-1).price]:r.rows.at(-1).points.map(p=>p.price);
 assert.deepEqual(prices(one),kind==='horizontal'?[112]:[112,132]);
 assert.deepEqual(prices(two),kind==='horizontal'?[124]:[124,144]);
 assert.deepEqual(prices(fallback),kind==='horizontal'?[100.5]:[100.5,120.5]);
}
const full=Array.from({length:100},(_,i)=>({id:'h'+i,price:100+i}));
const copy=copyDrawingRow(state,{kind:'horizontal',id:'h'},symbol);
assert.equal(paste(copy,{state:{...state,horizontal:full}}),null);
assert.match(issues.at(-1),/100/);
const shared={...full[0],id:'@US.AAPL:1d@line',timeframeScope:'all'};
assert.equal(paste(copy,{state:{...state,horizontal:[shared,...full.slice(1)]}}).rows.length,101);

const events=[];
const callbacks=Object.fromEntries([...Object.keys(state),'history','clear','issue'].map(k=>[k,value=>events.push([k,value])]));
const edits=drawingEdits(state,callbacks);
edits.remove({kind:'horizontal',id:'h'});
assert.equal(events[0][1],state);
assert.equal(events[2][1][0],state.horizontal[1]);
assert.equal(events[3][0],'clear');
events.length=0;
edits.undo(null);
assert.deepEqual(events,[]);
edits.undo(state);
assert.deepEqual(events.map(([key])=>key),['issue','horizontal','issue','trend','issue','fib','measure','hidden','clear','history']);
assert.equal(events[3][1],state.trend);
assert.deepEqual(events.at(-1),['history',null]);
events.length=0;
edits.visibility(true);
assert.deepEqual(events.map(([key])=>key),['history','hidden','clear']);
events.length=0;
assert.equal(edits.save('trend',[...full,shared,full[0]],true),false);
assert.deepEqual(events.map(([key])=>key),['issue']);

for(const price of [1.005,1.125,0.123456,0.00001]){
 const digits=price>=1?2:4;
 assert.equal(drawingAction('horizontal',price,null,null).price,Number(price.toFixed(digits)));
}
for(const tool of ['trend','fib']){
 assert.equal(drawingAction(tool,0,1,null),null);
 assert.deepEqual(drawingAction(tool,100,1,null),{action:'start',point:first});
 assert.equal(drawingAction(tool,120,1,first),null);
 const line=drawingAction(tool,120,0,first);
 assert.equal(line.action,tool);
 assert.equal(line.points[0],first);
 assert.deepEqual(line.points[1],{time:0,price:120});
}
assert.equal(drawingAction('measureTime',120,1,first),null);
assert.equal(drawingAction('measurePrice',100.001,2,first),null);
assert.deepEqual(drawingAction('measurePrice',100,2,first,[],undefined,true).points,[first,first]);
assert.deepEqual(drawingAction('measureTime',120,2,first).points,[first,{time:2,price:100}]);
assert.deepEqual(drawingAction('measurePrice',120,2,first).points,[first,{time:1,price:120}]);
for(const tool of ['measurePrice','flag']){
 assert.equal(drawingAction(tool,.00001,1,null),null);
 assert.equal(drawingAction(tool,1,0,null),null);
 assert.equal(drawingAction(tool,1,4102444801,null),null);
 assert.equal(drawingAction(tool,1,4102444800,null).point.time,4102444800);
}
const anchors=[first,last,{time:3,price:100},{time:4,price:120}];
for(const tool of ['doubleTop','doubleBottom','flag','multiTop','multiBottom']){
 const multi=tool.startsWith('multi');
 assert.match(drawingAction(tool,100,4,null,anchors).message,/从左到右/);
 assert.equal(drawingAction(tool,100,5,null,anchors).finish,!multi);
 assert.deepEqual([3,4,5,6,7].map(n=>canFinishPattern(tool,n)),[false,false,multi,false,multi]);
}
const grid={logical:-1.5,first:100,last:200,lastIndex:3,step:10};
assert.equal(drawingAction('flag',100,null,null,[],grid).point.time,90);
assert.equal(drawingAction('flag',100,null,null,[],{...grid,logical:3.5}).point.time,210);
assert.equal(drawingAction('measureTime',100,null,null,[],grid),null);

// The drawing model returns index pairs so the host retains the exact points.
const patterns=await loadTS('patternTools');
const reference=process.env.NAS_MARKET_V1_REFERENCE;
const original=reference&&await loadFrozenTS(reference,'patternTools');
const labels=[['doubleBottom','W 底'],['doubleTop','M 顶'],['multiBottom','多重底'],['multiTop','多重顶'],['flag','旗形']];
assert.deepEqual(Object.entries(patterns.patternNames),labels);
for(const unknown of ['trend','constructor','__proto__','Flag'])assert.equal(patterns.isPattern(unknown),false);
const highFirst=['高点','低点','高点','低点','高点'];
const lowFirst=['低点','高点','低点','高点','低点'];
const expectedHints={doubleBottom:highFirst,doubleTop:lowFirst,multiBottom:lowFirst,multiTop:highFirst,
 flag:['旗杆起点','旗杆终点／通道第一侧起点','对侧起点','第一侧终点','对侧终点']};
for(const [tool,label] of labels){
 assert.equal(patterns.isPattern(tool),true);
 assert.equal(patterns.multi(tool),tool.startsWith('multi'));
 assert.deepEqual(Array.from({length:5},(_,i)=>patterns.anchorHint(tool,i)),expectedHints[tool]);
 assert.equal(patterns.patternSegmentName('pane-2-'+tool+'-003'),label+' · 线段 4');
 for(let size=0;size<=8;size++){
  const points=Array.from({length:size},(_,i)=>({time:i+1,price:10+i}));
  const edges=tool==='flag'?[[0,1],[1,2],[1,3],[2,4]].filter(([,b])=>b<size):
   points.slice(1).map((_,i)=>[i,i+1]);
  const projected=patterns.patternSegments(tool,points);
  assert.equal(projected.length,edges.length);
  edges.forEach(([a,b],i)=>{
   assert.equal(projected[i][0],points[a]);
   assert.equal(projected[i][1],points[b]);
  });
  if(original){
   assert.deepEqual(projected,original.patternSegments(tool,points));
   assert.equal(patterns.anchorHint(tool,size),original.anchorHint(tool,size));
  }
 }
}
assert.equal(patterns.anchorHint('flag',5),undefined);
for(const id of ['flag-1','a-flag--1','a-trend-1','a-multiTop-１','a-flag-1.5','a-flag-1x','a-flag-']){
 assert.equal(patterns.patternSegmentName(id),undefined);
}
assert.equal(patterns.patternSegmentName('a-flag-1000000000000000000000'),'旗形 · 线段 1e+21');

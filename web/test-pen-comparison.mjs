import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {freeRange,measurePen,manualPen,choosePen,compareStrength,distanceToPen}=await loadTS('penComparison');
const {macd}=await loadTS('indicatorMath');
const {chanOverlay}=await loadTS('chanOverlay');
const bars=Array.from({length:58},(_,i)=>({time:i,close:13+Math.sin(i/3)}));
const a=manualPen({time:40,price:8},{time:35,price:10});
const c=manualPen({time:45,price:10},{time:50,price:7});
assert.deepEqual(choosePen([c],a),[a,c]);
for(const bad of [a,{...a,p1:12,from:46,to:50},{...a,from:38,to:45},{...a,p0:8}]){
 assert.equal(typeof choosePen([a],bad),'string');
}
const hist=bars.map(()=>0),dif=bars.map(()=>0);
hist.splice(35,6,-50,-1,2,-2,-1,-3);
hist.splice(45,6,-70,-1,1,-1,-1,-1);
dif[37]=-6;dif[49]=-5;
const lines={hist,macd:dif};
// A brush includes both edges, regardless of drag direction or Chan pivots.
const raw=bars.map(b=>({...b,high:b.time===38?99:20,low:b.time===39?3:10}));
const interval=freeRange(raw,40,35);
assert.deepEqual(interval,freeRange(raw,35,40));
assert.equal(freeRange(raw,200,280),null);
const whole=measurePen(raw,lines,interval,-1);
assert.deepEqual([whole.area,whole.positive,whole.negative,whole.count,whole.high,whole.low],[57,2,57,6,99,3]);
assert.equal(measurePen(raw,lines,interval,1).area,2);
assert.equal(measurePen(raw,lines,freeRange(raw,35,35),-1).slope,null);
assert.equal(measurePen(raw,lines,freeRange(raw,35,35),-1).area,50);
const measured=measurePen(bars,lines,a);
assert.deepEqual([measured.area,measured.peak,measured.dif,measured.count,measured.slope],[7,3,-6,5,-4]);
const second=measurePen(bars,lines,c);
assert.deepEqual(compareStrength(measured,second),{extreme:true,votes:3});
assert.equal(compareStrength(measured,{...second,p1:8}).extreme,false);
assert.equal(compareStrength({...measured,area:0},second).votes,null);
assert.equal(measurePen(bars,lines,{...a,from:33}).warm,false);
assert.equal(measurePen(bars,lines,{...a,from:-1}),null);
assert.equal(measurePen(bars,lines,{...a,p1:13}).area,2);
assert.equal(distanceToPen({x:4,y:6},0,0,8,12),0);
const calc=macd(bars.map(b=>b.close),12,26,9);
const sample=measurePen(bars,calc,a);
assert.equal(sample.area,calc.hist.slice(36,41).reduce((n,v)=>n+Math.max(0,-v),0));
const host={requestUpdate(){},series:{priceToCoordinate:v=>v*10},chart:{timeScale:()=>({timeToCoordinate:v=>v*10}),subscribeCrosshairMove(){}}};
for(const mode of ['confirmed','recursive','reference']){
 const layer=chanOverlay({strokes:[[35,10],[40,8]],analysis:{pens:[a]}},true,{structureMode:mode});
 layer.attached(host);
 assert.equal(layer.pickPen({x:375,y:90}).source,mode==='reference'?'参考':'锁定');
 assert.equal(layer.pickPen({x:375,y:4}),null);
 layer.update({pens:false});assert.equal(layer.pickPen({x:375,y:90}),null);
}
console.log('Manual and snapped pens, end-inclusive MACD, warm-up, lower low, independent slope and overlap checks passed');

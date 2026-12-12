import ts from 'typescript';import {readFileSync} from 'node:fs';import assert from 'node:assert/strict';
const js=ts.transpileModule(readFileSync(new URL('./src/chartViewport.ts',import.meta.url),'utf8'),{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
const {createViewport,recentLogicalRange,resetChartViewport}=await import('data:text/javascript;base64,'+Buffer.from(js).toString('base64'));
const geometry=createViewport(await WebAssembly.compile(readFileSync(new URL('./src/wasm/candles.wasm',import.meta.url))));
assert.deepEqual(recentLogicalRange(geometry,1000,960),{from:880,to:1005});
assert.deepEqual(recentLogicalRange(geometry,50,960),{from:0,to:55});
assert.deepEqual(recentLogicalRange(geometry,1000,320),{from:960,to:1005});
assert.equal(recentLogicalRange(geometry,0,960),null);
assert.ok(recentLogicalRange(geometry,10000,2400).from>=9840,'large histories must not be squeezed into one screen');
const price=[],ranges=[];
const chart={paneSize:()=>({width:960,height:320}),panes:()=>[0,1].map(i=>({priceScale:()=>({applyOptions:o=>price.push({i,...o})})})),timeScale:()=>({width:()=>960,applyOptions:()=>{},setVisibleLogicalRange:r=>ranges.push(r)})};
resetChartViewport(chart,1000,geometry);
assert.equal(price.length,2);assert.ok(price.every(o=>o.autoScale===true&&o.mode===0&&o.scaleMargins.top>0&&o.scaleMargins.bottom>0));
assert.deepEqual(ranges,[{from:880,to:1005}]);
const linksSource=ts.transpileModule(readFileSync(new URL('./src/chartLinks.ts',import.meta.url),'utf8'),{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
const {createChartLinks}=await import('data:text/javascript;base64,'+Buffer.from(linksSource).toString('base64'));
const module=await WebAssembly.compile(readFileSync(new URL('./src/wasm/candles.wasm',import.meta.url)));
let now=100;const links=createChartLinks(module,()=>now),received=[];
const range={from:1,to:2};
const tile=id=>({chart:{timeScale:()=>({setVisibleRange:r=>{received.push([id,r]);links.range(id,r,true)}})}});
for(const id of [0,1,2]){links.set(id,tile(id));links.ready(id,true)}
now=200;links.ready(0,true);
links.range(0,range,true);assert.deepEqual(received,[],'initial fit stays local');
now=450;links.range(0,range,false);assert.deepEqual(received,[],'programmatic update stays local');
links.range(0,range,true);assert.deepEqual(received,[[1,range],[2,range]],'recursion suppressed and ordinary updates preserve initial deadline');
received.length=0;now=799;links.range(1,range,true);assert.deepEqual(received,[],'late notification ignored');
links.ready(2,false);now=800;links.range(1,range,true);assert.deepEqual(received,[[0,range]]);
links.set(0,tile(0));links.ready(0,true);received.length=0;now=900;links.range(0,range,true);assert.deepEqual(received,[]);
links.delete(1);links.ready(2,true);now=1150;links.range(0,range,true);assert.deepEqual(received,[[2,range]],'replacement and removed panes');

// Crosshairs require a live source but do not wait for the range fit timer.
const group=createChartLinks(module,()=>now),events=[],move={time:30,point:{x:12,y:20}};
const pane=(id,x,price,onProject=()=>{})=>({
 chart:{
  timeScale:()=>({timeToCoordinate:t=>{assert.equal(t,30);return x},setVisibleRange:()=>events.push([id,'range'])}),
  setCrosshairPosition:(p,t)=>{events.push([id,p,t]);onProject()},
  clearCrosshairPosition:()=>events.push([id,'clear'])
 },
 candle:{coordinateToPrice:y=>{assert.equal(y,20);return price}},
 showFreeCrosshair:x=>events.push([id,'show',x])
});
group.set(0,pane(0,10,10));
group.set(1,pane(1,null,45));
group.set(2,pane(2,7,NaN));
group.set(3,pane(3,0,0,()=>{
 assert.equal(group.busy(),true);
 group.cross(3,move);group.range(3,range,true);
}));
for(const id of [1,2,3])group.ready(id,true);
group.cross(0,move);group.cross(9,move);
assert.deepEqual(events,[],'loading and removed sources cannot drive other panes');
group.ready(0,true);
group.cross(0,move);
assert.deepEqual(events.splice(0),[
 [1,'clear'],[1,'show',null],[2,'clear'],[2,'show',null],[3,0,30],[3,'show',0]
],'unmatched timestamps and invalid prices clear only affected panes');
assert.equal(group.busy(),false);
group.ready(1,false);
group.get(1).chart.timeScale=()=>{events.push('probed unready pane');throw Error('loading')};
group.get(2).chart.timeScale=()=>{throw Error('different calendar')};
now+=350;
group.cross(0,move);
assert.deepEqual(events.splice(0),[
 [1,'clear'],[1,'show',null],[2,'clear'],[2,'show',null],[3,0,30],[3,'show',0]
],'an exception in a changing calendar does not interrupt later panes or allow reentry');
group.cross(0,{});
assert.deepEqual(events.splice(0),[1,2,3].flatMap(id=>[[id,'clear'],[id,'show',null]]));

// Recreating a later pane during synchronous notification must not deliver
// the old event to the new owner of the same index.
group.set(1,pane(1,8,51,()=>{
 group.set(3,pane(3,22,99));group.ready(3,true);
}));
group.ready(1,true);group.delete(2);
group.cross(0,move);
assert.deepEqual(events.splice(0),[[1,51,30],[1,'show',8]]);
group.delete(1);group.cross(0,move);
assert.deepEqual(events.splice(0),[[3,99,30],[3,'show',22]]);
group.defer(0);now+=349;group.range(0,range,true);assert.deepEqual(events,[]);
now++;group.range(0,range,true);assert.deepEqual(events,[[3,'range']]);
console.log('Viewport ranges, linked readiness, reload, delayed feedback and crosshair isolation passed.');

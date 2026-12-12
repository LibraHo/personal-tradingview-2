import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {copyDrawingRow,pasteDrawingRow,drawingEdits}=await loadTS('drawingEdits');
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

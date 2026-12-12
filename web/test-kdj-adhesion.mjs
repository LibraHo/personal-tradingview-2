import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {kdjAdhesion} = await loadTS('kdjAdhesion');
const low = [23,25,19], high = [77,75,81], wide = [78,75,84], mid = [50,50,50];
function runs(rows, spread=6, bars=3) {
  return kdjAdhesion(Object.fromEntries(['k','d','j'].map((key,i)=>[key,rows.map(row=>row[i])])),spread,bars);
}
assert.deepEqual(runs([high,high,high]), []); // Last candle is still forming.
assert.deepEqual(runs([high,high,high,high,wide,low,low,low,mid]), [
  {first:2,last:3,side:'high'}, {first:7,last:7,side:'low'},
]);
assert.deepEqual(runs([low,low,mid,low,low,mid]), []);
assert.deepEqual(runs([low,low,low,mid],5), []);
assert.deepEqual(runs([wide,wide,mid],9,2), [{first:1,last:1,side:'high'}]);
assert.deepEqual(runs([low,low,[null,null,null],low,low,mid]), []);
assert.deepEqual(runs([high,high,low,low,mid],6,2), [{first:1,last:1,side:'high'},{first:3,last:3,side:'low'}]);
assert.deepEqual(runs([[75,75,75],[25,25,25],mid],6,1), [{first:0,last:0,side:'high'},{first:1,last:1,side:'low'}]);
console.log('KDJ adhesion boundaries, confirmation, duration, resets and user parameters passed');

const reference=process.env.NAS_MARKET_V1_REFERENCE||process.env.NAS_MARKET_V1_TRADE_REFERENCE;
if(reference){
 const {loadFrozenTS}=await import('./test-load-ts.mjs');
 const old=await loadFrozenTS(reference,'kdjAdhesion');
 const {adhesionBackground}=await loadTS('kdjAdhesion');
 const {readFileSync}=await import('node:fs');
 const wasm=new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('./src/wasm/candles.wasm',import.meta.url))),{canvas:{label(){},rect(){}}}).exports;
 let count=0;
 function outcome(fn){
  try{return fn()}catch(e){return [e.name,e.message]}
 }
 for(const n of [0,1,3,14,68,151])for(const spread of [0,1e-12,3,4,6,Infinity])
  for(const duration of [0,1,2,3,2.5,9,NaN]){
   const chart={k:[],d:[],j:[]};
   for(let i=0;i<n;i++){
    const base=[76,24,55][Math.floor(i/11)%3];
    chart.k.push(i%31===17?null:base);chart.d.push(i%19===9?NaN:base+1);
    chart.j.push(i%43===13?null:base+(i%4));
   }
   assert.deepEqual(outcome(()=>kdjAdhesion(chart,spread,duration)),outcome(()=>old.kdjAdhesion(chart,spread,duration)));
   count++;
  }
 const bars=Array.from({length:12},(_,i)=>({time:100+i*60}));
 const segments=[{first:0,last:1,side:'high'},{first:3,last:4,side:'low'},{first:5,last:11,side:'high'}];
 function paint(fn,x,width,spacing,missing){
  const calls=[];
  const primitive=fn(segments,bars,wasm);
  const scale={options:()=>({barSpacing:spacing}),timeToCoordinate:t=>{calls.push(['x',t]);const i=(t-100)/60;return i===missing?null:x+i*spacing}};
  const ctx={save(){calls.push('save')},restore(){calls.push('restore')},fillRect(...args){calls.push([this.fillStyle,...args])}};
  const draw=()=>primitive.paneViews()[0].renderer().draw({useMediaCoordinateSpace:fn=>fn({context:ctx,mediaSize:{width,height:55}})});
  draw();primitive.attached({chart:{timeScale:()=>scale},requestUpdate(){calls.push('update')}});draw();primitive.detached();draw();
  return calls;
 }
 for(const x of [-70,0,.5,30])for(const width of [0,7.25,35,120])for(const spacing of [.5,4,9.5])
  for(const missing of [-1,0,4,11]){
   assert.deepEqual(paint(adhesionBackground,x,width,spacing,missing),paint(old.adhesionBackground,x,width,spacing,missing));
   count++;
  }
 console.log(count+' frozen V1 KDJ and canvas comparisons');
}

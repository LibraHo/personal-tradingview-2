import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {loadTS} from './test-load-ts.mjs';
const {fengyun}=await loadTS('fengyun');
const {macd,macdDisplay}=await loadTS('indicatorMath');
const bars=Array.from({length:260},(_,i)=>({
 time:i+1,close:100+4*Math.sin(i/6)+Math.cos(i/19),volume:10000+(i*317)%4000,
}));
const series=rows=>{
 const v=macd(rows.map(b=>b.close),12,26,9);
 return {...v,hist:macdDisplay(v.hist)};
};
const values=series(bars),f=fengyun(bars,values,{},false);
const {macdHistogramColor,indicatorDefaultColor}=await loadTS('histogramColors');
assert.equal(f.colors.energy,'#e2eaf5');
const light=fengyun(bars,values,{},true);
assert.equal(light.colors.energy,'#33465d');
assert.deepEqual(light.energy,f.energy);
assert.equal(light.data('量能')[1].color,light.colors.energy);
const tinted=fengyun(bars,values,{fadeFallingLines:true},false);
const saved={macd:'#286cb3',signal:'#dd9624',positiveWeak:'#accabc',negativeStrong:'#ce5a62'};
const custom=fengyun(bars,values,{},false,saved);
for(const key of ['macd','signal']){
 const base=indicatorDefaultColor('MACD',key);
 assert.ok(f.data(key).every(row=>row.color===base));
 assert.ok(custom.data(key).every(row=>row.color===saved[key]));
 const points=tinted.data(key);
 for(let i=1;i<bars.length;i++){
  assert.equal(points[i-1].color,tinted.color(key,i));
  assert.equal(points[i-1].color===base,values[key][i]>=values[key][i-1]);
 }
}
const flat=fengyun(bars.slice(0,2),{macd:[1,1],signal:[1,1],hist:[0,0]},{fadeFallingLines:true},true,saved);
assert.equal(flat.color('macd',1),saved.macd);
assert.equal(flat.color('signal',1),saved.signal);
const sample={macd:[0,1,0,-1],signal:[0,0,1,0],hist:[2,1,-2,-1]};
const palette=fengyun(bars.slice(0,4),sample,{},false);
assert.deepEqual(sample.hist.map((_,i)=>palette.color('hist',i)),['#26A69A','#B2DFDB','#FF5252','#FFCDD2']);
let obv=0,fast=0,slow=0,smoothed=0;
const waves=[];
const span=a=>Math.max(...a)-Math.min(...a);
for(let i=0;i<bars.length;i++){
 const start=Math.max(i-99,0);
 if(i)obv+=Math.sign(bars[i].close-bars[i-1].close)*bars[i].volume;
 fast=fast*.5+obv*.5;
 slow=slow*.8+obv*.2;
 smoothed=(smoothed+fast-slow)*.5;
 waves.push(smoothed);
 const range=span(waves.slice(start));
 const energy=range?smoothed*span(values.macd.slice(start,i+1))/range/2:0;
 assert.ok(Math.abs(f.energy[i]-energy)<1e-10,'scaled OBV at '+i);
 assert.equal(f.lamp(i),energy-f.energy[i-1]>.001);
 assert.equal(custom.color('hist',i),macdHistogramColor(values.hist[i],values.hist[i-1],saved));
 // The last bar in each prefix must match its historical value in the full chart.
 const prefix=bars.slice(0,i+1),part=fengyun(prefix,series(prefix),{},true);
 assert.deepEqual(part.notes(i),f.notes(i));
 assert.equal(part.energy[i],f.energy[i]);
 assert.equal(part.fib(i),f.fib(i));
}
const histogram=[...Array(60).fill(1),0,...Array(60).fill(-1),1];
const test=(hist,dea=hist.map(()=>-1),p={})=>fengyun(bars.slice(0,hist.length),
 {macd:hist.map((h,i)=>h/2+dea[i]),signal:dea,hist},p,false);
const run=test(histogram);
for(const start of [0,61])assert.deepEqual(histogram.slice(start,start+60)
 .flatMap((_,i)=>run.fib(start+i)?[run.count(start+i)]:[]),[1,2,3,5,8,13,21,34,55]);
assert.equal(run.count(60),0);
assert.equal(run.count(121),1);
assert.equal(test([0,.2],[-.2,-.2]).signal(1),1);
assert.equal(test([0,.2],[-.1,-.1]).signal(1),0);
assert.equal(test([0,.2],[-.05,-.05]).signal(1),0);
assert.equal(test([0,.002],[-.007,-.007],{fyLow:false}).signal(1),0);
const {macdDisplayOptions,macdEditableParams,macdDisplayItems}=await loadTS('macdVisibility');
const legacy={fengyun:true,fast:12,fyLight:false,fyLow:true,fadeFallingLines:true};
const migrated=macdEditableParams(legacy);
assert.equal(migrated.fast,12);
assert.ok(!Object.hasOwn(migrated,'fengyun'));
assert.deepEqual(macdDisplayOptions(legacy),macdDisplayOptions(migrated));
assert.equal(migrated.fyEnergy,true);
assert.equal(migrated.fyLight,false);
assert.ok(!Object.values(macdDisplayOptions({})).some(Boolean));
assert.ok(!Object.values(macdDisplayOptions({...legacy,fengyun:false})).some(Boolean));
for(const [key] of macdDisplayItems){
 const enabled=macdDisplayOptions({[key]:true});
 assert.deepEqual(Object.keys(enabled).filter(k=>enabled[k]),[key]);
}
const onlyBag=macdDisplayOptions({fyLow:true});
const low=test([0,.002],[-.007,-.007],onlyBag);
assert.deepEqual(low.notes(1),['低位金叉 · 钱袋']);
assert.equal(low.energy,null);
assert.equal(low.lamp(1),false);
assert.equal(low.fib(1),false);
assert.equal(test([0,.2]).signal(1),1);
assert.equal(test([-.1,.1,-.1,.1,-.1,.1],[0,1,1,1,1,1]).signal(3),2);
const hist=Array(31).fill(-1);
hist[18]=-2;hist[20]=-3;hist[29]=-4;
const rev=test(hist);
assert.deepEqual(hist.flatMap((_,i)=>rev.signal(i)&4?[i]:[]),[19,30]);
const muted=test(hist,undefined,{fyTurn:false,fyEnergy:false,fyLight:false,fyFib:false});
assert.equal(muted.energy,null);
assert.deepEqual(muted.notes(19),[]);
const gap=bars.map((b,i)=>i===120?{...b,volume:null}:b);
const g=fengyun(gap,values,{},false);
assert.equal(g.energy[120],null);
assert.equal(g.data('量能')[119].color,'transparent');
assert.equal(g.data('量能')[120].value,undefined);
assert.equal(g.lamp(120)||g.lamp(121),false);
assert.ok(g.notes(120).includes('缺成交量'));
assert.ok(fengyun(bars.map(b=>({...b,volume:0})),values,{},true).energy.every(x=>x===0));
assert.deepEqual(series(bars),values);
assert.equal(fengyun([],series([]),{},false).energy.length,0);
assert.equal(test([-.1,.1],undefined,{fyLow:false}).signal(1),0);
assert.equal(test([-.1,.1,-.1,.1],[0,1,1,1],{fySecond:false}).signal(3),0);
const {linePainter}=await loadTS('indicatorLine');
const painter=linePainter(new WebAssembly.Module(readFileSync(new URL('./src/wasm/candles.wasm',import.meta.url))));
function strokes(color,outline){
 const result=[];
 const context={beginPath(){},moveTo(){},lineTo(){},setLineDash(d){this.dashes=d},
  stroke(){result.push([this.strokeStyle,this.lineWidth,this.lineDashOffset,...this.dashes])}};
 painter.paint({context,horizontalPixelRatio:2,verticalPixelRatio:2},{
  items:[{x:1,y:2,color},{x:11,y:4,color}],range:{from:0,to:2},spacing:10,
  style:{lineWidth:3,lineVisible:true,lineType:0,lineStyle:2,lineOutline:outline},
 });
 return result;
}
const plain=strokes(f.colors.energy),outlined=strokes(f.colors.energy,'#000000');
assert.equal(plain.length,1);
assert.deepEqual(outlined[1],plain[0]);
assert.equal(outlined[0][0],'#000000');
assert.ok(outlined[0][1]>outlined[1][1]);
assert.deepEqual(outlined[0].slice(2),outlined[1].slice(2));
assert.deepEqual(strokes('transparent','#000000'),strokes('transparent'));
console.log('MACD volume, outline, gaps, signals, Fibonacci, all 260 prefixes and isolation passed');

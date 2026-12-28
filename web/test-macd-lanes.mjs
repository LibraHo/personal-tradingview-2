import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {packLane,macdBands,drawLanes}=await loadTS('macdLanes');
const {sizeStrips}=await loadTS('macdExtension');

for(const width of [160,318,420,900,1190]){
 for(const n of [0,1,3,9,36,80]){
  const items=Array.from({length:n},(_,i)=>({id:i,x:[0,width,22,width/2,i*7%width][i%5],width:19+(i%4)*9}));
  const before=structuredClone(items);
  const packed=packLane(items,width);
  assert.deepEqual(items,before);
  assert.equal(packed.length,n);
  assert.equal(new Set(packed.map(p=>p.item.id)).size,n);
  let right=0;
  for(const {cx,span} of packed){
   assert.ok(span>0&&Number.isFinite(cx));
   assert.ok(cx-span/2>=right-1e-6);
   right=cx+span/2;
   assert.ok(right<=width+1e-6);
  }
 }
}
const options={upper:true,lower:true,numbers:true,icons:true};
for(const height of [80,120,160,193,320]){
 const bands=macdBands(height,.25,.08,options);
 assert.ok(bands.upperText<bands.upperDot&&bands.upperDot<bands.numbers);
 assert.ok(bands.numbers<height*.25+bands.above);
 assert.ok(bands.above+bands.below+height*.33<height);
 assert.ok(height*.92-bands.below<bands.icons);
 assert.ok(bands.icons<bands.lowerDot&&bands.lowerDot<bands.lowerText&&bands.lowerText<height);
}
const points=[0,3,4,109,110,195,195,217,295,300];
const entries=points.map((x,i)=>({x,label:'底结构形成',hint:String(i),color:'#f698dd'}));
const labels=[],icons=[],dots=[];
const ctx=new Proxy({measureText:s=>({width:s.length*11}),fillText:(s,x,y)=>labels.push({s,x,y})},{get:(object,key)=>object[key]??(()=>{})});
drawLanes({ctx,width:300,bands:macdBands(192,.18,.08,options),muted:'white',dots,
 labels:[[],entries],icons:[1,2,4].map(flag=>({x:30,color:'yellow',flag,hint:String(flag)})),
 counts:[{x:30,label:'13',hint:'正柱 13 根'}],symbol:flag=>icons.push(flag)});
assert.deepEqual(icons,[1,2,4]);
assert.deepEqual(dots.filter(d=>d.labelY!==undefined).map(d=>d.x),points);
assert.equal(labels.length,points.length+1);
assert.equal(dots.length,points.length+4);

for(const height of [160,192]){
 const bands=macdBands(height,.18,.08,options,true);
 const denseDots=[];
 labels.length=0;
 drawLanes({ctx,width:300,bands,muted:'white',dots:denseDots,
  labels:[entries,entries],icons:[],counts:[],symbol:()=>assert.fail()});
 assert.equal(labels.length,points.length*2);
 assert.equal(new Set(labels.map(p=>p.y)).size,4);
 for(const side of [0,1]){
  const group=denseDots.slice(points.length*side,points.length*(side+1));
  assert.deepEqual(group.map(d=>d.x).sort((a,b)=>a-b),points);
  for(const d of group){
   assert.ok(d.left>=0&&d.right<=300&&d.right>d.left);
   assert.ok(side?d.labelY>bands.icons:d.labelY<bands.numbers);
  }
 }
}

const panes=[2,1,1,1].map(weight=>({getStretchFactor:()=>weight,setStretchFactor:v=>{weight=v}}));
const layout=[{id:'m',target:1,strip:false,macd:true},{id:'s',target:2,strip:false,compact:true},{id:'v',target:3,strip:false}];
sizeStrips(panes,[],layout,730);
assert.ok(panes[1].getStretchFactor()>1);
assert.ok(panes[0].getStretchFactor()>=5*.39-1e-6);
panes[1].setStretchFactor(.87);
sizeStrips(panes,layout,layout.map(p=>({...p,macd:false})),640);
assert.equal(panes[1].getStretchFactor(),.87);
console.log('MACD labels, edge anchors, repeated timestamps, same-bar icons and resize preservation passed');

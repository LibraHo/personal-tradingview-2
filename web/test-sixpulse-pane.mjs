import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const current=await loadTS('sixpulsePanel');

const names=['MACD','KDJ','RSI','LWR','BBI','MTM'];
function paint(module,{size=20,spacing=2,width=150,height=110,range={from:0,to:size-1},
  options={},left=56,missing=-1,gradient=false}={}){
 const bars=Array.from({length:size},(_,i)=>({time:100+i}));
 const values=Object.fromEntries(names.map((name,j)=>[name,bars.map((_,i)=>[null,1,0,2][(i+j)%4])]));
 values.SCORE=bars.map((_,i)=>i===3?null:i%7);
 const calls=[];
 const ctx=new Proxy({},{
  get:(_,op)=>(...args)=>calls.push([op,...args]),
  set:(_,op,value)=>{calls.push([op,value]);return true},
 });
 const pane=module.sixPulsePanel(bars,values,{up:'#abcdef',down:'invalid'},options);
 let cross;
 const scale={
  getVisibleLogicalRange:()=>range,
  options:()=>({barSpacing:spacing}),
  timeToCoordinate:t=>{const i=t-100;calls.push(['x',i]);return i===missing?null:left+i*spacing},
 };
 const chart={
  timeScale:()=>scale,
  options:()=>({layout:{textColor:'#fff',background:gradient?{topColor:'#123'}:{color:'#456'}}}),
  subscribeCrosshairMove:fn=>{cross=fn;calls.push(['subscribe'])},
  unsubscribeCrosshairMove:fn=>{assert.equal(fn,cross);calls.push(['unsubscribe'])},
 };
 const series={};
 const [view]=pane.paneViews();
 assert.equal(view.zOrder(),'top');
 const draw=()=>view.renderer().draw({useMediaCoordinateSpace:fn=>fn({context:ctx,mediaSize:{width,height}})});
 draw();
 pane.attached({chart,series,requestUpdate:()=>calls.push(['update'])});
 draw();
 for(const time of [103,102,999,undefined]){cross({time});draw()}
 pane.detached();draw();
 assert.equal(calls[0][0],'subscribe');
 assert.equal(calls.at(-1)[0],'unsubscribe');
 return calls;
}
const commands=paint(current);
// Every candle retains a column, independent of the cursor.
assert.deepEqual(commands.filter(([op])=>op==='x').map(([,i])=>i),
 Array(5).fill(Array.from({length:20},(_,i)=>i)).flat());
for(const spacing of [0.5,2,4,6,6.9,7,10]){
 const calls=paint(current,{spacing,size:21,width:440});
 const frames=[];
 for(const [op,i] of calls){
  if(op==='update')frames.push([]);
  if(op==='x')frames.at(-1).push(i);
 }
 for(const [op,, ,r] of calls)if(op==="arc")assert.ok(2*r<=spacing);
 for(const frame of frames){
  assert.deepEqual(frame,frames[0]);
  assert.equal(frame.at(-1),20);
  assert.deepEqual(frame,Array.from({length:21},(_,i)=>i));
 }
}
assert.ok(commands.some(([op,t])=>op==='fillText'&&t==='六脉神剑 · 光标共振 数据不足'));
assert.ok(commands.some(([op,t])=>op==='fillStyle'&&t==='#abcdef'));
assert.ok(commands.some(([op,t])=>op==='fillStyle'&&t==='#26a69a'));
assert.ok(commands.some(([op,t])=>op==='fillStyle'&&t==='#66758a'));
const boundary=paint(current,{height:98});
const centers=boundary.filter(([op,t])=>op==='fillText'&&names.includes(t)).slice(0,6).map(c=>c[3]);
assert.deepEqual(centers,[90,78,66,54,42,30]);
assert.ok(boundary.some(([op])=>op==='arc'));
assert.ok(!boundary.some(([op])=>op==='moveTo'));
const radii=(height,spacing)=>paint(current,{height,spacing}).filter(c=>c[0]==='arc').map(c=>c[3]);
assert.ok(Math.max(...radii(98,.5))<Math.max(...radii(98,8)));
assert.ok(Math.max(...radii(52,8))<Math.max(...radii(98,8)));
const arrows=paint(current,{options:{motionCircles:false}});
assert.ok(arrows.some(([op])=>op==='moveTo'));
assert.ok(!arrows.some(([op])=>op==='arc'));
const inverse=paint(current,{options:{approachSolid:true}});
assert.ok(inverse.some(([op])=>op==='stroke'));
assert.ok(!boundary.some(([op])=>op==='stroke'));
// Six underlying pairs, including proportional BBI distance and negative LWR values.
const data=[3,2,1.99,-2,-1,0,1,null,0.1];
const bars=data.map((v,i)=>({close:v==null?NaN:(100+v)*(i===1?2:1)}));
const lines={BBI_VALUE:bars.map((_,i)=>i===1?200:100)};
for(const [x,y] of [['DIFF','DEA'],['K','D'],['RSI1','RSI2'],['LWR1','LWR2'],['MMS','MMM']]){
 lines[x]=data.map(v=>v===null?null:v-5);lines[y]=data.map(()=>-5);
}
assert.deepEqual([...(await loadTS('sixpulse')).sixMotion(bars,lines)],[0,63,0,0,63,63,0,0,0]);
const {sizeStrips}=await loadTS('macdExtension');
const panes=[2,1,1].map(weight=>({getStretchFactor:()=>weight,setStretchFactor:v=>{weight=v}}));
const layout=[{id:'six',compact:true,target:1,strip:false},{id:'other',target:2,strip:false}];
sizeStrips(panes,[],layout,800);
assert.equal(panes[1].getStretchFactor()*200,98);
assert.equal(panes[2].getStretchFactor(),1);
assert.equal(panes[0].getStretchFactor(),2.51);
panes[1].setStretchFactor(.7);
sizeStrips(panes,layout,layout,800);
assert.equal(panes[1].getStretchFactor(),.7);
sizeStrips(panes,layout,[{id:'other',target:1,strip:false}],800);
assert.ok(Math.abs(panes[0].getStretchFactor()-2)<1e-9);
for(const spacing of [0.5,2,7,11.25,22]){
 for(const sample of [{},{size:0},{size:1},{range:null},{range:{from:4.6,to:12.2},missing:9},
   {range:{from:-30,to:-2}},{range:{from:16.9,to:72}},{left:55,width:83.25},
   {height:20},{height:88},{gradient:true},
   {height:98},{height:180}]){
  const options={spacing,...sample};
  const actual=paint(current,options);
  for(const [op,x,y,r] of actual)if(op==='arc'){
   assert.ok([x,y,r].every(Number.isFinite)&&r>0);
  }
 }
}
console.log('Six-pulse pane visibility, sampling, cursor and Canvas commands passed.');

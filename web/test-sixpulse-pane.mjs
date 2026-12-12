import assert from 'node:assert/strict';
import {loadTS,loadFrozenTS} from './test-load-ts.mjs';

const current=await loadTS('sixpulsePanel');
const reference=process.env.NAS_MARKET_V1_REFERENCE||process.env.NAS_MARKET_V1_TRADE_REFERENCE;
const old=reference&&await loadFrozenTS(reference,'sixpulsePanel');
const names=['MACD','KDJ','RSI','LWR','BBI','MTM'];
function paint(module,{size=20,spacing=2,width=150,height=110,range={from:0,to:size-1},
  ys=[25,37,49,61,73,85],left=56,missing=-1,gradient=false}={}){
 const bars=Array.from({length:size},(_,i)=>({time:100+i}));
 const values=Object.fromEntries(names.map((name,j)=>[name,bars.map((_,i)=>[null,1,0,2][(i+j)%4])]));
 values.SCORE=bars.map((_,i)=>i===3?null:i%7);
 const calls=[];
 const ctx=new Proxy({},{
  get:(_,op)=>(...args)=>calls.push([op,...args]),
  set:(_,op,value)=>{calls.push([op,value]);return true},
 });
 const pane=module.sixPulsePanel(bars,values,{up:'#abcdef',down:'invalid'});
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
 const series={priceToCoordinate:y=>{calls.push(['y',y]);return ys[y-1]}};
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
assert.deepEqual(commands.filter(([op])=>op==='x').slice(0,13).map(([,i])=>i),
 [0,4,8,12,16,19,0,3,4,8,12,16,19]);
assert.ok(commands.some(([op,t])=>op==='fillText'&&t==='六脉神剑 · 光标共振 数据不足'));
assert.ok(commands.some(([op,t])=>op==='fillStyle'&&t==='#abcdef'));
assert.ok(commands.some(([op,t])=>op==='fillStyle'&&t==='#26a69a'));
assert.ok(commands.some(([op,t])=>op==='fillStyle'&&t==='#66758a'));
const boundary=paint(current,{height:88});
assert.ok(!boundary.some(([op,t])=>op==='fillText'&&t==='MTM'));
assert.ok(boundary.some(([op,x,y])=>op==='moveTo'&&x===56&&y<85&&y>81));
for(const spacing of [0.5,2,7,11.25,22]){
 for(const sample of [{},{size:0},{size:1},{range:null},{range:{from:4.6,to:12.2},missing:9},
   {range:{from:-30,to:-2}},{range:{from:16.9,to:72}},{left:55,width:83.25},
   {height:20},{height:88},{gradient:true,ys:[null,24.9,25,35.75,107,108]},
   {ys:[30,31.5,58,86,null,83]},{ys:[90,70,50,30,10,0]}]){
  const options={spacing,...sample};
  const actual=paint(current,options);
  if(old)assert.deepEqual(actual,paint(old,options),JSON.stringify(options));
 }
}
console.log('Six-pulse pane visibility, sampling, cursor and Canvas commands passed.');

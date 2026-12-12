import ts from 'typescript';import {readFileSync} from 'node:fs';import assert from 'node:assert/strict';
const module=await WebAssembly.compile(readFileSync(new URL('./src/wasm/candles.wasm',import.meta.url)));
const geometry=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports;
const js=ts.transpileModule(readFileSync(new URL('./src/trendGeometry.ts',import.meta.url),'utf8'),{compilerOptions:{module:ts.ModuleKind.ESNext}}).outputText;
const {drawingTimeAtX,projectDrawingTime,moveTrendEndpoint,hitTestTrendEndpoint}=await import('data:text/javascript;base64,'+Buffer.from(js).toString('base64'));
const samples=[{time:100,x:10},{time:400,x:20},{time:1000,x:30}];
assert.equal(drawingTimeAtX(geometry,18,samples,300,10),400);
assert.equal(drawingTimeAtX(geometry,50,samples,300,10),1600);
assert.equal(projectDrawingTime(geometry,1600,samples,300,10),50);
assert.equal(projectDrawingTime(geometry,700,samples,300,10),25);
const line={id:'original',points:[{time:100,price:10},{time:400,price:20}],extend:'right',color:'#aabbcc'};
assert.deepEqual(moveTrendEndpoint(geometry,line,1,{time:1000,price:25}),{...line,points:[line.points[0],{time:1000,price:25}]});
assert.equal(moveTrendEndpoint(geometry,line,1,{time:100,price:25}),line);
assert.equal(moveTrendEndpoint(geometry,line,1,{time:1000,price:-1}),line);
assert.equal(moveTrendEndpoint(geometry,line,1,{time:NaN,price:25}),line);
assert.equal(hitTestTrendEndpoint(geometry,{x:403,y:22},line,p=>p,t=>t),1);
assert.equal(hitTestTrendEndpoint(geometry,{x:250,y:15},line,p=>p,t=>t),null);
console.log('Trend endpoint hit detection, drag validation, bar snapping and future-space projection passed');

const referenceSource=ts.transpileModule(readFileSync(new URL('./tests/fixtures/v1TrendGeometry.ts',import.meta.url),'utf8'),{compilerOptions:{module:ts.ModuleKind.ESNext}}).outputText;
const original=await import('data:text/javascript;base64,'+Buffer.from(referenceSource).toString('base64'));
for(const grid of [[],samples.slice(0,1),samples]){
 for(let x=-100;x<=100;x+=.5)assert.equal(drawingTimeAtX(geometry,x,grid,300,10),original.drawingTimeAtX(x,grid,300,10));
 for(let t=-200;t<1700;t+=2.5)assert.equal(projectDrawingTime(geometry,t,grid,300,10),original.projectDrawingTime(t,grid,300,10));
}
for(const endpoints of [[{time:100,price:20},{time:102,price:20}],line.points]){
 const item={...line,points:endpoints};
 for(let x=85;x<=118;x+=.5)for(let y=8;y<=32;y+=.5){
  const pt={x,y};
  assert.equal(hitTestTrendEndpoint(geometry,pt,item,p=>p,t=>t),original.hitTestTrendEndpoint(pt,item,p=>p,t=>t));
 }
}

const reference=process.env.NAS_MARKET_V1_REFERENCE||process.env.NAS_MARKET_V1_TRADE_REFERENCE;
if(reference){
 const {loadTS,loadFrozenTS}=await import('./test-load-ts.mjs');
 const v1=await loadFrozenTS(reference,'trendGeometry'),rays=await loadTS('TrendExtensions');
 const oldRays=await loadFrozenTS(reference,'TrendExtensions');
 let checks=0;
 for(const times of [[],[5],[2,2,5,11,11],[3,5,19,54,55,109,200]]){
  const grid=times.map((time,index)=>({time,x:Math.floor(index/2)*6.25-3}));
  for(const time of [-400,0,...times,4.5,10.01,55.1,440,Infinity,NaN]){
   for(const step of [0,1,60,300,NaN]){
    assert.equal(projectDrawingTime(geometry,time,grid,step,4.5),v1.projectDrawingTime(time,grid,step,4.5));checks++;
    assert.equal(drawingTimeAtX(geometry,time,grid,step,4.5),v1.drawingTimeAtX(time,grid,step,4.5));checks++;
    for(const mask of [0,1,2,3,7]){
     const replay=(fn,args)=>{
      const reads=[];
      const scale={timeToCoordinate(t){
       reads.push(t);const i=times.indexOf(t);return i>=0&&(mask&(1<<(i%3)))?grid[i].x:null;
      },options:()=>({barSpacing:4.5})};
      return [fn(...args,{timeScale:()=>scale},time,times,step),reads];
     };
     assert.deepEqual(replay(rays.drawingTimeCoordinate,[geometry]),replay(oldRays.drawingTimeCoordinate,[]));checks++;
    }
   }
  }
 }
 console.log(checks+' drawing coordinate and scale callback checks matched V1');
}

// This sparse array uses the maximum legal JS length without allocating a dense grid.
let probes=0;
const size=2**32-1;
const virtual=new Proxy(new Array(size),{get(target,key){
 if(typeof key==='string'&&/^\d+$/.test(key)){
  const i=Number(key);assert.ok(i<size);probes++;
  if(probes===5)assert.equal(projectDrawingTime(geometry,700,samples,300,10),25);
  return {time:i*10,x:i*2};
 }
 return Reflect.get(target,key);
}});
assert.equal(projectDrawingTime(geometry,3e10+5,virtual,10,2),6e9+1);
assert.ok(probes<40);
probes=0;
assert.equal(drawingTimeAtX(geometry,6e9+1,virtual,10,2),3e10);
assert.ok(probes<40);

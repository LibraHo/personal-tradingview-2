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

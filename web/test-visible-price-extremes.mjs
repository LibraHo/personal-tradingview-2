import ts from 'typescript';import {readFileSync} from 'node:fs';import assert from 'node:assert/strict';
const compile=file=>ts.transpileModule(readFileSync(new URL(file,import.meta.url),'utf8'),{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
const url=source=>'data:text/javascript;base64,'+Buffer.from(source).toString('base64');
const module=await WebAssembly.compile(readFileSync(new URL('./src/wasm/candles.wasm',import.meta.url)));
const geometry=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports;
function visiblePriceVertices(bars,from,to,top,bottom){
 geometry.extremes_begin(top,bottom,400);
 bars.forEach((bar,i)=>{if(bar.time>=from&&bar.time<=to)geometry.extremes_bar(i,bar.time,bar.high,bar.low)});
 const point=high=>{const bar=bars[geometry.extreme_index(high)];return bar?{time:bar.time,price:high?bar.high:bar.low}:null};
 return {high:point(true),low:point(false)};
}
const bars=[{time:1,high:200,low:80},{time:2,high:150,low:100},{time:3,high:180,low:120},{time:4,high:160,low:95}];
assert.deepEqual(visiblePriceVertices(bars,1,3,90,170),{high:{time:2,price:150},low:{time:2,price:100}});
assert.deepEqual(visiblePriceVertices(bars,1,1,90,170),{high:null,low:null},'a clipped wick must never turn into a fictitious viewport-edge extreme');
assert.deepEqual(visiblePriceVertices(bars,1,3,160,190),{high:{time:3,price:180},low:null},'each tip is independently visible');
assert.deepEqual(visiblePriceVertices(bars,1,3,170,90),visiblePriceVertices(bars,1,3,90,170),'inverted price scale');
assert.deepEqual(visiblePriceVertices(bars,1,3,100,150),{high:{time:2,price:150},low:{time:2,price:100}},'exact price bounds are inclusive');
const {visibleExtremeLabels}=await import(url(compile('./src/VisibleExtremes.ts')));
let bottom=0,top=250;const labels=[];
const noop=()=>{},ctx={save:noop,restore:noop,setLineDash:noop,beginPath:noop,moveTo:noop,lineTo:noop,stroke:noop,measureText:t=>({width:t.length*6}),fillText:t=>labels.push(t)};
const primitive=visibleExtremeLabels(bars,geometry);primitive.attached({chart:{timeScale:()=>({getVisibleRange:()=>({from:1,to:3}),timeToCoordinate:t=>t*50})},series:{coordinateToPrice:y=>top-y*(top-bottom)/200,priceToCoordinate:p=>(top-p)*200/(top-bottom)},requestUpdate:noop});
const draw=()=>{labels.length=0;primitive.paneViews()[0].renderer().draw({useMediaCoordinateSpace:fn=>fn({context:ctx,mediaSize:{width:400,height:200}})});return [...labels]};
assert.deepEqual(draw(),['200.00','80.00']);bottom=90;top=170;
assert.deepEqual(draw(),['150.00','100.00'],'vertical zoom redraws without changing the time range or bars');
bottom=151;top=170;assert.deepEqual(draw(),[],'no visible wick tips means no labels');
primitive.detached();assert.deepEqual(draw(),[]);
console.log('Visible K-line wick vertices: vertical clipping, independent endpoints, price bounds, inverted scale, vertical-only redraw and cleanup passed');

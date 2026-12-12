import {moduleUrl,loadFrozenTS} from './test-load-ts.mjs';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import assert from 'node:assert/strict';
const {compute,indicatorPane}=await import(moduleUrl('indicators'));
const {msigm8Signals}=await import(moduleUrl('msigm8'));
const {msigm8Drawings,msigm8Overlay}=await import(moduleUrl('msigm8Overlay'));
const {advancedCatalog}=await import(moduleUrl('advancedCatalog'));
const reference = process.env.NAS_MARKET_V1_REFERENCE;
const oldOverlay = reference && await loadFrozenTS(reference, 'msigm8Overlay');
const bars=Array.from({length:300},(_,i)=>{const c=100+Math.sin(i/4)*5+Math.cos(i/11)*2;return {time:1793930400+i*60,open:c-.15,close:c,high:c+.7,low:c-.6,volume:100,session:'regular',trade_date:'2026-11-06',session_date:'regular'}});
const datasets=[bars,[],bars.slice(0,1),bars.map(b=>({...b,open:100,close:100,high:100,low:100}))];
const configs=[{},{fast:3,slow:7,signal:2,validBars:1,bufferRate:0},{fast:8,slow:20,signal:5,validBars:12,bufferRate:.001}];
const expected=JSON.parse(execFileSync(process.env.PYTHON||'python',['-c','import sys,json;from app.indicators import calculate;x=json.load(sys.stdin);print(json.dumps([[calculate(b,"MSIGM8",p) for p in x["configs"]] for b in x["datasets"]]))'],{cwd:fileURLToPath(new URL('..',import.meta.url)),input:JSON.stringify({datasets,configs}),encoding:'utf8'}));
datasets.forEach((data,d)=>configs.forEach((cfg,j)=>{
 const actual=compute(data,'MSIGM8',JSON.stringify(cfg));
 assert.deepEqual(Object.keys(actual),Object.keys(expected[d][j]));
 for(const key in actual)actual[key].forEach((v,i)=>{const e=expected[d][j][key][i];if(v===null||e===null)assert.equal(v,e);else assert.ok(Math.abs(v-e)<1e-10*Math.max(1,Math.abs(e)),key+' parity')});
 for(const size of [1,2,10,90]){const prefix=compute(data.slice(0,size),'MSIGM8',JSON.stringify(cfg));for(const key in actual)assert.deepEqual(prefix[key],actual[key].slice(0,size),key+' no future')}
 const drawing=msigm8Drawings(data,actual);
 if(oldOverlay)assert.deepEqual(drawing,oldOverlay.msigm8Drawings(data,actual));
 assert.equal(drawing.markers.length,actual.BUY_SIGNAL.filter(x=>x===1).length+actual.SELL_SIGNAL.filter(x=>x===1).length);
 assert.equal(drawing.segments.length,drawing.markers.length);
 drawing.segments.forEach(line=>assert.ok(line.from<line.to&&line.price>0));
}));
const fixture=[101,101,100.01,99.98,99.96,99.9].map((close,i)=>({...bars[i],close,high:102,low:Math.min(100,close)}));
const v=msigm8Signals(fixture,[0,2,1,.8,.6,.4],8,.0003);
assert.deepEqual(v.SELL,[0,0,0,0,1,1]);assert.deepEqual(v.SELL_SIGNAL,[0,0,0,0,1,0]);
const shapes=msigm8Drawings(fixture,v,{sellArrow:'#123456',sellLine:'#654321'});
assert.deepEqual(shapes.segments,[{from:fixture[1].time,to:fixture[4].time,price:100,color:'#654321'}]);
assert.equal(shapes.markers[0].time,fixture[4].time);assert.equal(shapes.markers[0].text,'↓');assert.equal(shapes.markers[0].color,'#123456');
assert.equal(shapes.markers[0].price,102+(102-99.96)*.25);
assert.equal(indicatorPane({name:'MSIGM8',pane:'separate'}),'main');
assert.equal(advancedCatalog.MSIGM8.label,'MACD突破');
console.log('MACD突破: 12 parity cases, no future signals, finite pivot lines, exact marker prices, colours and main-pane registration passed');

const {createHash} = await import('node:crypto');
const old = reference && await loadFrozenTS(reference, 'msigm8');
// Invalid pivots suppress only their own line. Zero prices and both signals on
// the same candle are intentional and must survive packing into numeric rows.
const mixed={
 SELL_SIGNAL:[1,1,1,1,1,1],SELL_START:[0,-1,.5,3,0,null],
 SELL_LEVEL:[8,8,8,8,0,8],SELL_MARKER:[0,null,8,9,10,11],
 BUY_SIGNAL:[0,2,1,1,1,1],BUY_START:[0,0,0,1,1,99],
 BUY_LEVEL:[2,2,null,2,3,4],BUY_MARKER:[6,6,6,null,5,4],
};
const mixedColors={sellLine:'#ABCDEF',buyLine:'bad',buyArrow:'#000000'};
const projected=msigm8Drawings(fixture,mixed,mixedColors);
assert.deepEqual(projected.segments,[
 {from:fixture[1].time,to:fixture[3].time,price:2,color:'#00c8ff'},
 {from:fixture[0].time,to:fixture[4].time,price:0,color:'#ABCDEF'},
 {from:fixture[1].time,to:fixture[4].time,price:3,color:'#00c8ff'},
]);
assert.deepEqual(projected.markers.map(m=>[m.index,m.text,m.price]),
 [[0,'↓',0],[2,'↓',8],[2,'↑',6],[3,'↓',9],[4,'↓',10],[4,'↑',5],[5,'↓',11],[5,'↑',4]]);
const onlyBuys=msigm8Overlay(fixture,mixed,mixedColors,new Set(['buyArrow']));
assert.deepEqual(onlyBuys.autoscaleInfo(0,5),{priceRange:{minValue:4,maxValue:6}});
assert.equal(onlyBuys.autoscaleInfo(0,1),null);
assert.equal(msigm8Overlay(fixture,mixed,undefined,new Set()).autoscaleInfo(0,5),null);
assert.deepEqual(msigm8Drawings([],{}),{segments:[],markers:[]});
if(oldOverlay)assert.deepEqual(projected,oldOverlay.msigm8Drawings(fixture,mixed,mixedColors));
const {computeMSIGM8} = await import(moduleUrl('msigm8'));
const hash = createHash('sha256');
let comparisons = 0;
for (const size of [0,1,2,16,157]) for (const flat of [true,false]) {
 const data = Array.from({length:size}, (_,i) => {
  const close = flat ? 1 : Math.cos(i*.19)*13+i%3;
  return {close,high:close+.4,low:close-.8};
 });
 const hist = data.map((_,i) => Math.sin(i*1.83));
 for (const [valid,buffer] of [[1,0],[8,.0003],[15,.01]]) {
  const p = {fast:12,slow:26,signal:9,validBars:valid,bufferRate:buffer};
  for (const [method,args] of [['computeMSIGM8',[data,p]],['msigm8Signals',[data,hist,valid,buffer]]]) {
   const actual = ({computeMSIGM8,msigm8Signals})[method](...args);
   if(old) assert.deepEqual(actual,old[method](...args));
   hash.update(JSON.stringify(actual)); comparisons++;
  }
 }
}
const checksum = hash.digest('hex');
assert.equal(checksum, 'c56d5d1ba37266a2cb0191e1f4962c03840255796cee75be1eb80ccf7fead4cd');
console.log(comparisons, 'V1 MACD breakout comparisons', checksum);

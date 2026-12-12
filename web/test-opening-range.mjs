import ts from 'typescript';import {readFileSync} from 'node:fs';import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {openingRangeLines,openingRangeOptions}=await loadTS('OpeningRange');
assert.deepEqual(openingRangeOptions('{"lineWidth":null,"lineStyle":0}'),
 {width:2,style:0,extend:'day',showHigh:true,showLow:true,showLabels:true});
for(const input of ['[]','null','1'])assert.throws(()=>openingRangeOptions(input),/开盘高低线参数无效/);
for(const input of ['{"lineWidth":1e999}','{"lineStyle":"0"}','{"lineWidth":1.5}'])
 assert.throws(()=>openingRangeOptions(input),/线宽/);
assert.throws(()=>openingRangeOptions('{"extend":null}'),/延伸范围/);
const module=new WebAssembly.Module(readFileSync(new URL('./src/wasm/candles.wasm',import.meta.url)));
const geometry=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports;
const data={symbol:'US.AAPL',date:'2026-11-04',status:'ready',confirmed_at:10,regular_end:15,day_end:20,high:105,low:95};
function render(params='{}',status='ready',project=t=>t*10){const moves=[],labels=[],colors=[];const ctx={save(){},restore(){},beginPath(){},rect(){},clip(){},setLineDash(){},moveTo(x,y){moves.push(['start',x,y])},lineTo(x,y){moves.push(['end',x,y])},stroke(){colors.push(this.strokeStyle)},fillText(t){labels.push(t)}};const primitive=openingRangeLines({...data,status},params,{high:'#ff00ff',low:'#00ffff'},project,geometry);primitive.attached({series:{priceToCoordinate:p=>200-p},requestUpdate(){}});primitive.paneViews()[0].renderer().draw({useMediaCoordinateSpace:fn=>fn({context:ctx,mediaSize:{width:300,height:200}})});primitive.detached();return {moves,labels,colors}}
let r=render();assert.deepEqual(r.moves,[['start',100,95],['end',200,95],['start',100,105],['end',200,105]]);assert.deepEqual(r.colors,['#ff00ff','#00ffff']);assert.equal(r.labels.length,2);
r=render('{"extend":"regular","showLow":false,"showLabels":false}');assert.equal(r.moves[1][1],150);assert.equal(r.moves.length,2);assert.equal(r.labels.length,0);assert.equal(render('{}','forming').moves.length,0);assert.equal(render('{}','ready',()=>500).moves.length,0);assert.throws(()=>openingRangeOptions('{"lineWidth":8}'));console.log('Opening range finite day bounds, colours, label/line toggles, forming state and invalid styles passed');

if(process.env.NAS_MARKET_V1_REFERENCE){
 const reference=readFileSync(process.env.NAS_MARKET_V1_REFERENCE+'/web/src/OpeningRange.ts','utf8');
 const compiled=ts.transpileModule(reference,{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
 const {openingRangeLines:old}=await import('data:text/javascript;base64,'+Buffer.from(compiled).toString('base64'));
 function drawing(factory,x1,x2,high,low,showLabels){
  const events=[];
  const context=new Proxy({},{
   get:(_,name)=>(...args)=>events.push([name,...args]),
   set:(_,name,value)=>{events.push([name,value]);return true}
  });
  const primitive=factory({...data,high,low},JSON.stringify({showLabels}),{},t=>t===10?x1:x2,geometry);
  primitive.attached({series:{priceToCoordinate:y=>y},requestUpdate(){}});
  primitive.paneViews()[0].renderer().draw({useMediaCoordinateSpace:f=>f({context,mediaSize:{width:300,height:200}})});
  primitive.detached();
  return events;
 }
 let count=0;
 for(const [x1,x2] of [[-1,0],[0,90],[0,90.01],[10,100],[55,355],[301,400],[-20,350],[2,1]])
  for(const [h,l] of [[0,200],[11,195],[-1,201],[.0001,8.5],[1,1]])
   for(const labels of [true,false]){
    assert.deepEqual(drawing(openingRangeLines,x1,x2,h,l,labels),drawing(old,x1,x2,h,l,labels));
    count++;
   }
 console.log(count+' opening-range Canvas command streams matched V1');
}

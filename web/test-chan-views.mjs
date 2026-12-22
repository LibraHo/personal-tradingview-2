import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import ts from 'typescript';
import React from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {loadTS} from './test-load-ts.mjs';

const view=await loadTS('chanView');
const {chanComparison,chanOverlay}=await loadTS('chanOverlay');
const {chanRequest,chanCaption}=view;
function component(name){
 const code=ts.transpileModule(readFileSync(new URL('./src/'+name+'.tsx',import.meta.url),'utf8'),{
  compilerOptions:{target:ts.ScriptTarget.ES2022,jsx:ts.JsxEmit.React,module:ts.ModuleKind.CommonJS}
 }).outputText;
 const exports={};
 new Function('React','exports','require',code)(React,exports,key=>key==='react'?React:view);
 return exports.default;
}
const ChanParameters=component('ChanParameters');
function* elements(node){
 if(Array.isArray(node)){for(const child of node)yield* elements(child)}
 else if(React.isValidElement(node)){yield node;yield* elements(node.props.children)}
}
let raw='{"six":true,"chanPolicy":"early","pens":false}';
const controls=()=>[...elements(ChanParameters({params:JSON.parse(raw),onChange:v=>{raw=v}}))];
const select=(label,value)=>controls().find(n=>n.type==='label'&&n.props.children[0]===label).props.children[1].props.onChange({target:{value}});
assert.deepEqual(chanRequest(JSON.parse(raw)),{six:true,policy:'early'});
select('结构模式','recursive');
select('中枢层级','2');
assert.equal(JSON.parse(raw).centerLevel,2);
assert.deepEqual(chanRequest(JSON.parse(raw)),{six:false,policy:'strict'});
select('结构模式','reference');
assert.deepEqual(chanRequest(JSON.parse(raw)),{six:true,policy:'early'});
assert.equal(JSON.parse(raw).pens,false);
controls().find(n=>n.type==='button').props.onClick();
assert.equal(raw,'{}');
assert.deepEqual(chanRequest({}),{six:false,policy:'strict'});
const leg={from:2,to:5,p0:10,p1:7,known_bar:9};
const center={origin_time:2,last_bar:8,low:7,high:10};
const signal={kind:'三买',time:5,price:7,known_bar:9,state:'confirmed'};
const frame={period:'30m',status:'observed',inside_pens:[leg]};
const data={strokes:[[1,1],[2,2]],platforms:[],candidates:[{index:0,kind:'一卖'}],stale:false,
 analysis:{engine_version:'test',data_quality:{count:17,issues:[],stale:false},pens:[leg],segments:[],fractals:[],centers:[center],
  levels:[{level:1,centers:[{...center,origin_time:3}]},{level:2,centers:[{...center,origin_time:4}]}],
  signals:[signal,{...signal,kind:'二买',state:'invalid'},{...signal,kind:'一买',state:'unverified'}],divergences:[],multi_timeframe:[frame]}};
const locked={structureMode:'confirmed',signals:true,chanContext:true};
const primitive=chanOverlay(data,false,locked);
function paint(p){
 const lines=[],boxes=[],words=[];
 const coord=t=>t*10;
 p.attached({chart:{timeScale:()=>({timeToCoordinate:coord})},series:{priceToCoordinate:y=>100-y},requestUpdate(){}});
 const context={save(){},restore(){},setLineDash(){},beginPath(){},stroke(){},arc(){},fill(){},strokeRect(){},
  lineTo(...point){lines.push(point)},moveTo(...point){lines.push(point)},fillRect(...box){boxes.push(box)},fillText(...msg){words.push(msg)}};
 p.paneViews()[0].renderer().draw({useMediaCoordinateSpace:draw=>draw({context,mediaSize:{height:120}})});
 return {lines,boxes,words};
}
assert.deepEqual(paint(primitive),{lines:[[20,90],[50,93]],boxes:[[20,90,60,3]],words:[['三买·确认',90,121]]});
assert.match(chanCaption(locked,data),/30m 1 笔 ↓/);
primitive.update({structureMode:'recursive',centerLevel:2,invalidSignals:true});
assert.deepEqual(paint(primitive).boxes,[[40,90,40,3]]);
assert.deepEqual(paint(primitive).words.map(w=>w[0]),['L2','二买·失效']);
primitive.update({signals:true});
assert.deepEqual(paint(primitive).words.map(w=>w[0]),['一卖·候选']);
primitive.update(locked);
data.stale=true;
assert.equal(paint(primitive).words.length,0);
data.stale=false;
data.divergence={history:[{state:'candidate',from:1,to:2,start:4,pivot:7,ratio:.3}]};
assert.equal(paint(chanComparison(()=>data,locked)).boxes.length,0);
assert.equal(paint(chanComparison(()=>data,{})).boxes.length,2);
delete data.analysis;
assert.equal(paint(primitive).lines.length,0);
assert.match(chanCaption(locked,data),/未返回/);
const LockedStructure=component('LockedStructure');
assert.match(renderToStaticMarkup(React.createElement(LockedStructure,{analysis:{},stale:false,date:String},'原有参考摘要')),/原有参考摘要/);
console.log('Chan settings, view isolation, confirmation clock, recursive levels, snapshots and defaults passed');

// Exercise the actual Rust/WASM save coordinator, template normalization and
// workspace recovery with independently configured US/CN indicator rows.
const {catalog,routeIndicators}=await loadTS('indicatorControls');
const {distinctIndicators}=await loadTS('indicatorCollection');
const {recoverWorkspace}=await loadTS('workspaceNavigation');
const {createWorkspaceSync}=await loadTS('workspaceModel');
const {templateUpdate,readTemplates,putTemplates}=await loadTS('workspaceTemplates');
const row={id:'builtin-chanlun',name:'CHANLUN',pane:'main',params:'{}',visible:true};
const state={activeMarket:'US',markets:{US:{indicators:[row]},CN:{indicators:[row]}}};
const sync=createWorkspaceSync();
sync.loaded(JSON.stringify(state),3,true);
select('结构模式','recursive');
select('中枢层级','1');
for(const title of ['区间套提示 · 另读次级别','锁笔信号','已失效信号','线段 · 橙色连线']){
 controls().find(n=>n.type==='label'&&n.props.children[1]===title).props.children[0].props.onChange({target:{checked:true}});
}
state.markets.US.indicators=[{...row,params:raw}];
const payload=JSON.stringify(state);
assert.equal(sync.delay(payload),700);
assert.equal(sync.begin(payload),3);
sync.commit(4);
assert.equal(sync.delay(payload),0);
const reload=recoverWorkspace(JSON.parse(payload),v=>({indicators:distinctIndicators(v.indicators,catalog.periods)}));
assert.deepEqual(reload,state);
assert.deepEqual(JSON.parse(reload.markets.US.indicators[0].params),{
 structureMode:'recursive',centerLevel:1,chanContext:true,signals:true,invalidSignals:true,segments:true
});
const list=templateUpdate({},'缠论递归',reload.markets.US.indicators,true,false);
let stored;
const original=globalThis.fetch;
try{
 globalThis.fetch=async (url,options)=>{
  assert.equal(url,'/api/settings/templates');
  assert.equal(options.method,'PUT');
  stored=JSON.parse(options.body).value;
  return {ok:true,status:200,json:async()=>({ok:true})};
 };
 await putTemplates(list);
}finally{globalThis.fetch=original}
const restored=readTemplates(stored,distinctIndicators)['缠论递归'];
assert.deepEqual(restored,state.markets.US.indicators);
assert.equal(catalog.periods.length,10);
for(const period of catalog.periods){
 const route=routeIndicators(restored,0,period,false,undefined,()=>({pane:'main',available:true}));
 assert.deepEqual(route.active,restored,period);
}
console.log('Chan settings survived WASM workspace sync, JSON reload, template save/restore and all ten chart periods');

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
 new Function('React','exports','require',code)(React,exports,key=>key==='react'?React:key==='./PenForce'?{default:component('PenForce')}:view);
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
select('买卖点方向','sell');
assert.equal(JSON.parse(raw).pointSide,'sell');
select('结构模式','recursive');
select('中枢层级','2');
assert.equal(JSON.parse(raw).centerLevel,2);
assert.deepEqual(chanRequest(JSON.parse(raw)),{six:false,policy:'strict'});
select('结构模式','reference');
assert.deepEqual(chanRequest(JSON.parse(raw)),{six:true,policy:'early'});
assert.equal(JSON.parse(raw).pens,false);
controls().find(n=>n.type==='button').props.onClick();
assert.equal(raw,'{}');
assert.deepEqual(chanRequest({}),{six:false,policy:'balanced'});
const leg={from:2,to:5,p0:10,p1:7,known_bar:9};
const center={origin_time:2,last_bar:8,low:7,high:10};
const signal={kind:'三买',invalidation:6.5,time:5,price:7,known_bar:9,state:'confirmed'};
const frame={period:'30m',status:'observed',inside_pens:[leg]};
const data={strokes:[[1,1],[2,2]],platforms:[],candidates:[{index:0,kind:'一卖'}],stale:false,
 analysis:{engine_version:'test',data_quality:{count:17,issues:[],stale:false},pens:[leg],segments:[],fractals:[],centers:[center],
  levels:[{level:1,centers:[{...center,origin_time:3}]},{level:2,centers:[{...center,origin_time:4}]}],
  signals:[signal,{...signal,kind:'二买',state:'invalid'},{...signal,kind:'一买',state:'unverified'}],divergences:[],multi_timeframe:[frame]}};
const locked={structureMode:'confirmed',signals:true,chanContext:true};
const primitive=chanOverlay(data,false,locked);
function paint(p,point,inspect){
 let cross;
 const lines=[],boxes=[],words=[];
 const coord=t=>t*10;
 p.attached({chart:{subscribeCrosshairMove:f=>cross=f,unsubscribeCrosshairMove:f=>assert.equal(f,cross),timeScale:()=>({timeToCoordinate:coord})},series:{priceToCoordinate:y=>100-y},requestUpdate(){}});
 const context={measureText:t=>({width:t.length*6}),save(){},restore(){},setLineDash(){},beginPath(){},stroke(){},arc(){},fill(){},strokeRect(){},
  lineTo(...point){lines.push(point)},moveTo(...point){lines.push(point)},fillRect(...box){boxes.push(box)},fillText(...msg){words.push(msg)}};
 const drawFrame=()=>p.paneViews()[0].renderer().draw({useMediaCoordinateSpace:draw=>draw({context,mediaSize:{width:500,height:240}})});
 drawFrame();
 if(point){cross({point,paneIndex:0});lines.length=boxes.length=words.length=0;drawFrame()}
 inspect?.(p);
 p.detached();
 return {lines,boxes,words};
}
const pen={side:'bottom',time:5,price:7,known_bar:9,votes:2,pending:false};
const penData={...data,candidates:[],strokes:[[1,8],[2,12],[3,9],[4,13]],
 pen_divergences:[{...pen,time:4,price:13,side:'top',known_bar:null,pending:true,votes:1}],
 analysis:{...data.analysis,signals:[],pen_divergences:[pen]}};
const penWords=(opts,d=penData)=>paint(chanOverlay(d,false,opts)).words.map(w=>w[0]);
assert.deepEqual(penWords(locked),['笔底背']);
assert.deepEqual(penWords({...locked,penDiv:false}),[]);
assert.deepEqual(penWords({...locked,chanPolicy:'strict'}),[]);
assert.deepEqual(penWords(locked,{...penData,stale:true}),[]);
assert.deepEqual(penWords({}),[]);
assert.deepEqual(penWords({chanPolicy:'early'}),['笔顶背?']);
const overlap={...penData,analysis:{...penData.analysis,divergences:[{...pen,ratio:0.5}]}};
const merged=paint(chanOverlay(overlap,false,locked),null,p=>{
 const details=p.inspect({x:50,y:112});
 assert.deepEqual(details.map(d=>d.name),['盘底背','笔底背']);
 assert.equal(details[0].known,9);
});
assert.deepEqual(merged.words.map(w=>w[0]),['盘底背/笔底背']);
const triple={...overlap,analysis:{...overlap.analysis,divergences:[...overlap.analysis.divergences,{...pen,trend:true,ratio:.4}]}};
for(const structureMode of ['confirmed','recursive']){
 const cfg={structureMode,centers:false};
 assert.deepEqual(penWords(cfg,triple),['趋底背/盘底背/笔底背']);
 assert.deepEqual(penWords({...cfg,trendDiv:false},triple),['盘底背/笔底背']);
 assert.deepEqual(penWords({...cfg,lockedDiv:false},triple),['笔底背']);
 assert.deepEqual(penWords({...cfg,trendDiv:false,rangeDiv:false,penDiv:false},triple),[]);
 assert.deepEqual(penWords({...cfg,lockedDiv:false,rangeDiv:true},triple),['盘底背/笔底背']);
}
for(const kind of ['一卖','二卖','类二卖','三卖']){
 const sell={...signal,kind,parent_time:2};
 const sample={...data,analysis:{...data.analysis,signals:[signal,sell]}};
 const show=side=>paint(chanOverlay(sample,false,{...locked,pointSide:side})).words.map(w=>w[0]);
 assert.deepEqual(show('sell'),[kind]);
 assert.deepEqual(show('buy'),['三买']);
 sell.state='invalid';
 assert.deepEqual(show('sell'),[]);
 const invalid=paint(chanOverlay(sample,false,{...locked,pointSide:'sell',invalidSignals:true}));
 assert.deepEqual(invalid.words.map(w=>w[0]),[kind+'×']);
}
const marked=paint(primitive);
assert.deepEqual(marked.lines.slice(0,3),[[20,90],[50,93],[50,93]]);
assert.deepEqual(marked.boxes[0],[20,90,60,3]);
assert.deepEqual(marked.words.map(w=>w[0]),['三买']);
assert.equal(marked.boxes.length,1);
const detail=paint(primitive,{x:50,y:93});
assert.deepEqual(detail.words.slice(1,3).map(w=>w[0]),['三买·锁笔 7.00','上沿 6.50']);
assert.ok(marked.words[0][2]>93);
assert.match(detail.words[3][0],/^确认 /);
const both=paint(chanOverlay({...data,analysis:{...data.analysis,signals:[
 {...signal,kind:'二买',invalidation:5},signal]}},false,locked));
assert.deepEqual(both.words.slice(0,2).map(w=>w[0]),['二买/三买']);
for(const [side,edge] of [['买',6.5],['卖',7.5]]){
 const third={...signal,kind:'三'+side,invalidation:edge};
 const second={...signal,kind:'二'+side,known_bar:10,invalidation:side==='买'?5:9};
 const swing={kind:second.kind,parent_time:1,price:7,time:5,observed_at:10,invalid_at:null,boundary:second.invalidation,sensitivity:'balanced'};
 const turn=side==='买'?10:4;
 const overlap={...data,strokes:[[1,second.invalidation],[2,turn],[5,7]],candidates:[],analysis:{...data.analysis,pens:[{...leg,p0:turn}],signals:[third],swing_candidates:[swing]}};
 for(const structureMode of ['reference','confirmed','recursive']){
  const render=paint(chanOverlay(overlap,false,{structureMode}),null,p=>{
   const details=p.inspect({x:50,y:93});
   assert.deepEqual(details.map(v=>v.name),[second.kind,third.kind]);
   assert.deepEqual(details.map(v=>v.boundary),[second.invalidation,edge]);
   assert.deepEqual(details.map(v=>v.known),[undefined,9]);
  });
  assert.ok(render.words.some(w=>w[0]===second.kind+'?/'+third.kind));
  assert.ok(!paint(chanOverlay(overlap,false,{structureMode,chanPolicy:'strict'})).words.some(w=>w[0].includes(second.kind)));
 }
 const twoLocked={...overlap,analysis:{...data.analysis,signals:[third,second]}};
 const pair=paint(chanOverlay(twoLocked,false,locked),null,p=>assert.deepEqual(p.inspect({x:50,y:93}).map(v=>v.known),[10,9]));
 assert.deepEqual(pair.words.map(w=>w[0]),[second.kind+'/'+third.kind]);
 const ref={...data,strokes:[[5,7]],candidates:[{index:0,kind:third.kind},{index:0,kind:second.kind}]};
 assert.deepEqual(paint(chanOverlay(ref,false,{chanPolicy:'strict'})).words.map(w=>w[0]),[second.kind+'?/'+third.kind+'?']);
}
// Shanghai 30m: the six-block reference path skips the locked high and pullback.
for(const sign of [1,-1]){
 const side=sign===1?'买':'卖';
 const price=v=>50+sign*(v-3500)/10;
 const origin=[1,price(3455.036)],peak=[2,price(3674.4922)],dip=[5,price(3642.829)],end=[8,price(3682.5842)];
 const point={...signal,kind:'二'+side,parent_time:1,price:dip[1],invalidation:origin[1]};
 const evidence={...data,candidates:[],strokes:[origin,end],analysis:{...data.analysis,
  pens:[{...leg,p0:peak[1],p1:dip[1]}],signals:[point]}};
 const draw=(strokes,structureMode='reference')=>paint(chanOverlay({...evidence,strokes},false,{structureMode,signals:true})).words;
 const [a,b,c,d]=[origin,peak,dip,end];
 assert.equal(draw([a,d]).length,0);
 assert.equal(draw([a,[3,b[1]],c,d]).length,0);
 assert.equal(draw([[0,a[1]],b,c,d]).length,0);
 assert.equal(draw([a,b,c,d])[0][0],point.kind);
 assert.equal(draw([a,d],'confirmed')[0][0],point.kind);
 evidence.analysis.signals=[];
 evidence.analysis.swing_candidates=[{...point,boundary:a[1],sensitivity:'balanced'}];
 assert.equal(draw([a,d]).length,0);
 assert.equal(draw([a,b,c,d])[0][0],point.kind+'?');
}
primitive.update({structureMode:'recursive',signals:false});
assert.deepEqual(paint(primitive).boxes.map(b=>b[0]),[20,30,40]);
assert.deepEqual(paint(primitive).words.map(w=>w[0]),['笔','L1','L2']);
primitive.update({structureMode:'recursive',centerLevel:-1});
assert.deepEqual(paint(primitive).boxes.map(b=>b[0]),[30,40]);
const noHigher={...data,analysis:{...data.analysis,levels:[]}};
assert.match(chanCaption({structureMode:'recursive'},noHigher),/笔中枢 1.*高层 暂无确认中枢/);
assert.match(chanCaption({structureMode:'recursive',centerLevel:2},noHigher),/L2 暂无确认中枢/);
assert.equal(paint(chanOverlay(noHigher,false,{structureMode:'recursive',centerLevel:2})).boxes.length,0);
assert.match(chanCaption(locked,data),/30m 1 笔 ↓/);
primitive.update({structureMode:'recursive',centerLevel:2,signals:false,invalidSignals:true});
assert.deepEqual(paint(primitive).boxes[0],[40,90,40,3]);
assert.deepEqual(paint(primitive).words.slice(0,2).map(w=>w[0]),['L2','二买×']);
primitive.update({signals:true});
assert.deepEqual(paint(primitive).words.map(w=>w[0]),['一卖?']);
const sellLayer=chanOverlay({...data,strokes:[[12,5],[20,9.126],[32,4]],
 candidates:[{index:1,kind:'三卖',state:'candidate',boundary:10.987}]},false,{signals:true,pens:false});
const sell=paint(sellLayer);
assert.deepEqual(sell.words.map(w=>w[0]),['三卖?']);
assert.equal(sell.boxes.length,0);
assert.deepEqual(paint(sellLayer,{x:200,y:72}).words.slice(1).map(w=>w[0]),['三卖·候选 9.13','下沿 10.99']);
assert.ok(sell.words[0][2]<100-9.126);
assert.deepEqual(sell.lines[0],[200,100-9.126]);
primitive.update(locked);
data.stale=true;
assert.equal(paint(primitive).words.length,0);
data.stale=false;
data.divergence={history:[{state:'candidate',from:1,to:2,start:4,pivot:7,ratio:.3}]};
assert.equal(paint(chanComparison(()=>data,locked)).boxes.length,0);
assert.equal(paint(chanComparison(()=>data,{})).boxes.length,2);
const preview={time:13,price:12,kind:'三卖',boundary:13,as_of:15,sensitivity:'balanced'};
const sample={...data,analysis:{...data.analysis,fractals:[{time:5,price:7,top:false,known_bar:6,first_seen_at:6}],
 previews:[preview,{...preview,kind:'底背',time:18,sensitivity:'early'}]}};
for(const structureMode of ['confirmed','recursive','reference']){
 for(const chanPolicy of ['strict','balanced','early']){
  const layer=chanOverlay(sample,true,{structureMode,chanPolicy,signals:true});
  const drawn=paint(layer,null,p=>{
   if(structureMode!=='reference'){
    const [info]=p.inspect({x:50,y:93});
    assert.deepEqual([info.time,info.fractal,info.known],[5,6,9]);
   }
   if(chanPolicy!=='strict'){
    const [pending]=p.inspect({x:130,y:88});
    assert.equal(pending.preview.as_of,15);
    assert.equal(pending.known,undefined);
   }
  });
  assert.equal(drawn.words.some(w=>w[0]==='三卖?'),chanPolicy!=='strict');
  assert.equal(drawn.words.some(w=>w[0]==='盘底背?'),chanPolicy==='early');
 }
}
assert.equal(paint(chanOverlay({...sample,stale:true},true,{...locked,chanPolicy:'early'})).words.length,0);
assert.equal(paint(chanOverlay(sample,true,{...locked,signals:false,lockedDiv:false,chanPolicy:'early'})).words.length,0);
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
for(const title of ['区间套提示 · 另读次级别','锁笔信号','已失效信号','确认线段 · 橙色实线']){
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

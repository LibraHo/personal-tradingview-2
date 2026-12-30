import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import ts from 'typescript';
import React from 'react';
import {loadTS} from './test-load-ts.mjs';
const {noteId,textNote}=await loadTS('drawingNames');

// Historical overlays continue from the live edge using the same session and price revision.
{
 const {earlierChan}=await loadTS('chanCache');
 const fetch=globalThis.fetch, location=globalThis.location;
 try{
  globalThis.location=new URL('https://test.invalid/chart');
  const bars=Array.from({length:1880},(_,i)=>({time:i+1}));
  const ends=[],requests=[];
  globalThis.fetch=async url=>{
   const q=new URL(url,globalThis.location).searchParams;
   assert.equal(q.get('mode'),'regular');
   assert.equal(q.get('six'),'true');
   assert.equal(q.get('context'),null);
   const before=Number(q.get('archive_before'));requests.push(before);
   return Response.json({first:Math.max(1,before-1024),structure:{strokes:[]},series_revision:'qfq/a'});
  };
  const url='/api/market-analysis/structure?overlay=true&symbol=SH.601211&mode=regular&six=true&context=true';
  const ctl=new AbortController();
  await earlierChan(url,'qfq/a',bars,1241,ctl.signal,(_,end)=>ends.push(end));
  assert.deepEqual(ends,[1241,361]);assert.deepEqual(requests,[1385,505]);
  await assert.rejects(earlierChan(url,'qfq/b',bars,1241,ctl.signal,()=>assert.fail('wrong series')),/复权/);
  ctl.abort();
  await earlierChan(url,'qfq/a',bars,1241,ctl.signal,()=>assert.fail('stale draw'));
 }finally{globalThis.fetch=fetch;globalThis.location=location}
}

// Shared fetch survives one pane leaving, without late writes into that pane.
{
 const {readChan}=await loadTS('chanCache');
 const original=globalThis.fetch,clock=Date.now;
 let now=0,calls=0;
 const shown=[],live=new AbortController(),old=new AbortController();
 const show=data=>shown.push(data);
 try{
  Date.now=()=>now;
  globalThis.fetch=async()=>{calls++;return {ok:true,json:async()=>({structure:{strokes:[[1,1]],stale:false}})}};
  const first=readChan('qqq1',1,old.signal,()=>assert.fail('late paint'));
  old.abort();
  await Promise.all([first,readChan('qqq1',1,live.signal,show)]);
  shown[0].stale=true;
  await readChan('qqq1',1,live.signal,show);
  assert.equal(calls,1);assert.equal(shown.at(-1).stale,false);
  await readChan('qqq30',1,live.signal,show);
  await readChan('qqq1',2,live.signal,show);
  assert.equal(calls,3);assert.equal(shown.at(-2).stale,true);
  now+=46000;
  await readChan('qqq1',2,live.signal,show);
  assert.equal(calls,4);assert.equal(shown.at(-1).stale,false);
 }finally{globalThis.fetch=original;Date.now=clock}
}
// A chart can arrive after the structure. Join only the matching snapshot.
{
 const {prepareChan,readChan}=await loadTS('chanCache');
 const original=globalThis.fetch,timer=globalThis.setTimeout;
 const signal=new AbortController().signal;
 const shown=[],show=data=>shown.push(data);
 let calls=0,bar=30,rev='a';
 try{
  globalThis.setTimeout=(fn,ms)=>{const t=timer(fn,ms);if(ms===20000)t.unref();return t};
  globalThis.fetch=async()=>{
   calls++;
   return Response.json({structure:{strokes:[[bar,calls]],stale:false},source_bar:bar,series_revision:rev});
  };
  prepareChan('cancel')();
  prepareChan('fast');prepareChan('fast');
  await new Promise(r=>timer(r,95));
  assert.equal(calls,1);
  await readChan('fast',bar,signal,show,rev);
  assert.equal(calls,1);
  rev='b';
  await readChan('fast',bar,signal,show,rev);
  assert.equal(calls,2);
  assert.equal(shown.length,2);
  prepareChan('next');
  await new Promise(r=>timer(r,95));
  bar++;
  await readChan('next',bar,signal,show,rev);
  assert.equal(calls,4);
  assert.deepEqual(shown.at(-1).strokes,[[31,4]]);
  await readChan('late',bar+1,signal,show,rev);
  assert.equal(shown.at(-1).stale,true);
  await assert.rejects(readChan('changed',bar,signal,show,'other'),/revision changed/);
 }finally{globalThis.fetch=original;globalThis.setTimeout=timer}
}
// Exercise the actual TSX preview and saved drawing geometry without mounting a chart or network.
const file = new URL('./src/AnalysisDrawings.tsx', import.meta.url);
const source = ts.createSourceFile('AnalysisDrawings.tsx', readFileSync(file,'utf8'), ts.ScriptTarget.Latest, true);
const parts = source.statements.filter(s =>
  ts.isFunctionDeclaration(s) && ['strokeEvent','Preview','batchFor'].includes(s.name?.text) ||
  ts.isVariableStatement(s) && ['colors','price'].includes(s.declarationList.declarations[0].name.getText())
);
const code = ts.transpileModule(parts.map(s=>s.getText()).join('\n'), {
  compilerOptions:{target:ts.ScriptTarget.ES2022, jsx:ts.JsxEmit.React}
}).outputText;
const {Preview,batchFor} = new Function('React','noteId','pointLabel',code+';return {Preview,batchFor}')(React,noteId,kind=>kind==='一买'?'B1':'S2');
const strokes = [10,16,8,13,9,12,8,13,9,12,9].map((p,i)=>[1700000000+i*1800,p]);
const {chanOverlay,chanComparison}=await loadTS('chanOverlay');
const zone = {start:1,end:9,origin_time:strokes[1][0],low:9,high:13,range_low:8,range_high:16,clipped:false};

// Only the current confirmed layer may bridge a pending extreme to live bars.
// Replay prefixes without giving the renderer a future high or lock.
{
 const {pendingPath}=await loadTS('chanView');
 const bars=[[2,11,10],[3,10,8],[4,9,8.5],[5,12,9],[6,11,9.5],[7,13,10]]
  .map(([time,high,low])=>({time,high,low}));
 const locked={from:1,to:2,p0:7,p1:11};
 const tail={time:3,price:8,top:false,state:'pending'};
 const a={pens:[locked],tail,divergences:[],fractals:[],signals:[],segments:[],centers:[],levels:[],data_quality:{stale:false}};
 const data={strokes:[],platforms:[],analysis:a};
 const prices=(n,analysis=a)=>pendingPath(analysis,bars.slice(0,n)).map(p=>p.price);
 assert.deepEqual(prices(1),[]);
 assert.deepEqual(prices(2),[11,8]);
 assert.deepEqual(prices(3),[11,8,9]);
 assert.deepEqual(prices(4),[11,8,12]);
 assert.deepEqual(prices(5),[11,8,12]);
 assert.deepEqual(prices(6),[11,8,13]);
 assert.deepEqual(pendingPath(a,[...bars,{time:8,high:14,low:6}]).map(p=>p.price),[11,6]);
 assert.deepEqual(prices(5,{...a,pens:[locked,{from:2,to:3,p0:11,p1:8}],tail:{...tail,time:5,price:12,top:true}}),[8,12,9.5]);
 const before=JSON.stringify(data);
 function render(options={},archive=false,stale=false){
  const layer=chanOverlay({...data,stale},false,{structureMode:'confirmed',...options},false,archive?5:undefined);
  const lines=[];
  const context={save(){},restore(){},setLineDash(d){this.d=d},beginPath(){},rect(){},clip(){},arc(){},stroke(){},
   moveTo(x,y){this.start=[x,y]},lineTo(x,y){lines.push([...this.start,x,y,this.d?.join(',')])}};
  layer.attached({requestUpdate(){},chart:{timeScale:()=>({timeToCoordinate:t=>t*20})},series:{priceToCoordinate:p=>p}});
  layer.setCandles(bars.slice(0,4));
  layer.paneViews()[0].renderer().draw({useMediaCoordinateSpace:draw=>draw({context,mediaSize:{width:220,height:80}})});
  if(lines.length===3)assert.equal(layer.inspect({x:60,y:8})[0].status,'尚未锁定');
  return lines;
 }
 assert.deepEqual(render().slice(1),[[40,11,60,8,'6,4'],[60,8,100,12,'2,3']]);
 assert.equal(render({pendingPath:false}).length,1);
 assert.equal(render({pens:false}).length,0);
 assert.equal(render({},true).length,1);
 assert.equal(render({},false,true).length,1);
 assert.equal(JSON.stringify(data),before);
}

// A return into the band extends it. Only a confirmed failed retest
// removes the departure leg from its drawn duration, not from the evidence.
{
 const {penBandEnd}=await loadTS('chanView');
 const pens=[{from:1,to:5,p0:4,p1:9},{from:5,to:9,p0:9,p1:6},{from:9,to:13,p0:6,p1:8},
  {from:13,to:17,p0:8,p1:3},{from:17,to:21,p0:3,p1:6.1},{from:21,to:25,p0:6.1,p1:2},
  {from:25,to:29,p0:2,p1:5}];
 const z={origin_time:1,low:6,high:8,formed_bar:13,last_leg:5,last_bar:25,exit:null};
 assert.equal(penBandEnd(z,pens),25);
 const closed={...z,exit:{side:'below',known_bar:34,retest_bar:29}};
 assert.equal(penBandEnd(closed,pens),21);
 assert.equal(penBandEnd(closed,[]),25);
 assert.equal(penBandEnd({...closed,last_leg:3},pens),25);
 assert.equal(penBandEnd({...closed,last_leg:3,last_bar:17},pens),13);
 assert.equal(closed.last_bar,25);
 const analysis={pens,centers:[closed],levels:[],fractals:[],signals:[],divergences:[],segments:[]};
 const layer=chanOverlay({analysis,strokes:[],platforms:[]},false,{structureMode:'confirmed'});
 const frames=[];
 layer.attached({chart:{timeScale:()=>({timeToCoordinate:t=>t*10})},series:{priceToCoordinate:p=>100-p}});
 const context={save(){},restore(){},beginPath(){},stroke(){},lineTo(){},moveTo(){},fillRect(){},strokeRect(...args){frames.push(args)}};
 layer.paneViews()[0].renderer().draw({useMediaCoordinateSpace:draw=>draw({context,mediaSize:{width:350,height:120}})});
 assert.deepEqual(frames,[[10,92,200,2]]);
}

// A fast reversal can cross the end of a much longer locked pen. It
// remains a fractal even when it is the most prominent wick on screen.
{
 const {pendingPath,pendingBand,skippedExtremes,spacingEvidence}=await loadTS('chanView');
 const pens=[{from:1,to:8,p0:10,p1:20,known_bar:14,outside_bar:3},
             {from:8,to:13,p0:20,p1:14,known_bar:19,outside_bar:10}];
 const fractals=[[1,25,true],[3,22,true],[5,21,true],[6,24,true,'unordered'],[7,26,true,'spacing',15],
                 [8,25,true],[10,12,false],[13,11,false]]
  .map(([time,price,top,role='spacing',known_bar=time+1])=>({time,price,top,role,known_bar}));
 const tail={time:18,price:23,top:true,state:'pending'};
 const bars=[{time:18,high:23,low:21},{time:19,high:22,low:8}];
 const a={pens,tail,fractals,centers:[],levels:[],signals:[],segments:[],divergences:[],data_quality:{stale:false}};
 const raw=Array.from({length:8},(_,i)=>({time:i+1}));
 const example={pens:[{...pens[0],raw_gap:7}],fractals:[{time:1,price:10,block:4}]};
 const peak={time:4,price:22,role:'spacing',block:6};
 assert.deepEqual(spacingEvidence(example,raw,peak),{from:1,p0:10,p1:20,inside:2,shared:true});
 assert.equal(spacingEvidence(example,raw.slice(1),peak).inside,undefined);
 const before=JSON.stringify(a);
 assert.deepEqual([...skippedExtremes(a)],[[3,22],[10,12]]);
 assert.equal(skippedExtremes({...a,pens:[]}).size,0);
 const band=(analysis,rows=bars)=>pendingBand(analysis,pendingPath(analysis,rows));
 assert.deepEqual(band(a),{from:1,to:18,low:14,high:20});
 assert.deepEqual(band({...a,pens:pens.map(p=>({...p,p0:-p.p0,p1:-p.p1})),tail:{...tail,price:-23,top:false}},
   [{time:18,high:-21,low:-23}]),{from:1,to:18,low:-20,high:-14});
 assert.equal(band({...a,centers:[{last_bar:1}]}),undefined);
 assert.equal(band({...a,centers:[{last_bar:8,exit:{}}]}),undefined);
 assert.deepEqual(band({...a,centers:[{last_bar:1,exit:{}}]}),band(a));
 assert.equal(band({...a,pens:[{...pens[0],to:7},pens[1]]}),undefined);
 assert.equal(band({...a,tail:null}),undefined);
 assert.equal(band({...a,tail:{...tail,price:14}},[{time:18,high:14,low:8}]),undefined);
 assert.equal(band(a,[...bars,{time:20,high:24,low:22}]),undefined);
 function draw(opts={},stale=false,until){
  const layer=chanOverlay({analysis:a,strokes:[],platforms:[],stale},false,{structureMode:'confirmed',...opts},false,until);
  let cross;
  const frames=[],labels=[];
  const context={save(){},restore(){},setLineDash(){},beginPath(){},rect(){},clip(){},arc(){},stroke(){},fillRect(){},
   moveTo(){},lineTo(){},strokeRect(...r){frames.push(r)},fillText(t){labels.push(t)},measureText:t=>({width:t.length*6})};
  layer.attached({requestUpdate(){},chart:{timeScale:()=>({timeToCoordinate:t=>t*15}),subscribeCrosshairMove:f=>cross=f},
   series:{priceToCoordinate:p=>100-p}});
  layer.setCandles(bars);
  const paint=()=>layer.paneViews()[0].renderer().draw({useMediaCoordinateSpace:draw=>draw({context,mediaSize:{width:400,height:160}})});
  paint();
  const point={x:45,y:71};
  cross({point,paneIndex:0});frames.length=0;labels.length=0;paint();
  return {frames,labels,hit:layer.inspect(point)[0]};
 }
 const shown=draw();
 assert.deepEqual(shown.frames,[[15,80,255,6]]);
 assert.equal(shown.hit.name,'笔内高点');
 assert.ok(shown.labels.some(s=>s.includes('分型间距不足')));
 assert.equal(draw({skippedExtremes:false}).hit,undefined);
 for(const result of [draw({pendingPath:false}),draw({centers:false}),draw({pens:false}),
    draw({structureMode:'recursive',centerLevel:1}),draw({},true),draw({},false,15)])
  assert.deepEqual(result.frames,[]);
 assert.equal(JSON.stringify(a),before);
}

// Use the same timestamps and price coordinates as the chart. An index is not a timestamp.
for(const show of [true,false]){
 const rectangles=[],dots=[];
 const overlay=chanOverlay({strokes,platforms:[{...zone,origin_time:undefined,entry_start:show?strokes[0][0]:null,band_start:show?strokes[2][0]:undefined}]},show);
 overlay.attached({chart:{timeScale:()=>({timeToCoordinate:t=>{
  const index=strokes.findIndex(([time])=>time===t);
  return index<0?null:index*10;
 }})},series:{priceToCoordinate:p=>100-p}});
 const context={save(){},restore(){},beginPath(){},moveTo(){},lineTo(){},setLineDash(){},stroke(){},fill(){},
  fillRect(...args){rectangles.push(args)},strokeRect(){},arc(x,y){dots.push([x,y])}};
 overlay.paneViews()[0].renderer().draw({useMediaCoordinateSpace:draw=>draw({context})});
 assert.deepEqual(rectangles,show?[[0,87,20,4],[20,87,70,4]]:[[10,87,80,4]]);
 assert.equal(dots.length,show?strokes.length:0);
}
// Switching fractal labels must keep the very same layer, pen and center.
{
 const layer=chanOverlay({strokes:[[1,5],[2,9],[3,6],[4,10]],platforms:[{start:0,end:3,low:6,high:9}],
   inclusion:{groups:[[1,2,9,5,1],[2,3,8,6,-1],[3,4,9,6,0]],turns:[[2,9,true,false],[3,6,false,false]]}});
 let updates=0,spacing=20;
 layer.attached({chart:{timeScale:()=>({options:()=>({barSpacing:spacing}),timeToCoordinate:t=>spacing*t})},series:{priceToCoordinate:p=>100-p},requestUpdate(){updates++}});
 assert.equal(updates,1,'one initial refresh after asynchronous attachment');
 updates=0;
 for(const [topFx,bottomFx] of [[true,false],[false,true],[true,true],[false,false]]){
  layer.update({merged:true,topFx,bottomFx,upColor:'#60a',downColor:'#dc0'});
  const colors=[],words=[],lines=[],frames=[];
  const context={save(){},restore(){},setLineDash(){},fillRect(){},beginPath(){},moveTo(){},stroke(){},arc(){},fill(){},
    lineTo(...p){lines.push(p)},strokeRect(...rect){frames.push(rect);colors.push(this.strokeStyle)},fillText(t){words.push(t)}};
  layer.paneViews()[0].renderer().draw({useMediaCoordinateSpace:draw=>draw({context})});
  assert.deepEqual(frames[1],[spacing/2,90,spacing*2,6]);
  spacing/=2;
  assert.deepEqual(colors,['#9270cf','#60a','#dc0','#8793a8']);
  assert.deepEqual(words,[topFx&&'顶',bottomFx&&'底'].filter(Boolean));
  assert.equal(lines.length,3);
 }
 assert.equal(updates,4);
}
// Shared evidence is read lazily, including after an interval change.
{
 let data;
 const history=[{from:1,to:3,start:5,pivot:8,price:65,side:'top',ratio:.42,trend:true,state:'candidate'}];
 const host={chart:{timeScale:()=>({timeToCoordinate:t=>t*20})},series:{priceToCoordinate:p=>p}};
 const paint=layer=>{
  const boxes=[],words=[],outlines=[],lines=[];
  const context={measureText:t=>({width:t.length*6}),beginPath(){},moveTo(...p){this.from=p},lineTo(...p){if(this.strokeStyle==="#d98a21")lines.push([...this.from,...p])},stroke(){},fill(){},save(){},restore(){},setLineDash(){},fillRect(...r){boxes.push(r)},strokeRect(...r){outlines.push(r)},fillText(t){words.push(t)}};
  layer.attached(host);
  layer.paneViews()[0].renderer().draw({useMediaCoordinateSpace:draw=>draw({context,mediaSize:{width:320,height:90}})});
  return {boxes,words,outlines,lines};
 };
 const pane=chanComparison(()=>data,{});
 assert.equal(paint(pane).boxes.length,0);
 data={platforms:[],strokes:[],divergence:{history},inclusion:{groups:[[1,2,10,5]],turns:[[2,10,true,false],[4,5,false,false]]}};
 assert.deepEqual(paint(pane).boxes,[[20,0,40,90],[100,0,60,90]]);
 assert.deepEqual(paint(pane).words,['42%']);
 const caption={current:null};
 const layered=chanComparison(()=>data,{},caption);
 const background=paint(layered);
 assert.deepEqual(background.boxes,paint(pane).boxes);
 assert.deepEqual(background.words,[]);
 assert.equal(caption.current.label,'42%');
 assert.equal(caption.current.x,130);
 assert.match(caption.current.hint,/面积比 42%/);
 const main=paint(chanOverlay(data,false,{pens:false,merged:true,topFx:true}));
 assert.deepEqual(main.words,['顶','趋顶背']);
 assert.equal(main.outlines.length,1);
 const l1={...data,analysis:{pens:[],signals:[],fractals:[],data_quality:{issues:[]},centers:[],levels:[
  {level:1,centers:[{origin_time:1,last_bar:7,low:3,high:7}]},
  {level:2,centers:[{origin_time:2,last_bar:8,low:4,high:5}]}]}};
 assert.equal(paint(chanOverlay(l1,false,{centers:false})).boxes.length,0);
 let redraws=0;
 host.requestUpdate=()=>{redraws++};
 const isolated=paint(chanOverlay(l1,false,{centers:false,segmentCenters:true}));
 assert.equal(redraws,1,'must render after async attach without another market tick or pointer move');
 assert.equal(isolated.boxes.length,1);
 assert.ok(isolated.words.includes('线段中枢'));
 // A confirmed L1 segment can span much older candles than the reference tail.
 const segment={from:1,to:7,p0:42,p1:11,known_bar:9};
 const legs={...l1,segments:[],analysis:{...l1.analysis,segments:[segment],
  pens:[{from:1,to:3,raw_gap:2},{from:3,to:7,raw_gap:4}]}};
 const draw=()=>paint(chanOverlay(legs,false,{pens:false,segments:true}));
 assert.deepEqual(draw().lines,[[20,42,140,11]]);
 assert.equal(draw().boxes.length,0);
 assert.deepEqual(paint(chanOverlay(legs,false,{segmentCenters:true,segments:false})).lines,[]);
 const scale=host.chart.timeScale;
 host.chart.timeScale=()=>({timeToCoordinate:t=>t<3?null:(t-3)*20,options:()=>({barSpacing:20})});
 assert.deepEqual(draw().lines,[[-40,42,80,11]]);
 legs.analysis.pens[1].from=4;
 assert.deepEqual(draw().lines,[],'never bridge missing evidence');
 host.chart.timeScale=scale;
 assert.equal(paint(chanComparison(()=>data,{trendDiv:false})).boxes.length,0);
 history[0].state='pending';
 paint(layered);
 assert.equal(caption.current,null);
 assert.equal(paint(pane).boxes.length,0);
 assert.deepEqual(paint(chanComparison(()=>data,{pendingDiv:true})).words,['待 42%']);
 data.stale=true;
 assert.equal(paint(chanComparison(()=>data,{pendingDiv:true})).boxes.length,0);
}
const data = {platforms:[zone],strokes,candidates:[]};
const proposals = ['chan-center','chan-range'].map((id,i)=>({
  id, lines:(i?[8,16]:[9,13]).map(price=>({kind:'horizontal',id:id+price,points:[{time:zone.origin_time,price}]}))
}));
const save = () => batchFor(false,proposals,{}, {structure:data},'30m','strokes');
const saved = save().trends;
assert.deepEqual(saved.map(t=>t.points), [[9,13],[8,16]].map(([low,high])=>[
  {time:strokes[1][0],price:low},{time:strokes[9][0],price:high}
]));
const svg = Preview({trace:strokes,candles:strokes.map(([t,p])=>[t,p,p,p,p]),data,proposals,us:false});
function* elements(node) {
  if(Array.isArray(node)){for(const child of node)yield* elements(child)}
  else if(React.isValidElement(node)){yield node;yield* elements(node.props.children)}
}
const nodes = [...elements(svg)];
const candles = nodes.filter(n=>n.type==='g' && typeof n.key==='string' && n.key.startsWith('170'));
assert.equal(candles.length,strokes.length);
const x = i=>[...elements(candles[i])].find(n=>n.type==='line').props.x1;
const bounds = nodes.filter(n=>n.type==='line' && n.props.x1!==n.props.x2);
assert.equal(bounds.length,4);
for(const line of bounds)assert.deepEqual([line.props.x1,line.props.x2],[x(1),x(9)]);
zone.band_start=strokes[2][0];
assert.deepEqual(save().trends.map(t=>t.points[0].time),[strokes[2][0],strokes[1][0]]);
const adjusted=Preview({trace:strokes,candles:strokes.map(([t,p])=>[t,p,p,p,p]),data,proposals,us:false});
assert.deepEqual([...elements(adjusted)].filter(n=>n.type==='line'&&n.props.x1!==n.props.x2).map(n=>n.props.x1),[x(2),x(2),x(1),x(1)]);
delete zone.band_start;
const swing = {id:'swing-strokes',lines:[{id:'abc',kind:'trend',points:[{time:1,price:9},{time:2,price:12}]}]};
const suffix = {structure:{strokes:[[1,9],[2,12]],platforms:[],tail:[[2,12],[3,8],[4,10]],as_of:4,close:10,key:'sample'}};
const apply = include=>batchFor(false,[swing],{},suffix,'30m','strokes',include).trends;
assert.deepEqual(batchFor(false,[swing],{},suffix,'30m','strokes').trends,apply(true));
assert.equal(apply(false).length,1);
assert.deepEqual(apply(true).slice(1).map(t=>[t.lineStyle,t.points[1].time]),[[2,3],[2,4]]);
const image=Preview({trace:[[1,9],[2,12],[3,8],[4,10]],data:{...suffix.structure,candidates:[]},proposals:[swing],us:true});
assert.ok([...elements(image)].some(n=>n.type==='polyline'&&n.props.strokeDasharray&&n.props.points.endsWith('470,64')));
const marked=Preview({trace:[[1,9],[2,12],[3,8],[4,10]],data:{...suffix.structure,
  candidates:[{index:0,kind:'一买'}],observations:[{index:1,kind:'二卖',state:'pending'}]},proposals:[swing],us:true});
const withNotes={structure:{...suffix.structure,candidates:[{index:0,kind:'一买'}],observations:[{index:1,kind:'二卖',state:'pending'}]}};
const notes=show=>batchFor(show,[swing],{timeframeScope:'current'},withNotes,'5m','strokes',false).trends;
assert.deepEqual(notes(true).map(line=>textNote(line.id)),['','B1']);
assert.deepEqual(notes(false).map(line=>textNote(line.id)),['']);
assert.equal(notes(true)[0].id,notes(false)[0].id);
assert.deepEqual(notes(true)[1].points[0],{time:1,price:9});
assert.equal(batchFor(true,[],{},withNotes,'5m','strokes').trends.length,0);
const badges=[...elements(marked)].filter(n=>n.type==='rect'&&n.props.rx==='8');
assert.deepEqual(badges.map(n=>n.props.strokeDasharray),[undefined,'3 2']);
assert.deepEqual([...elements(marked)].filter(n=>n.type==='text'&&n.props.fontWeight==='700').map(n=>n.props.children),['B1','S2']);
const hiddenTail=Preview({trace:[[1,9],[2,12],[3,8],[4,10]],data:{...suffix.structure,candidates:[]},proposals:[swing],us:true,includeTail:false});
assert.ok(![...elements(hiddenTail)].some(n=>n.type==='polyline'&&n.props.strokeDasharray));
for(const [state,expected] of [['pending','背驰'],['candidate','背驰'],['invalid',''],['stale','']]){
  const divergence={history:[{pivot:2,ratio:0.5,state}],watch:[]};
  const chart=Preview({trace:[[1,9],[2,12],[3,8],[4,10]],data:{...suffix.structure,candidates:[],divergence},proposals:[swing],us:true});
  const labels=[...elements(chart)].filter(n=>n.type==='text').map(n=>[n.props.children].flat().join(''));
  assert.equal(labels.find(s=>s==='背驰')??'',expected);
}
const pair={...data,platforms:[{...zone,start:0,end:3,origin_time:strokes[0][0]}, {...zone,start:4,origin_time:strokes[4][0]}]};
const compared = batchFor(true,[proposals[0]],{},{structure:pair},'30m','strokes',true,true);
assert.equal(compared.trends.length,2);
assert.deepEqual(compared.trends.map(t=>t.points[0].time),[strokes[0][0],strokes[4][0]]);
assert.equal(batchFor(true,[proposals[0]],{},{structure:pair},'30m','strokes',true,false).trends.length,1);
zone.clipped=true;
assert.throws(save,/重新计算/);
console.log('Chan preview, applied rectangles and clipped snapshot rejection passed');

const segmentData={...suffix.structure,candidates:[],segments:[{start:0,end:1,confirmed:null,up:true,reason:'forming'}]};
const savedSeg=batchFor(false,[swing],{},{structure:segmentData},'5m','strokes',false,false,true).trends;
assert.equal(savedSeg.length,2);
assert.equal(savedSeg[0].lineStyle,2);
assert.ok(savedSeg[1].id.startsWith('chan-segment-'));
assert.equal(savedSeg[1].lineStyle,2);
const layer=Preview({trace:[[1,9],[2,12],[3,8],[4,10]],data:segmentData,proposals:[swing],us:true,segments:true,histogram:[[1,1],[2,-2]]});
assert.ok([...elements(layer)].some(n=>n.type==='path'&&n.props.stroke==='#e5841c'));
assert.ok([...elements(layer)].some(n=>n.type==='path'&&n.props.stroke==='#089673'));

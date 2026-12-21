import assert from 'node:assert/strict';
import {build} from 'esbuild';
import {loadTS} from './test-load-ts.mjs';
const {workspaceView}=await loadTS('workspaceModel');
const {chartInput}=await loadTS('chartInput');
// A trade button and the canvas share a plot. Leaving just the canvas
// must not clear the crosshair or let the button start a chart drag.
{
 const plot=new EventTarget(),canvas=new EventTarget(),calls=[];
 canvas.ownerDocument={documentElement:new EventTarget()};
 canvas.getBoundingClientRect=()=>({left:10,top:20});
 const input=chartInput(canvas,{
   bp:()=>calls.push('in'),Sp:p=>calls.push([p.localX,p.localY]),Zp:()=>calls.push('out'),
   Fp:()=>calls.push('down'),
 },{},{},false,plot);
 const mouse=(target,type,x)=>target.dispatchEvent(Object.assign(new Event(type),{
   clientX:x,clientY:35,button:0,sourceCapabilities:{firesTouchEvents:false},
 }));
 mouse(plot,'mouseenter',20);mouse(plot,'mousemove',21);
 mouse(canvas,'mouseleave',22);mouse(plot,'mousemove',23);
 mouse(plot,'mousedown',23);mouse(canvas,'mouseenter',24);
 mouse(plot,'mousemove',25);mouse(plot,'mouseleave',26);
 globalThis.window={clearTimeout};
 try{input.m()}finally{delete globalThis.window}
 mouse(plot,'mouseenter',27);
 assert.deepEqual(calls,['in',[11,15],[13,15],[15,15],'out']);
}
const {outputFiles}=await build({absWorkingDir:import.meta.dirname,entryPoints:['src/ExecutionDots.tsx'],
  bundle:true,format:'esm',write:false,loader:{'.css':'empty'}});
const {executionDots,executionSections}=await import('data:text/javascript;base64,'+Buffer.from(outputFiles[0].contents).toString('base64'));
const bars=[[100,'a'],[200,'b'],[300,'c']];
const call={code:'QQQ-C',right:'C'},put={code:'QQQ-P',right:'P'};
const fills=[[115,'BUY','a',3,104],[110,'BUY','a',1,100],[202,'SELL','b',2,101],
 [205,'SELL','b',2,103],[320,'SELL','c',1,104],[310,'BUY','c',1,100],
 [311,'BUY','c',1,1,'',call],[312,'BUY','c',1,2,'',put],[313,'SELL','c',1,3,'',call]];
const {groups}=workspaceView('market_v2',{op:'annotations',step:86400,bars,fills});
const selections=[];
const documentStub={createElement:()=>({dataset:{},children:[],isConnected:true,append(node){node.parentElement=this;this.children.push(node)},setAttribute(){}})};
function mount(layer,root){
 const plot=documentStub.createElement();
 const pane={querySelector:s=>s==='.market-pane-plot'?plot:null};
 layer.attached({series:{getPane:()=>({getHTMLElement:()=>pane})},chart:{timeScale:()=>({})}});
 const paint=()=>layer.paneViews()[0].renderer().draw({useMediaCoordinateSpace(){}});
 paint();paint();
 assert.equal(root.children.length,0);
 assert.equal(plot.children.length,1);
 return plot.children[0].children;
}
globalThis.document=documentStub;
try{
 const root=documentStub.createElement();
 const layer=executionDots(root,bars.map(([time,trade_date])=>({time,trade_date,close:105})),groups,fills,s=>selections.push(s));
 const dots=mount(layer,root);
 assert.deepEqual(dots.map(d=>d.textContent),['B','S','T']);
 for(const d of dots)d.onclick({stopPropagation(){}});
 assert.deepEqual(selections.map(s=>s.anchor),[103,102,102]);
 assert.deepEqual(selections.map(s=>s.rows.length),[2,2,5]);
 assert.equal(dots[2].dataset.mixed,'true');
 const parts=executionSections(selections[2].rows);
 assert.deepEqual(parts.map(([key])=>key).sort(),['正股','看涨 · QQQ-C','看跌 · QQQ-P'].sort());
 const many=Array.from({length:20},(_,i)=>[310+i,'BUY','c',1,2,'',{right:i%2?'C':'P',code:'QQQ'+i}]);
 const other=documentStub.createElement();
 const optionLayer=executionDots(other,[{time:300,trade_date:'c',close:105}],[[300,'B',many.map((_,i)=>i)]],many,s=>selections.push(s));
 const options=mount(optionLayer,other);
 assert.equal(options.length,1);
 assert.equal(options[0].textContent,'CP');
 assert.match(options[0].title,/看涨及看跌/);
 for(const contract of [call,put]){
  for(const [sides,kind] of [[['BUY'],'B'],[['SELL'],'S'],[['BUY_BACK'],'B'],[['SELL_SHORT'],'S'],[['SELL','BUY'],'T']]){
   const fills=sides.map((side,i)=>[310+i,side,'c',1,2,'',contract]);
   const {groups}=workspaceView('market_v2',{op:'annotations',step:60,bars:[[300,'c']],fills});
   const root=documentStub.createElement();
   const [dot]=mount(executionDots(root,[{time:300,trade_date:'c',close:105}],groups,fills,()=>{}),root);
   assert.equal(dot.textContent,contract.right+kind);
   assert.equal(dot.dataset.kind,kind);
   assert.equal(dot.dataset.contract,contract.right);
  }
 }
 options[0].onclick({stopPropagation(){}});
 assert.equal(selections.at(-1).anchor,105);
 assert.equal(executionSections(selections.at(-1).rows).length,20);
 assert.deepEqual(selections[0].rows.map(r=>r[0]),[110,115]);
}finally{delete globalThis.document}
console.log('Daily B/S/T consolidation, weighted prices, chronological details and option isolation passed');

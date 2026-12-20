import assert from 'node:assert/strict';
import {build} from 'esbuild';
import {loadTS} from './test-load-ts.mjs';
const {workspaceView}=await loadTS('workspaceModel');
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
const documentStub={createElement:()=>({dataset:{},children:[],append(node){this.children.push(node)},setAttribute(){}})};
globalThis.document=documentStub;
try{
 const root=documentStub.createElement();
 const layer=executionDots(root,bars.map(([time,trade_date])=>({time,trade_date,close:105})),groups,fills,s=>selections.push(s));
 layer.attached({});
 const dots=root.children[0].children;
 assert.deepEqual(dots.map(d=>d.textContent),['B','S','T']);
 for(const d of dots)d.onclick({stopPropagation(){}});
 assert.deepEqual(selections.map(s=>s.anchor),[103,102,102]);
 assert.deepEqual(selections.map(s=>s.rows.length),[2,2,5]);
 assert.equal(dots[2].dataset.mixed,'true');
 const parts=executionSections(selections[2].rows);
 assert.deepEqual(parts.map(([key])=>key).sort(),['正股','看涨 · QQQ-C','看跌 · QQQ-P'].sort());
 const many=Array.from({length:20},(_,i)=>[310+i,'BUY','c',1,2,'',{right:i%2?'C':'P',code:'QQQ'+i}]);
 const other=documentStub.createElement();
 executionDots(other,[{time:300,trade_date:'c',close:105}],[[300,'B',many.map((_,i)=>i)]],many,s=>selections.push(s)).attached({});
 const options=other.children[0].children;
 assert.equal(options.length,1);
 assert.equal(options[0].textContent,'期');
 options[0].onclick({stopPropagation(){}});
 assert.equal(selections.at(-1).anchor,105);
 assert.equal(executionSections(selections.at(-1).rows).length,20);
 assert.deepEqual(selections[0].rows.map(r=>r[0]),[110,115]);
}finally{delete globalThis.document}
console.log('Daily B/S/T consolidation, weighted prices, chronological details and option isolation passed');

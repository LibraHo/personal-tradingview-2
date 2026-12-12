import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {mainMarks,macdLayers,macdPaneSignals,adhesionSignals}=await loadTS('mainMarks');
const {seriesPlan}=await loadTS('histogramColors');
const {macdStructure,macdDivergences,macdNearCross,macdCross}=await loadTS('macdStructure');

const bars=[100,120,125,100,99,126,128,127].map(close=>({close:200+close,high:201+close,low:199+close}));
const hist=[-1,3,1,-3,-2,1,2,1];
const values={macd:[-1,15,18,-3,-4,9,14,13],signal:Array(8).fill(0),hist:[...hist]};
const ind={name:'MACD',colors:{signal:'#ff9933'}};
const structure=macdStructure(bars,values.macd,hist);
assert.ok(structure.length);
const divergence=macdDivergences(bars,values.macd);
const near=macdNearCross(hist);
for(const mainMarkModes of [{},{topDull:'candle',topFormed:'arrow',topDivergence:'arrow'}]){
 for(let mask=0;mask<16;mask++){
  const p={mainMarkModes,structureHints:!!(mask&1),nearCross:!!(mask&2),divergences:!!(mask&4),structureLabels:!!(mask&8)};
  const layers=macdLayers(ind,bars,values,p,true);
  assert.deepEqual(layers.marks,mainMarks(ind,bars,values,p));
  assert.equal(layers.structure,p.structureHints);
  const events=[...p.nearCross?near:[],...p.structureHints?structure:[],...p.divergences?divergence:[]];
  assert.deepEqual(layers.signals,mask&7?macdPaneSignals(events,true,p.structureLabels):null);
  assert.deepEqual(layers.plotted.hist,hist.map(v=>2*v));
  assert.deepEqual(values.hist,hist);
 }
}
assert.deepEqual(macdLayers(ind,bars,values,{},false).signals,macdPaneSignals([...near,...structure,...divergence],false,true));
for(const [a,b,expected] of [[0,1,'金叉'],[-0,-1,'死叉'],[null,1,''],[NaN,-1,''],[-1,0,''],[1,null,'']])
 assert.equal(macdCross([a,b],1),expected);
const plan=seriesPlan(ind,Object.keys(values));
assert.deepEqual(plan.order,[2,0,1]);
assert.deepEqual(plan.columns.map(c=>c.label),['DIF','DEA','柱']);
assert.equal(plan.columns[1].color,ind.colors.signal);
assert.deepEqual(plan.columns.map(c=>c.histogram),[false,false,true]);
for(const [name,hidden] of [['ATR','stop_short'],['SUPERTREND','direction']])
 assert.deepEqual(seriesPlan({name},['main',hidden]).columns.map(c=>c.key),['main']);
assert.deepEqual(seriesPlan({name:'TDX'},['x'],{zz:{label:'慢线',color:'#abc123'},aa:{label:'快线',color:'#123abc'}})
 .columns.map(c=>[c.key,c.label,c.color]),[['zz','慢线','#abc123'],['aa','快线','#123abc']]);
const segments=[{first:1,last:3,side:'high'},{first:4,last:5,side:'low'}];
assert.deepEqual(adhesionSignals(segments,true).map(s=>[s.index,s.last,s.text,s.marker.position]),
 [[1,3,'高位粘合','aboveBar'],[4,5,'低位粘合','belowBar']]);
assert.deepEqual(adhesionSignals(segments,false).map(s=>s.marker.color),['#e7b569','#87c1ef']);

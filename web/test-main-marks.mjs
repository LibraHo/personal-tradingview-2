import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {mainMarks,markDefinitions,markPlan}=await loadTS('mainMarks');
const marks=(name,v,p={},colors={},bars=Array.from({length:Object.values(v)[0].length},(_,i)=>({time:i,high:10,low:10,close:10})))=>mainMarks({name,colors,pane:'main'},bars,v,p);
const arrows=result=>result.arrows.map(({index,key})=>[index,key]);
for(const name of ['KDJ','KDJ_CANDLE','MACD']){
 for(const row of markDefinitions(name).filter(r=>r.key.match(/Dull|Formed|Divergence/)))assert.equal(markPlan({name},{}).styles[row.key].mode,'off');
}
const k={k:[20,30,80,70],d:[24,26,76,74]};
for(const pane of [undefined,'separate']){
 for(const [name,values,key] of [['MACD',{hist:[-1,1,-1]},'golden'],['KDJ',k,'低位金叉']]){
  const ind={name,pane},bars=Array(4).fill({});
  assert.equal(markPlan(ind,{}).active,false);
  assert.deepEqual(mainMarks(ind,bars,values,{limitGolden:false,limitDead:false}).arrows,[]);
  assert.deepEqual(arrows(mainMarks(ind,bars,values,{limitGolden:false,mainMarkModes:{[key]:'arrow'}})),[[1,key]]);
 }
}
assert.deepEqual(arrows(marks('KDJ',k)),[]); // Crossings lie exactly on both limits.
assert.deepEqual(arrows(marks('KDJ',k,{goldenBelow:26,deadAbove:74})),[[1,'低位金叉'],[3,'高位死叉']]);
assert.deepEqual(arrows(marks('KDJ',k,{limitGolden:false})),[[1,'低位金叉']]);
assert.deepEqual([...marks('KDJ_CANDLE',k,{limitDead:false},{'高位死叉':'#445566'}).candles.values()].map(v=>v.color),['#445566']);
const low={k:[14,13,12,16],d:[15,15,14,15]};
const both=marks('KDJ',low,{mainMarkModes:{'低位金叉':'candle',bottomDull:'candle',bottomFormed:'arrow'}},{'低位金叉':'#111111',bottomDull:'#222222'});
assert.deepEqual([...both.candles].map(([i,s])=>[i,s.color]),[[2,'#222222'],[3,'#111111']]);
assert.deepEqual(arrows(both),[[3,'bottomFormed']]);
const counts=[null,1,3,3,6,6,3,2,0,0,3],six=Object.fromEntries(['MACD','KDJ','RSI','LWR','BBI','MTM'].map((k,j)=>[k,counts.map(n=>n===null?null:Number(j<n))]));
const expected=[[2,'upThree'],[4,'sixRed'],[6,'downThree'],[8,'sixGreen'],[10,'upThree']];
const voteMarks={sixRed:'arrow',sixGreen:'arrow',upThree:'arrow',downThree:'arrow'};
assert.deepEqual(arrows(marks('SIXPULSE_SIGNAL',six,{confirm:'live',enabled:['RSI'],mainMarkModes:voteMarks})),expected);
assert.deepEqual(arrows(marks('SIXPULSE_SIGNAL',six,{mainMarkModes:voteMarks})),expected.slice(0,-1));
const signal={...six,ENTRY:counts.map((_,i)=>Number(i===4)),EXIT:counts.map((_,i)=>Number(i===8))};
assert.deepEqual(arrows(marks('SIXPULSE_SIGNAL',signal)),[[4,'entry'],[8,'exit']]);
assert.deepEqual(arrows(marks('SIXPULSE_SIGNAL',signal,{mainMarkModes:{entry:'off',sixRed:'arrow'}})),[[4,'sixRed'],[8,'exit']]);
const breakout={BUY_SIGNAL:[0,1,0],SELL_SIGNAL:[1,0,0],BUY:[0,1,1]};
const br=marks('MSIGM8',breakout,{mainMarkModes:{buyArrow:'candle'}},{buyArrow:'#123456'});
assert.equal(br.candles.get(1).color,'#123456');assert.deepEqual(arrows(br),[[0,'sellArrow']]);assert.equal(br.candles.size,1);
for(const [side,sign] of [['top',1],['bottom',-1]]){
 const bars=[100,120,125,100,99,126,128,127].map(close=>({close:200+sign*close}));
 const val={macd:[-1,15,18,-3,-4,9,14,13].map(x=>x*sign),hist:[-1,3,1,-3,-2,1,2,1].map(x=>x*sign)};
 const p={mainMarkModes:{[side+'Dull']:'candle',[side+'Formed']:'candle'}};
 assert.deepEqual([...marks('MACD',val,p,{},bars).candles.keys()],[6,7]);
 const swings=[1,2,6,3,1,2,8,2,1].map(x=>({high:50+sign*x+1,low:50+sign*x-1}));
 const osc=[0,1,5,2,0,1,4,2,0].map(x=>50+sign*x);
 for(const [name,v] of [['MACD',{macd:osc,hist:osc}],['KDJ',{k:osc,d:osc}]]){
  assert.deepEqual([...marks(name,v,{mainMarkModes:{[side+'Divergence']:'candle'}},{},swings).candles.keys()],[8]);
 }
}
console.log('Main chart signals passed: modes, palettes, crossings, structures, divergences, six-vote transitions, confirmation and candle priority.');

const reference = process.env.NAS_MARKET_V1_REFERENCE || process.env.NAS_MARKET_V1_TRADE_REFERENCE;
if (reference) {
 const {loadFrozenTS} = await import('./test-load-ts.mjs');
 const old = await loadFrozenTS(reference, 'mainMarks');
 const priorKdj = await loadFrozenTS(reference, 'kdjCandleSignals');
 const currentKdj = await loadTS('kdjCandleSignals');
 const keys = ['MACD','KDJ','RSI','LWR','BBI','MTM'];
 let cases = 0;
 for (const n of [0,1,2,8,36,91]) for (let seed = 0; seed < 8; seed++) {
  const wave = [20,20,18,23,25,26,81,80,79,74,76,null,NaN,Infinity,-Infinity,45,50,1,0];
  const values = (offset, stride) => Array.from({length:n}, (_,i)=>wave[(i*stride+seed+offset)%wave.length]);
  const k = values(0,1), d = values(1,1);
  const bars = Array.from({length:n},(_,i)=>({time:i,close:i%13,low:i%5,high:10+i%9}));
  assert.deepEqual(currentKdj.kdjCandleSignals(k,d), priorKdj.kdjCandleSignals(k,d));
  cases++;
  for (let i=0;i<n;i++) {
   assert.deepEqual(currentKdj.kdjCrossHeight(k,d,i), priorKdj.kdjCrossHeight(k,d,i));
   cases++;
  }
  const series = {k,d, macd:values(1,3),hist:values(2,5), ENTRY:values(0,2),EXIT:values(2,3),
                  BUY_SIGNAL:values(5,1),SELL_SIGNAL:values(4,3)};
  for (let row=0;row<keys.length;row++) series[keys[row]]=Array.from({length:n},(_,i)=>{
   if ((i+row)%17===0) return null;
   if ((i+row)%23===0) return NaN;
   return ((i+seed)%5===0 ? row : i+seed)%2;
  });
  for (const name of ['KDJ','KDJ_CANDLE','MACD','MSIGM8','SIXPULSE','SIXPULSE_SIGNAL']) {
   const ind={name,colors:{}};
   for(const mode of ['arrow','candle','off','mixed']) for(const confirm of ['live','closed']){
    const mainMarkModes=Object.fromEntries(old.markDefinitions(name).map(({key},i)=>[key,mode==='mixed'?['off','candle','arrow'][i%3]:mode]));
    const params={confirm,mainMarkModes,limitGolden:seed%2===0,limitDead:seed%2===1,goldenBelow:seed*5,deadAbove:75};
    const outcome = run => {
     try { return run(ind,bars,series,params); }
     catch (error) { return [error.name, error.message]; }
    };
    assert.deepEqual(outcome(mainMarks),outcome(old.mainMarks),name+' seed '+seed);
    cases++;
   }
  }
 }
 console.log(cases+' frozen V1 indicator main-chart mark comparisons');
}

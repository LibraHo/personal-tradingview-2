import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {mainMarks,markDefinitions,markStyle}=await loadTS('mainMarks');
const marks=(name,v,p={},colors={},bars=Array.from({length:Object.values(v)[0].length},(_,i)=>({time:i,high:10,low:10,close:10})))=>mainMarks({name,colors},bars,v,p);
const arrows=result=>result.arrows.map(({index,key})=>[index,key]);
for(const name of ['KDJ','KDJ_CANDLE','MACD']){
 for(const row of markDefinitions(name).filter(r=>r.key.match(/Dull|Formed|Divergence/)))assert.equal(markStyle(row,{}).mode,'off');
}
const k={k:[20,30,80,70],d:[24,26,76,74]};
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
assert.deepEqual(arrows(marks('SIXPULSE_SIGNAL',six,{confirm:'live',enabled:['RSI']})),expected);
assert.deepEqual(arrows(marks('SIXPULSE_SIGNAL',six)),expected.slice(0,-1));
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

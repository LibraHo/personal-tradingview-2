import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {standardDefaults,fields,editableParameters,numberEdit,periodEdit,advancedForm,toggleVote}=
 await loadTS('indicatorParameterModel');

assert.deepEqual(standardDefaults.EMA.periods,[5,10,20]);
assert.deepEqual(standardDefaults.MACD,{fast:12,slow:26,signal:9});
assert.deepEqual(editableParameters('broken'),{});
assert.equal(fields.stddev.max,100);
assert.equal(fields.stddev.step,0.1);
assert.equal(numberEdit('BOLL','stddev','1.25',{}).value,1.25);
assert.equal(numberEdit('ATR','multiplier','101',{}).value,101);
for(const bad of ['','0','-2','2.25','2001','1e999']){
 assert.ok(numberEdit('RSI','period',bad,{}).error);
}
assert.equal(numberEdit('RSI','period','2000',{}).value,2000);
assert.match(numberEdit('MACD','fast','26',standardDefaults.MACD).error,/慢线周期/);
assert.match(numberEdit('MACD','slow','11',standardDefaults.MACD).error,/慢线周期/);
assert.equal(numberEdit('MACD','signal','11',standardDefaults.MACD).value,11);

const legacy={period:10,extra:{retain:true}};
assert.deepEqual(JSON.parse(periodEdit('  20，5,20  10 ',legacy).params),{periods:[20,5,10],extra:legacy.extra});
assert.equal(legacy.period,10);
for(const bad of ['','2001','1.5','-1','1x',Array(13).fill(1)])assert.ok(periodEdit(bad,legacy).error);
const advanced=advancedForm('MSIGM8',[
 {key:'fast',label:'快线',value:12},{key:'bufferRate',label:'缓冲',value:.0003,min:0,max:1,step:.0001}
],{bufferRate:0});
assert.equal(advanced.fields[0].max,2000);
assert.equal(advanced.fields[1].min,0);
assert.equal(advanced.customized,true);
assert.deepEqual(toggleVote({enabled:['MACD','RSI'],enter:1,leave:2},'LWR').value,
 {enabled:['MACD','RSI','LWR'],enterReds:1,exitGreens:3});
assert.deepEqual(toggleVote({enabled:['MACD','RSI'],enter:2,leave:2},'RSI').value,
 {enabled:['MACD'],enterReds:1,exitGreens:1});
assert.match(toggleVote({enabled:['MACD'],enter:1,leave:1},'MACD').error,/保留/);

const {advancedCatalog,advancedDefaults,advancedParams,editAdvanced}=await loadTS('advancedCatalog');
const {signalSettings}=await loadTS('sixpulseSignals');
assert.deepEqual(advancedDefaults.KDJ_CANDLE,{period:9,smoothK:3,smoothD:3});
assert.deepEqual(advancedDefaults.KDJ,{...advancedDefaults.KDJ_CANDLE,adhesionSpread:6,adhesionBars:3});
assert.deepEqual(advancedParams('MSIGM8',{bufferRate:0}),{fast:12,slow:26,signal:9,validBars:8,bufferRate:0});
assert.equal(advancedParams('CUSTOM',{}),null);
assert.equal(advancedParams('SAR',{increment:0.0001}).increment,0.0001);
assert.throws(()=>editAdvanced('SAR',{maximum:0.05},'increment','0.051'),/不得大于最大加速/);
assert.throws(()=>editAdvanced('MSIGM8',{},'bufferRate',''),/请输入有效数值/);
const stored={enabled:['KDJ','MTM'],confirm:'live',extra:{legacy:true},showLevels:false};
assert.deepEqual(JSON.parse(editAdvanced('SIXPULSE_SIGNAL',stored,'mtmFast','8')),{...stored,mtmFast:8});
assert.deepEqual(signalSettings(stored),{enabled:['KDJ','MTM'],enter:2,leave:2,confirm:'live'});
for(const [name,params,issue] of [
 ['EXPMA',{fast:50},/慢线周期/],['PPO',{slow:12},/慢线周期/],['SAR',{start:.3},/不得大于/],
 ['SIXPULSE',{rsiSlow:5},/RSI、MTM/],['SIXPULSE_SIGNAL',{mtmFast:13},/RSI、MTM/],
 ['SIXPULSE_SIGNAL',{enabled:['RSI','RSI']},/不重复/],['SIXPULSE_SIGNAL',{enabled:['RSI'],enterReds:2},/1–1/],
 ['SIXPULSE_SIGNAL',{enterReds:3,exitGreens:3},/避免同根冲突/],['SIXPULSE_SIGNAL',{confirm:'bar'},/确认方式/],
 ['KDJ',{adhesionSpread:null},/粘合最大间距/],['MSIGM8',{bufferRate:undefined},/非负数/]
])assert.throws(()=>advancedParams(name,params),issue);

if(process.env.NAS_MARKET_V1_REFERENCE){
 const {loadFrozenTS}=await import('./test-load-ts.mjs');
 const v1=await loadFrozenTS(process.env.NAS_MARKET_V1_REFERENCE,'advancedCatalog');
 const additions=['FS_AMOUNT','FS_BURST','FS_ENERGY','FS_EYE','FS_MACD','FS_STRENGTH','SUPER_CHIEF'];
 assert.deepEqual(advancedDefaults,{...v1.advancedDefaults,...Object.fromEntries(additions.map(name=>[name,{}]))});
 assert.deepEqual(Object.keys(advancedCatalog).sort(),[...Object.keys(v1.advancedCatalog),...additions].sort());
 for(const name of additions){
  assert.deepEqual(advancedCatalog[name].fields,[],name);
  assert.deepEqual(advancedParams(name,{}),{},name);
 }
 const output=fn=>{try{return fn()}catch(e){return e.message}};
 for(const [name,{fields}] of Object.entries(v1.advancedCatalog)){
  assert.deepEqual(advancedCatalog[name].fields,fields,name);
  assert.deepEqual(advancedParams(name,{}),v1.advancedParams(name,{}),name);
  for(const {key,max=2000} of fields)for(const value of [0,.0001,1.5,max,max+1,Infinity,NaN,null,undefined,'3',true]){
   const input={[key]:value};
   assert.deepEqual(output(()=>advancedParams(name,input)),output(()=>v1.advancedParams(name,input)),name+' '+key+' '+String(value));
  }
 }
}

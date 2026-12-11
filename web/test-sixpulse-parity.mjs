import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import ts from 'typescript';
import {loadTS} from './test-load-ts.mjs';

const root=process.env.NAS_MARKET_V1_REFERENCE;
function originalUrl(name){
 const file=readFileSync(join(root,'web/src',name+'.ts'),'utf8');
 let code=ts.transpileModule(file,{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.ESNext}}).outputText;
 code=code.replace(/from ['"]\.\/([^'"]+)['"]/g,(_,dependency)=>"from '"+originalUrl(dependency)+"'");
 return 'data:text/javascript;base64,'+Buffer.from(code).toString('base64');
}
const actual=await loadTS('sixpulse'),signals=await loadTS('sixpulseSignals');
const old=root&&await import(originalUrl('sixpulse')),oldSignals=root&&await import(originalUrl('sixpulseSignals'));
const {advancedParams}=await loadTS('advancedCatalog');
const digest=createHash('sha256'),bits=Buffer.alloc(8);
function record(lines){
 for(const [key,series] of Object.entries(lines)){
  digest.update(key);
  for(const value of series){
   if(value===null)digest.update('null');
   else {bits.writeDoubleBE(value);digest.update(bits)}
  }
 }
}
let cases=0;
for(const n of [0,1,6,13,24,250])for(const trend of [0,1,2,3]){
 const bars=Array.from({length:n},(_,i)=>{
  const close=trend===0?7:trend===1?7+i%11:trend===2?1+(-1)**i*1e-15:7+Math.sin(i/3)*4;
  const spread=trend===0?0:trend===2?2e-15:0.25;
  return {close,low:close-spread,high:close+spread};
 });
 for(const overrides of [{},{kdjPeriod:1,lwrPeriod:1,smoothK:1,smoothD:1},{bbi1:2000,signal:2}]){
  const p=advancedParams('SIXPULSE',overrides),lines=actual.computeSixPulse(bars,p);
  const expected=old?.computeSixPulse(bars,p);
  if(old)assert.deepEqual(lines,expected);
  record(expected||lines);cases++;
  for(const input of [{},{enabled:['RSI'],confirm:'live'},{enabled:['MACD','LWR','BBI'],enterReds:2,exitGreens:2}]){
   const out=signals.signalValues(lines,input),ref=oldSignals?.signalValues(expected,input);
   if(old)assert.deepEqual(out,ref);
   record(ref||out);cases++;
  }
 }
}
const checksum=digest.digest('hex');
console.log(cases,'V1 SixPulse line and signal comparisons',checksum);
assert.equal(checksum,'beb3d8151e704d52bd848cc756596e8a66c4e327b038b4e7b64fed23c115ac32');

const prices=await loadTS('sixpulseLevels'),v1Prices=root&&await import(originalUrl('sixpulseLevels'));
const priceDigest=createHash('sha256');
let checks=0;
const pending=[];
for(const size of [1,2,11,23,60])for(const base of [0.01,7,23.25]){
 const bars=Array.from({length:size},(_,i)=>{
  const close=base*(1+Math.sin(i*.412)*.055);
  return {close,low:close-base*.01,high:close+base*.012};
 });
 for(const override of [{},{lwrPeriod:1,kdjPeriod:2,smoothD:1,bbi1:1,bbi2:2,bbi3:3,bbi4:4}]){
  const p=advancedParams('SIXPULSE',override);
  const trial=prices.prepareSixPulsePrice(bars,p),ref=v1Prices&&v1Prices.prepareSixPulsePrice(bars,p);
  if(trial){
   pending.push([trial,ref,base]);
   for(const price of [0,base,base*1.03,base*1.2]){
    const sample=trial.evaluate(price);
    if(ref)assert.deepEqual(sample,ref.evaluate(price));
    priceDigest.update(JSON.stringify(sample));checks++;
   }
  }
  for(const tick of [0.001,0.01,0.125,1,1e-19]){
   const targets=[[true,6,'条件'],[false,3,'条件'],[true,4,'条件'],[true,2,'两红']];
   const result=prices.sixPulsePriceLevels(bars,p,tick,targets);
   if(v1Prices)assert.deepEqual(result,v1Prices.sixPulsePriceLevels(bars,p,tick,targets));
   priceDigest.update(JSON.stringify(result));checks++;
  }
 }
}
for(const [trial,ref,base] of pending.reverse()){
 const sample=trial.evaluate(base*.83);
 if(ref)assert.deepEqual(sample,ref.evaluate(base*.83));
 priceDigest.update(JSON.stringify(sample));checks++;
}
const priceHash=priceDigest.digest('hex');
console.log(checks,'V1 trial-close and price-grid comparisons',priceHash);
assert.equal(priceHash,'9470d5061546608d4e608dff12c99eff9033a48d6410238f5650b8c8fe8ae74f');

import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import ts from 'typescript';
import {loadTS} from './test-load-ts.mjs';

const reference = process.env.NAS_MARKET_V1_REFERENCE;
const modules = new Map();
function frozenModule(name) {
  if (modules.has(name)) return modules.get(name);
  const file = readFileSync(resolve(reference,'web/src',name + '.ts'),'utf8');
  let js = ts.transpileModule(file,{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
  js = js.replace(/import (\w+) from ['"]([^'"]+\.json)['"];?/g, (_,binding,path) =>
    'const '+binding+'='+readFileSync(resolve(reference,'web/src',path),'utf8')+';');
  js = js.replace(/from ['"]\.\/([^'"]+)['"]/g, (_, dep) => "from '"+frozenModule(dep)+"'");
  const url = 'data:text/javascript;base64,'+Buffer.from(js).toString('base64');
  modules.set(name,url);
  return url;
}

const old = reference && await import(frozenModule('tradePlanAnalysis'));
const current = await loadTS('tradePlanAnalysis');
const hash = createHash('sha256');
let count = 0;
function check(name,args) {
  const actual = current[name](...args);
  if (old) assert.deepEqual(actual,old[name](...args), name+' '+JSON.stringify(args.at(-1)));
  hash.update(JSON.stringify(actual,(_,v) => typeof v === 'number' &&
    (!Number.isFinite(v) || Object.is(v,-0)) ? (Object.is(v,-0) ? '-0' : String(v)) : v));
  count++;
}

const nameLines = {SMA:['main'],EMA:['main'],BBI:['main'],VWAP:['main'],PRICE:['main'],RSI:['main'],
  MACD:['main'],BOLL:['upper','mid','lower']};
for (const n of [0,1,2,11,12,13,21,62,107]) {
  for (const scale of [0.00013,7,250]) {
    const bars = Array.from({length:n},(_,i)=>{
      const close = scale*(1+Math.sin(i*.37)*.023);
      return {time:100+i*3+Math.floor(i/7)*4,close,high:close+scale*.002,low:close-scale*.003,
        volume: i%13 ? 7+i : 0, trade_date:String(Math.floor(i/17)),session_date:String(Math.floor(i/5))};
    });
    for (const [source,lines] of Object.entries(nameLines)) {
      for (const line of lines) for (const exit of [true,false]) {
        const condition = current.newPlanCondition(source,'1d',exit);
        condition.line=line;
        condition.threshold = source==='RSI' ? 38 : scale*1.005;
        for (const tick of [scale/1500,0.01]) check('estimatePlanCondition',[bars,condition,tick]);
        if (source==='SMA' || source==='EMA' || source==='BOLL')
          check('estimatePlanCondition',[bars,{...condition,params:{period:3.25,stddev:-2}}]);
        if (source==='VWAP') for(const reset of ['day','never']) {
          const sample = bars.map((b,i)=> i===4 ? {...b,volume:null} : b);
          check('estimatePlanCondition',[sample,{...condition,params:{reset}}]);
        }
      }
    }
    for (const signal of ['above','below']) for (const prices of [[2,2],[20,16],[2,2.1]]) {
      const condition = {...current.newPlanCondition('TREND','1d'),signal,
        params:{time1:101,price1:prices[0],time2:117,price2:prices[1]}};
      check('estimatePlanCondition',[bars,condition]);
    }
    check('structureReferences',[bars,'1d']);
    check('structureReferences',[bars.map((b,i)=>i%15===3?{...b,high:NaN}:b),'5m']);
  }
}
for (const a of [null,-0,1,10,Infinity]) for(const b of [null,-1,1,10])
  for(const q of [null,0,40,NaN]) for (const budget of [null,0,40])
    check('planRiskValues',[a,b,q,budget]);

const checksum=hash.digest('hex');
console.log(count,'V1 plan trigger, structure and risk comparisons',checksum);
assert.equal(checksum,'345c4795551b825c58e486271f61b572911dc50f67f7f5364c7f55ccb136b0ec');

import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {loadTS, loadFrozenTS} from './test-load-ts.mjs';

const reference = process.env.NAS_MARKET_V1_REFERENCE;
const old = reference && await loadFrozenTS(reference, 'tradePlanAnalysis');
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

// Reference snapshots allocate random IDs. Compare identity groups as well
// as exact prices: the three BOLL lines share one id, pulse thresholds do not.
function normalize(rows){
  const ids=new Map();
  return rows.map(row=>{
    if(!row.condition)return row;
    const {id}=row.condition;
    if(!ids.has(id))ids.set(id,ids.size);
    return {...row,condition:{...row.condition,id:ids.get(id)}};
  });
}
const history=Array.from({length:125},(_,i)=>{
  const close=30+Math.sin(i*.28)*2+Math.cos(i*.67);
  return {time:300000+i*60,open:close-.1,close,high:close+.4,low:close-.8,volume:i+10,
    trade_date:String(Math.floor(i/24)),session_date:String(Math.floor(i/12))};
});
const inherited=[
  {name:'SIXPULSE_SIGNAL',params:'{"rsiFast":3,"mtmFast":4,"fast":7}'},
  {name:'VWAP',params:'{"reset":"day"}'},{name:'EMA',params:'{"period":7}'},
];
for(const n of [0,1,13,14,20,21,60,125]){
  const bars=history.slice(0,n);
  for(const indicators of [[],inherited]){
    const entry=indicators.length?32.6:null;
    const args=[bars,'1d',entry,indicators];
    const rows=current.planReferencePrices(...args);
    if(old)assert.deepEqual(normalize(rows),normalize(old.planReferencePrices(...args)),'reference prices '+n);
    assert.equal(rows.some(r=>r.label==='前 20 根低点'),n>=21);
    const pulse=rows.filter(r=>r.condition?.source==='SIXPULSE');
    assert.equal(new Set(pulse.map(r=>r.condition.id)).size,pulse.length);
    for(const row of rows){
      if(!row.condition)continue;
      assert.equal(current.followedDefense(bars,row,entry),row.price,row.label);
    }
  }
  for(const label of ['前 20 根低点','入场参考 − 2×ATR14','六脉三绿 · 试算价','不存在']){
    const rule={period:'1d',label};
    const price=current.followedDefense(bars,rule,null);
    if(old)assert.equal(price,old.followedDefense(bars,rule,null),label+' '+n);
    if(label==='不存在')assert.equal(price,null);
  }
}
const staleLabel={period:'1d',label:'前 20 根低点',condition:{...current.newPlanCondition('BOLL','1d'),line:'main'}};
assert.equal(current.followedDefense(history,staleLabel,null),null,'a missing condition line must not fall back to the label');

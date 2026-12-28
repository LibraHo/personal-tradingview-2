import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {loadTS} from './test-load-ts.mjs';
const {estimatePlanCondition,newPlanCondition,rewardRisk}=await loadTS('tradePlanAnalysis');
const draft={entry:10.01,stop:9.99,target:10.07,qty:100,budget:1};
assert.deepEqual(rewardRisk(draft),{ratio:3,loss:2,gain:6,shares:50});
assert.equal(rewardRisk({...draft,stop:10.01}),null);
assert.equal(rewardRisk({...draft,stop:10.03,target:9.95},true).ratio,3);
const {createScanner}=await loadTS('scanPanelModel');
const panel=createScanner();
function sample(bars,params,signal){
 const c={...newPlanCondition('TREND','5m'),confirmation:'close',params,signal};
 const v=estimatePlanCondition(bars,c);
 const plan=panel.tradeWatch({name:'趋势',conditions:{items:[c]}});
 return {price:v.price,hit:v.met,plan};
}
if(process.argv[2]==='--compare'){
 const jobs=JSON.parse(readFileSync(0,'utf8'));
 console.log(JSON.stringify(jobs.map(({bars,params,signal})=>sample(bars,params,signal))));
}else{
 const bars=[{time:100,close:100},{time:400,close:100.5},{time:6100,close:102.5}];
 const params={time1:100,price1:100,time2:400,price2:101};
 assert.equal(sample(bars,params,'above').price,102);
 assert.equal(sample(bars,params,'above').hit,true);
 assert.equal(sample(bars.slice(1),params,'above').hit,null);
 console.log('Fixed-point reward/risk and trend preview passed');
}

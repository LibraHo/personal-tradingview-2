import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {loadTS} from './test-load-ts.mjs';
const {tdxCatalog,tdxAvailable,computeTdx}=await loadTS('tdxIndicators');
const six=Object.keys(tdxCatalog).filter(n=>n.startsWith('FS_'));
assert.equal(six.length,6);
const first=Date.parse('2026-12-15T09:30:00+08:00')/1000;
function row(i,volume,close){
 return {time:i<0?first-66600:first+i*60,symbol:'SZ.000001',period:'1m',open:close,low:close-.01,high:close+.01,close,volume,turnover:volume*close};
}
const rows=[row(-1,1e6,10),...[100,200,200,400,500,1000,1050].map((v,i)=>row(i,v,10+i*.01))];
assert.equal(computeTdx(rows,'FS_BURST').起爆.at(-1),1);
assert.equal(computeTdx(rows.slice(1),'FS_BURST').起爆.at(-1),null);
assert.equal(computeTdx(rows,'FS_ENERGY').强起爆.at(-1),null);
rows[7]=row(6,1100,10.06);
assert.equal(computeTdx(rows,'FS_ENERGY').强起爆.at(-1),1);
assert.equal(computeTdx(rows,'FS_AMOUNT').日内峰值[1],.1);
assert.equal(computeTdx(rows,'FS_STRENGTH').涨跌额差万[1],0);
assert.equal(computeTdx(rows,'FS_MACD').DIF[1],0);
assert.ok(computeTdx([row(1,300100,10),row(2,310000,10.1)],'FS_ENERGY').暴涨能量[1]>99.9999);
const bars=process.argv[2]?JSON.parse(readFileSync(process.argv[2],'utf8')).bars:rows;
for(const name of six){
 assert.ok(tdxAvailable(name,'CN')&&tdxAvailable(name,'SH.600519')&&!tdxAvailable(name,'US.AAPL'));
 const all=computeTdx(bars,name);
 assert.ok(Object.values(computeTdx([{...rows[0],period:'5m'}],name)).flat().every(v=>v===null));
 for(let n=1;n<=bars.length;n++){
  const part=computeTdx(bars.slice(0,n),name);
  for(const key in part)assert.equal(part[key].at(-1),all[key][n-1],name+key+n);
 }
 console.log(name,Object.fromEntries(Object.entries(all).map(([k,line])=>[k,line.filter(Number.isFinite).length])));
}

const {searchIndicators}=await loadTS('indicatorSearch');
const {indicatorLabels}=await loadTS('indicatorLabels');
const {compute,indicatorPane}=await loadTS('indicators');
assert.deepEqual(new Set(searchIndicators(Object.keys(indicatorLabels),indicatorLabels,'分时六件套')),new Set(six));
for(const name of six){
 assert.equal(indicatorPane({name}),name==='FS_BURST'?'main':'separate');
 assert.deepEqual(compute(rows,name,'{}'),computeTdx(rows,name));
}

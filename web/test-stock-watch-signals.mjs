import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {loadTS} from './test-load-ts.mjs';

const {signalGroups}=await loadTS('stockWatchSignals');
const {compute}=await loadTS('indicators');
const {macdStructure,macdDivergences}=await loadTS('macdStructure');
const bars=Array.from({length:560},(_,i)=>{
 const close=120+Math.sin(i/6)*(8+4*Math.cos(i/29))+7*Math.cos(i/39);
 return {time:i+1,close,open:close,high:close+1,low:close-1,volume:200,confirmed:true,close_time:i+1};
});
const macd=compute(bars,'MACD','{}'),kdj=compute(bars,'KDJ','{}');
const events=macdStructure(bars,macd.macd,macd.hist);
const divergences=macdDivergences(bars,macd.macd);
const cases=Object.values(signalGroups).flat();
const code=[
 'import sys,json','from app.scan_engine import series, compare, validate_plan',
 'bars,rules=json.load(sys.stdin)','matches=[]','for rule in rules:',
 " validate_plan({'rules':[rule],'periods':['5m']})",
 " left=series(bars,rule['left']);right=series(bars,rule['right'])",
 " matches.append([i for i in range(len(bars)) if compare(left,right,rule['op'],i)])",
 'print(json.dumps(matches))',
].join('\n');
const matches=JSON.parse(execFileSync(process.env.PYTHON||'python',['-X','utf8','-c',code],{
 cwd:fileURLToPath(new URL('..',import.meta.url)),input:JSON.stringify([bars,cases.map(s=>s.rule)]),encoding:'utf8'}));
for(const [i,{rule,label}] of cases.entries()){
 const {left,right,op}=rule;
 let expected;
 if(label==='顶背离'||label==='底背离'){
   expected=divergences.filter(e=>(e.side==='top'?'顶背离':'底背离')===label).map(e=>e.index);
 }else if(left.name==='MACD'&&op==='eq'){
   expected=events.filter(e=>(e.side==='top'?'顶部':'底部')+({dull:'钝化',formed:'结构',cleared:'钝化消失'}[e.state])===label).map(e=>e.index);
 }else if(left.name==='MACD'||left.name==='KDJ'){
   const lines=left.name==='MACD'?macd:kdj;
   expected=bars.flatMap((_,j)=>{
     const a=lines[left.line][j],b=right.name==='NUMBER'?right.value:lines[right.line][j];
     if(a==null||b==null)return [];
     if(op==='gte'||op==='lte')return (op==='gte'?a>=b:a<=b)?[j]:[];
     if(!j||left.name==='MACD'&&j<35)return [];
     const prev=lines[left.line][j-1],ref=lines[right.line][j-1];
     return prev!=null&&ref!=null&&(op==='cross_above'?prev<=ref&&a>b:prev>=ref&&a<b)?[j]:[];
   });
 }
 if(!expected){
   assert.ok(Array.isArray(matches[i]),label);continue;
 }
 if(!label.endsWith('背离'))assert.ok(expected.length,label+' fixture should trigger');
 assert.deepEqual(matches[i],expected,left.name+label);
}
console.log('Verified watch preset execution and MACD/KDJ trigger bar parity.');


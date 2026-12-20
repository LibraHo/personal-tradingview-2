import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {mainMarks}=await loadTS('mainMarks');
const {signalValues,chartPulseVotes}=await loadTS('sixpulseSignals');
const {compute}=await loadTS('indicators');
const {sixPulseRows,sixMotion}=await loadTS('sixpulse');
const name='SIXPULSE_SIGNAL';
const gaps=[-4,-2,-1,3,1,-2,-1];
const bars=gaps.map((gap,time)=>({time,close:100+gap,high:105,low:95}));
const raw=Object.fromEntries(sixPulseRows.map(k=>[k,gaps.map(g=>Number(g>0))]));
for(const [l,r] of [['DIFF','DEA'],['K','D'],['RSI1','RSI2'],['LWR1','LWR2'],['MMS','MMM']]){
 raw[l]=gaps;raw[r]=gaps.map(()=>0);
}
raw.BBI_VALUE=gaps.map(()=>100);
const events=(p={},v=raw,b=bars)=>mainMarks({name,pane:'main'},b,signalValues(v,p),p).arrows.map(a=>[a.index,a.key]);
const expected=[[1,'entry'],[4,'exit']];
// Shrinking green gaps at 1 must not enter. Shrinking red gaps at 4 must not exit.
const motion={voteMode:'motion'};
assert.deepEqual(events(),[[3,'entry'],[5,'exit']]);
assert.deepEqual(events({voteMode:'unknown'}),events());
assert.deepEqual(events({approachSolid:true}),events());
assert.deepEqual(events(motion),expected);
assert.deepEqual(events({voteMode:'color'}),[[3,'entry'],[5,'exit']]);
assert.deepEqual(events({...motion,approachSolid:true,motionCircles:false}),expected);
assert.deepEqual(events({...motion,confirm:'live'}),[...expected,[6,'entry']]);
const subset={...motion,enabled:['RSI'],enterReds:1,exitGreens:1};
assert.deepEqual(events(subset,{...raw,MACD:gaps.map(()=>null)}),expected);
const fewer={...raw,K:gaps.map((g,i)=>i===1?-5:g),DIFF:gaps.map((g,i)=>i===1?-5:g)};
assert.equal(events(motion,fewer)[0][0],2);
assert.equal(events({...motion,enterReds:4,exitGreens:3},fewer)[0][0],1);
const slower={...raw,K:gaps.map((g,i)=>i===4?4:g),DIFF:gaps.map((g,i)=>i===4?4:g)};
assert.equal(events({...motion,exitGreens:5},slower)[1][0],5);
assert.equal(events(motion,slower)[1][0],4);
const data=Array.from({length:180},(_,time)=>{
 const close=80+Math.sin(time/4)*3+Math.sin(time/7);
 return {time,open:close,close,high:close+1,low:close-1,volume:100};
});
const lines=compute(data,name,'{}'),flags=sixMotion(data,lines);
assert.equal(chartPulseVotes(data,lines,{}),lines);
const result=chartPulseVotes(data,lines,motion);
let holding=false;
for(let i=0;i<data.length-1;i++){
 const votes=sixPulseRows.map((k,j)=>lines[k][i]==null?null:lines[k][i]^((flags[i]>>j)&1));
 if(votes.includes(null)){assert.equal(result.ENTRY[i],null);continue}
 const count=votes.reduce((x,y)=>x+y,0);
 const buy=!holding&&count>=5,sell=holding&&6-count>=3;
 assert.equal(result.ENTRY[i],+buy);assert.equal(result.EXIT[i],+sell);
 holding=buy||holding&&!sell;
}
for(const n of [25,60,122,160]){
 const part=data.slice(0,n),cut=chartPulseVotes(part,compute(part,name,'{}'),motion);
 for(const key of ['ENTRY','EXIT'])assert.deepEqual(cut[key].slice(0,-1),result[key].slice(0,n-1));
}
console.log('PASS main chart momentum, color fallback, fill inversion, timing, thresholds, partial votes, prefix stability');

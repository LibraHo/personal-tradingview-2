import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {adhesionRuns,independentLayer,macdPanes,secondLayer,secondPeriod,secondLineStyle,sizeStrips,stripRatio}=await loadTS('macdExtension');
const {macd}=await loadTS('indicatorMath');
const {dullEvidence,macdStructure}=await loadTS('macdStructure');
const {macdLayers}=await loadTS('mainMarks');
const {plotSettings,plotRows}=await loadTS('histogramColors');
const bars=Array.from({length:780},(_,i)=>{
 const close=100+Math.sin(i/9)*2+Math.sin(i*1.3)+Math.cos(i/27);
 return {time:Date.UTC(2026,11,1+Math.floor(i/78),14,30)/1000+i%78*300,
   close,open:close-.1,high:close+.3,low:close-.3,volume:1000};
});
const origin={id:'base',name:'MACD',params:'{"fast":12,"slow":26,"signal":9}',pane:'separate'};
const other={id:'vol',name:'VOLUME',params:'{}'};
const make=p=>({...origin,params:JSON.stringify({...JSON.parse(origin.params),secondEnabled:true,...p})});
assert.deepEqual(macdPanes([origin,other],'5m'),[{ind:origin},{ind:other}]);
for(const period of ['1d','1w'])assert.equal(macdPanes([make({secondPeriod:30})],period).length,1);
for(const period of ['5m','30m','60m','120m','240m']){
 const panes=macdPanes([make({})],period);
 assert.equal(panes.length,parseInt(period)<30?2:1);
 assert.equal(panes.at(-1).ind.id,'base');
}
for(const large of [30,60,1440]){
 const ind=make({secondPeriod:large,secondColors:{macd:'#ffbb44'}});
 for(const small of [1,5,15,30,60,240]){
  const entries=macdPanes([ind],small+'m');
  assert.equal(entries.length,small<large?2:1);
  if(small<large){
   assert.equal(entries[0].extra.options.large,large);
   assert.equal(entries[0].ind.colors.macd,'#ffbb44');
  }
  assert.equal(entries.at(-1).ind,ind);
 }
 assert.equal(macdPanes([ind],'1d').length,1);
}
assert.equal(macdPanes([{...make({}),pane:'main'}],'5m').length,1);
const enabled=make({});
const plan=macdPanes([enabled,other],'5m');
assert.deepEqual(plan.map(x=>x.ind.id),['base::second','base','vol']);
assert.equal(plan[1].ind,enabled);
const base=macd(bars.map(r=>r.close),12,26,9);
assert.equal(secondPeriod('30m',30),null);
assert.equal(secondPeriod('60m',30),null);
const {movePane}=await loadTS('movePane');
const overlay={id:'main'}, rsi={id:'rsi'};
const reordered=movePane([other,overlay,enabled,rsi],['vol','base','rsi'],'base','vol');
assert.deepEqual(reordered,[enabled,overlay,other,rsi]);
assert.deepEqual(macdPanes(reordered,'5m').map(x=>x.ind.id),['base::second','base','main','vol','rsi']);
assert.deepEqual(macdPanes(reordered,'30m').map(x=>x.ind.id),['base','main','vol','rsi']);
assert.equal(macdPanes(reordered,'5m')[0].extra.options.large,30);
// Exercise the packing primitive with a manually supplied layer outside the UI routing policy.
const hourPlan=macdPanes([make({secondPeriod:30})],'5m')[0];
const halfHours=bars.filter((_,i)=>i%6===5).map(bar=>({...bar,bar_label:'end',time:bar.time+300}));
const hours=halfHours.filter((_,i)=>i%13%2===1||i%13===12);
const halfHourLayer=independentLayer(hours,halfHours,hourPlan.extra,true,false,Infinity,60);
const reference=macd(halfHours.map(bar=>bar.close),12,26,9);
const packed=halfHourLayer.data(plotSettings(hourPlan.ind,'hist',2,{},true,false),halfHourLayer.plotted.hist);
assert.equal(packed.length,hours.length);
assert.equal(packed[0].points.length,2);
assert.equal(packed[6].points.length,1);
assert.equal(packed.flatMap(row=>row.points).length,halfHours.length);
for(const [i,hour] of hours.entries()){
 const index=halfHours.findIndex(bar=>bar.time===hour.time);
 assert.ok(Math.abs(halfHourLayer.plotted.macd[i]-reference.macd[index])<1e-9);
}
const original=ind=>macdLayers(ind,bars,base,JSON.parse(ind.params),false);
assert.deepEqual(original(origin),original(enabled));
const layer=(p={},b=bars)=>secondLayer(b,macdPanes([make(p)],'5m')[0].extra,true,false,Infinity);
const day=layer({secondPeriod:1440,secondMode:'close'});
const dailyRef=macd(bars.filter((_,i)=>i%78===77).map(b=>b.close),12,26,9);
for(let i=0;i<dailyRef.macd.length;i++)assert.ok(Math.abs(day.plotted.macd[i*78+77]-dailyRef.macd[i])<1e-9);
const cn=Array.from({length:48},(_,i)=>({...bars[i],time:Date.UTC(2026,11,1,1,30)/1000+300*i+(i>=24?5400:0)}));
const dailyPlan=macdPanes([make({secondPeriod:1440,secondMode:'close'})],'5m')[0].extra;
const cnDay=secondLayer(cn,dailyPlan,false,false,Infinity);
assert.equal(cnDay.plotted.macd[23],null);
assert.equal(cnDay.plotted.macd[47],0);
const seeded=secondLayer(bars.slice(78),dailyPlan,true,false,Infinity,[bars[77],bars[155]]);
assert.equal(seeded.plotted.macd[77],day.plotted.macd[155]);
const extended=secondLayer([{...bars[0],time:bars[0].time-300},...bars.slice(0,78),{...bars[77],time:bars[77].time+300}],dailyPlan,true,false,Infinity);
const regularColumns=extended.data(plotSettings(plan[0].ind,'hist',2,{},true,false),extended.plotted.hist);
assert.equal(regularColumns.length,1);
assert.equal(regularColumns[0].span,78);
const a=layer({secondDivergences:true}),b=layer({secondMode:'close'});
assert.deepEqual(Object.keys(a.plotted),['macd','signal','hist']);
assert.equal(secondLineStyle(plan[0].extra.params).lineStyle,0);
for(const [style,expected] of [['solid',0],['dashed',2]]){
 const custom=macdPanes([make({secondLineStyle:style})],'5m');
 assert.equal(secondLineStyle(custom[0].extra.params).lineStyle,expected);
 assert.deepEqual(original(custom[1].ind),original(origin));
}
assert.equal(plan[0].extra.owner,enabled);
assert.equal(a.opacity,.8);
assert.equal(layer({secondOpacity:55}).opacity,.55);
assert.deepEqual(Object.keys(layer({secondHistogram:false}).plotted),['macd','signal']);
const hist=plotSettings(plan[0].ind,'hist',2,{},true,false);
const confirmed=b.data(hist,b.plotted.hist);
assert.equal(confirmed.length,bars.length/6);
assert.ok(confirmed.every((v,i)=>v.span===6&&v.time===bars[i*6+5].time));
assert.equal(a.data(hist,a.plotted.hist).length,bars.length);
const partial=layer({secondMode:'close'},bars.slice(0,11));
assert.equal(partial.data(hist,partial.plotted.hist).length,1);
for(let i=0;i<bars.length;i++){
  for(const v of [a,b])assert.equal(v.plotted.hist[i],v.plotted.macd[i]===null?null:2*(v.plotted.macd[i]-v.plotted.signal[i]));
  if(i%6===5)assert.equal(a.plotted.hist[i],b.plotted.hist[i]);
  else if(i)assert.equal(b.plotted.hist[i],b.plotted.hist[i-1]);
}
assert.deepEqual(layer({second_bFast:8,second_bSlow:13}).plotted.hist.slice(0,7),
  layer({second_bFast:8,second_bSlow:13},bars.slice(0,7)).plotted.hist);
assert.equal(layer().signals.length,0);
const live=secondLayer(bars,plan[0].extra,true,false,bars.at(-1).time+1);
assert.equal(live.plotted.macd.at(-1),a.plotted.macd.at(-2));
assert.equal(b.plotted.macd[4],null);
assert.equal(b.plotted.signal[6],b.plotted.signal[5]);
for(let i=5;i<bars.length;i+=6)for(const col of ['macd','signal'])assert.equal(a.plotted[col][i],b.plotted[col][i]);
assert.notDeepEqual(a.plotted.macd,b.plotted.macd);
assert.equal('marks' in a,false);
assert.ok(a.signals.some(s=>s.text.includes('背离')));
assert.ok(a.signals.every(s=>s.text.includes('背离')&&s.index%6===5));
assert.equal(layer({secondDivergences:false}).signals.length,0);
assert.ok(layer({secondLabels:false}).signals.every(s=>s.marker.text===undefined));
assert.ok(layer({secondCross:true}).signals.some(s=>s.text.includes('撤销')));
const prefix=layer({secondDivergences:true},bars.slice(0,333));
assert.deepEqual(prefix.signals,a.signals.filter(s=>s.index<333));
assert.deepEqual(prefix.plotted.signal,a.plotted.signal.slice(0,333));
for(const k of ['macd','signal']){
 const plot=plotSettings(plan[0].ind,k,0,{},true,false);
 assert.equal(plot.hidden,false);
 const data=b.data(plot,b.plotted[k]);
 assert.equal(data.length,bars.length/6);
 assert.equal(data.at(-1).time,bars.at(-1).time);
}
const samples=Array.from({length:1800},(_,i)=>{
 const j=Math.floor(i/6),close=100+Math.sin(j/4)*4+Math.cos(j/11)*3+j*.015;
 return {...bars[i%78],time:bars[i%78].time+86400*Math.floor(i/78),close,high:close+1,low:close-1};
});
const compact=samples.filter((_,i)=>i%6===5);
const ref=macd(compact.map(r=>r.close),12,26,9);
const expected=macdStructure(compact,ref.macd,ref.hist,true);
assert.deepEqual(layer({secondStructure:true,strictStructure:false},samples).signals.map(s=>s.index),
 macdStructure(compact,ref.macd,ref.hist).map(e=>6*e.index+5));
const annotated=layer({secondStructure:true},samples);
assert.deepEqual(annotated.signals.map(s=>s.index),expected.map(e=>6*e.index+5));
assert.ok(annotated.signals.some(s=>s.text.includes('结构形成')));
assert.deepEqual(layer({secondStructure:true,secondMode:'close'},samples).signals,annotated.signals);
assert.deepEqual(adhesionRuns([1,.18,.05,.3,.1,.1],.2),[0,1,2,0,1,2]);
assert.deepEqual(adhesionRuns([0,0,0],.2),[0,0,0]);
const weak=layer({secondCross:true,secondMode:'close',second_gapPercent:50});
assert.ok(weak.signals.some(s=>s.text.includes('粘合')));
assert.ok(weak.signals.every(s=>s.index%6===5));
assert.ok(!layer({secondCross:true,secondAdhesion:false}).signals.some(s=>s.text.includes('粘合')));
const cut=layer({secondCross:true,secondMode:'close',second_gapPercent:50},bars.slice(0,333));
assert.deepEqual(cut.signals,weak.signals.filter(s=>s.index<333));
const dull=expected.filter(e=>e.state==='dull');
assert.ok(dull.length);
for(const e of dull)assert.match(annotated.detail(6*e.index+5),/收盘 .*DIF/);
for(const sign of [1,-1]){
 const prices=[1,5,6,4,5,7].map(n=>({close:100+n*sign}));
 const levels=[-1,2,3,1,1,2].map(n=>n*sign);
 const hist=[-1,1,1,-1,1,1].map(n=>n*sign);
 const events=macdStructure(prices,levels,hist);
 assert.equal(dullEvidence(prices,levels,hist,events).get(5),sign>0?'收盘 107 > 前高 106 · DIF 峰值 2 ≤ 3':'收盘 93 < 前低 94 · DIF 谷值 -2 ≥ -3');
}
const panes=[2,1.2,1,1].map(weight=>({getStretchFactor:()=>weight,setStretchFactor:v=>{weight=v}}));
const layout=items=>items.map(({ind,extra},i)=>({id:ind.id,target:i+1,strip:!!extra}));
const old=layout(macdPanes([origin,other],'5m')),next=layout(plan);
sizeStrips(panes,old,next);
assert.deepEqual(panes.map(p=>p.getStretchFactor()),[2,stripRatio*1.2,1.2,1]);
panes[1].setStretchFactor(.52);
sizeStrips(panes,next,next);
assert.equal(panes[1].getStretchFactor(),.52);
sizeStrips(panes,next,old);
assert.deepEqual(panes.slice(0,3).map(p=>p.getStretchFactor()),[2,1.2,1]);
console.log('PASS: original plots and main marks unchanged, pane order, mode switching, hint switches and no look-ahead');

const synced=make({secondPeriod:30,secondCross:true,secondAdhesion:true,structureHints:true,nearCross:true,divergences:true});
const syncLayer=independentLayer(bars,halfHours,macdPanes([synced],'5m')[0].extra,true,false,Infinity,5);
const directPane=macdLayers(synced,halfHours,reference,JSON.parse(synced.params),false);
assert.deepEqual(syncLayer.signals,(directPane.signals??[]).map(s=>({...s,index:s.index*6+5})));
console.log('Matched direct 30m signals:',syncLayer.signals.length);

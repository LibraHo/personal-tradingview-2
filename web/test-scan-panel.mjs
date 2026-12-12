import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {createScanner}=await loadTS('scanPanelModel');
const p=createScanner(), other=createScanner();
assert.ok(p.begin());
assert.ok(!p.begin());
assert.ok(!other.busy());
p.end();
const ticket=p.next('detail');
assert.ok(p.current('detail',ticket));
p.next('detail');
assert.ok(!p.current('detail',ticket));

const pending=p.read('configure');
assert.equal(pending.delay,0);
assert.deepEqual(p.save('id','existing',true,'  copy  '),{name:'copy',path:'plans',method:'POST'});
assert.deepEqual(p.save('id','existing',false,null),{name:'existing',path:'plans/id',method:'PUT'});
assert.equal(p.saved({id:'id',version:7},[{id:'a'},{id:'id'}]).index,1);
assert.equal(p.current('plans',pending.ticket),false);
const older=p.read('history',{market:'US',monitor:'A + 甲',cursor:'1e+12:x/y~'});
assert.equal(older.path,'jobs?'+new URLSearchParams({limit:'50',market:'US',include_mixed:'true',monitor_id:'A + 甲',cursor:'1e+12:x/y~'}));
assert.equal(older.delay,5000);
assert.equal(p.read('history',{market:'CN'}).path,'jobs?limit=50&market=CN&include_mixed=true');
assert.equal(p.current('history',older.ticket),false);
assert.deepEqual(p.jobAction('x','pause','other'),{path:'jobs/x/pause',show:false});
assert.deepEqual(p.jobAction('x','retry','other'),{path:'jobs/x/retry',show:true});
assert.deepEqual(p.ready(true,1,0,{key:'old',loading:false},'new'),{waiting:true,canSave:false});
const preview=[{symbol:'US.AAPL',name:'Apple',groups:['自选','科技']}];
assert.deepEqual(p.preview(preview,'苹果',{'US.AAPL':'苹果'}),[{symbol:'US.AAPL',name:'苹果',groups:'自选、科技'}]);
assert.equal(p.preview(preview,'aapl',{}).length,1);
assert.equal(p.preview(preview,'no match',{}).length,0);

const groups=p.groups([
  {id:'US:A',name:'甲',symbols:['US.X','SH.1']},
  {id:'radar-selection-2',name:'临时',symbols:['US.X','US.Y']},
],'US');
assert.deepEqual(groups[0].symbols,['US.X']);
const selection=p.selection({groups,scope:'groups',chosen:groups.map(g=>g.id),market:'US'});
assert.equal(selection.grouped,false);
assert.equal(p.selection({scope:'all',market:'US',groups:[groups[1]]}).ready,false);
assert.equal(p.selection({scope:'all',market:'US',groups}).ready,true);
assert.deepEqual(selection.target,{kind:'symbols',symbols:['US.X','US.Y'],market:'US'});
assert.equal(p.selection({groups,scope:'groups',chosen:[],market:'US'}).ready,false);
assert.deepEqual(p.selection({scope:'sectors',explicit:'sh.1，SZ.2  sh.3',market:'CN'}).target,
  {kind:'symbols',selection:'sectors',market:'CN',symbols:['SH.1','SZ.2','SH.3']});
const legacy={id:'old',scope:{symbols:['US.X','SZ.2'],kind:'symbols'}};
assert.equal(p.editor(legacy,'CN').id,'');
assert.equal(p.editor(legacy,'CN').explicit,'SZ.2');
const draft={scope:selection.target,name:'原方案'};
const saved={...draft,id:'a',version:1};
const library=p.library([legacy,saved,{scope:{market:'CN'}},{scope:{selection:'watch'}}],'US','a','',draft);
assert.ok(library.matchesSaved);
assert.deepEqual(library.visiblePlans,[legacy,saved]);
assert.equal(library.monitorPlan,saved);
const run=p.run(saved,false,groups);
assert.deepEqual(p.run(saved,false,groups),run);
assert.notEqual(p.run({...saved,version:2},false,groups).body.request_id,run.body.request_id);
const force=p.run(saved,true,groups);
p.submitted({reused:true});
assert.notEqual(p.run(saved,true,groups).body.request_id,force.body.request_id);
const rule={left:{name:'SIXPULSE',line:'REDS'},right:{name:'NUMBER',value:6},op:'reach'};
const preset=p.preset({kind:'return',base:rule});
assert.deepEqual(preset.rules.map(r=>[r.left.line,r.offset??0,r.op]),[['REDS',0,'eq'],['GREENS',1,'gte'],['REDS',2,'eq']]);
const job={status:'completed',push_audit:{signals:[{deliveries:[{status:'retry'}]}]},
  results:['US.X','SH.1','US.Z'].map((symbol,i)=>({symbol,status:'matched',valid:i!==2,match:true}))};
assert.deepEqual(p.job(job,'US').rows,[job.results[0]]);
assert.equal(p.job(job,'US').pollMs,2500);
assert.equal(p.job({status:'completed'},'US').pollMs,0);
const params={symbol:'US.X',timing:{interval_seconds:120},eventMode:'on_enter',pushIds:[]};
const plan=p.watchPlan({tab:'signals',period:'1d',custom:rule,live:false});
const watch=p.watch({...params,plan});
assert.match(watch.request_id,/^[a-f0-9]{32}$/);
assert.deepEqual(p.watch({...params,plan}),watch);
p.created();
assert.notEqual(p.watch({...params,plan}).request_id,watch.request_id);
const group=p.monitor({...params,id:'a',name:' 组 ',follow:true,backfill:false});
assert.equal(group.name,'组');
assert.equal(group.plan_id,'a');
assert.equal(p.monitor({...params,id:'a',name:' 组 ',issue:'无效'}),null);
const tasks=Array.from({length:23},(_,i)=>({id:String(i),name:'任务'+i,enabled:false,plan:saved,
  last_status:i===2?'failed':null,validity_status:i===4?'expired':'active'}));
const options={filter:'all',query:'',sort:null,page:0,clocks:{},groups,names:{'US.X':'股票'},newest:'21'};
assert.equal(p.list(tasks,options).matching[0].task.id,'21');
assert.equal(p.list(tasks,{...options,page:5}).matching.length,3);
assert.equal(p.list(tasks,{...options,filter:'paused'}).total,22);
assert.equal(p.list(tasks,{...options,filter:'issue',query:'股票'}).matching[0].task.id,'2');
assert.equal(p.list(tasks,{...options,sort:{key:'name',ascending:true}}).matching[10].task.id,'10');
assert.equal(p.change(tasks[0],'toggle',true).path,'monitors/0/start');
assert.equal(p.change(tasks[0],'delete').method,'DELETE');
console.log('Scanner panel, monitor list and stock watch checks passed');

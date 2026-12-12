import assert from 'node:assert/strict';
import test from 'node:test';
import {loadTS,loadFrozenTS} from './test-load-ts.mjs';

const reference=process.env.NAS_MARKET_V1_REFERENCE||process.env.NAS_MARKET_V1_TRADE_REFERENCE;
test('monitor editor and task state replay the frozen V1 rules',{skip:!reference},async()=>{
 const old=await loadFrozenTS(reference,'monitorSessions'),next=await loadTS('monitorSessions');
 const oldStatus=await loadFrozenTS(reference,'monitorTaskStatus'),nextStatus=await loadTS('monitorTaskStatus');
 let count=0;
 function eq(before,after,name,...args){
  assert.deepStrictEqual(after[name](...args),before[name](...args),name+' '+JSON.stringify(args));count++;
 }
 const dates=['2026-03-08T06:59:00Z','2026-03-08T07:00:00Z','2026-11-01T05:59:00Z',
              '2026-11-01T06:00:00Z'].map(s=>new Date(s));
 const iw=(start,end,extra={})=>({start,end,...extra});
 assert.deepEqual(next.sessionPresets,old.sessionPresets);
 for(const market of ['CN','US']){
  for(const fn of ['closeFor','zoneFor','marketsFor'])eq(old,next,fn,market);
  for(const date of dates)for(const preset of old.sessionPresets[market]){
   eq(old,next,'beijingWindows',market,preset.windows,date);
  }
 }
 for(const validity of [undefined,{mode:'once'},{mode:'until'},{mode:'until',expires_at:1893456000}]){
  eq(old,next,'validityLabel',validity);
 }
 for(const zone of ['UTC','Asia/Shanghai','America/New_York','Australia/Adelaide','Europe/Berlin']){
  for(const weekdays of [[0],[1,3,6],[0,1,2,3,4],[6,0,2,1,3,5,4],[5,0,0]]){
   const schedule={kind:'daily',timezone:zone,times:['00:00','09:35','15:05','20:00','23:45','xx'],weekdays};
   for(const d of dates)for(const fn of ['scheduleLabel','beijingScheduleGroups'])eq(old,next,fn,schedule,d);
  }
 }
 for(const m of ['CN','US','mixed']){
  for(const rows of [undefined,[],[iw('12:00','13:00')],[iw('09:29','11:31'),iw('13:01','15:00')],
   [iw('09:30','16:00'),iw('15:00','16:20',{basis:'close',custom:42})],
   [iw('20:00','04:00')],[iw('09:35','16:00',{timezone:'Asia/Shanghai'})],
   [iw('23:00','00:01'),iw('00:00','09:00')],[iw('12:60','09:20')],[iw('16:00','16:00')]]){
   const w=rows&&{US:rows,CN:rows};
   for(const schedule of [null,...['Asia/Shanghai','America/New_York','UTC'].map(timezone=>({
    kind:'daily',times:['15:05','16:05','15:00','01:00'],weekdays:[0,1,2],timezone}))]){
    const value={interval_seconds:61,schedule,session_windows:w,validity:{mode:'always'}};
    for(const fn of ['timingForEditor','timingIssue'])eq(old,next,fn,value,m);
    for(const cl of ['09:30','11:30','12:00','15:00','15:05','16:00','20:00','00:00']){
     const clocks={CN:cl,US:'16:00'};
     eq(old,next,'sessionState',value,true,m,clocks);
     for(const enabled of [false,true])
      eq(oldStatus,nextStatus,'getMonitorState',{...value,enabled},m,clocks);
    }
    for(const market of ['CN','US']){
     eq(old,next,'effectiveWindows',value,market);
     if(rows){eq(old,next,'windowIssue',rows,market);eq(old,next,'sessionLabel',rows);}
    }
   }
  }
 }
 for(const status of [undefined,'queued','running','pausing','paused','cancelling','completed','partial','failed','interrupted','cancelled']){
  for(const count of [undefined,0,1,42]){
   const job={id:'test',status,matched_count:count,failure_count:count,total:count,done:0};
   for(const enabled of [false,true]){
    for(const validity_status of ['active','triggered','expired']){
     const v={enabled,schedule:null,interval_seconds:60,active_job:job,validity_status};
     eq(oldStatus,nextStatus,'getMonitorState',v,'mixed',{CN:'13:00',US:'04:00'});
    }
   }
   for(const last of [undefined,{...job,finished:0},{...job,finished:422}]){
    eq(oldStatus,nextStatus,'getMonitorLastResult',{last_completed_job:last,last_job:'test',last_status:status,last_run:0,active_job:job});
   }
  }
 }
 for(const start_notice_channels of [undefined,0,1,3])for(const push_channels of [0,2])
  for(const push_channel_ids of [undefined,[],['test']])eq(oldStatus,nextStatus,'monitorStartNotice',{start_notice_channels,push_channels,push_channel_ids});
 console.log(count+' monitor timing and state projections matched frozen V1');
});

import assert from 'node:assert/strict';
import test from 'node:test';
import {loadTS} from './test-load-ts.mjs';

const {getMonitorState,getMonitorLastResult,monitorStartNotice}=await loadTS('monitorTaskStatus');
const monitor={enabled:true,interval_seconds:120,schedule:null};
const clocks={CN:'10:00',US:'21:00'};
const state=(value,market='CN')=>getMonitorState({...monitor,...value},market,clocks);

test('scheduler state wins over local market clock, including closed exchange days',()=>{
 assert.equal(state({schedule_state:'market_closed'}).label,'休市等待');
 assert.equal(state({schedule_state:'waiting'},'US').label,'等待检查');
 assert.equal(state({},'US').label,'时段外等待');
 assert.equal(state({enabled:false}).label,'已暂停');
});

test('real scan activity and the latest finished result remain independent',()=>{
 const m={...monitor,enabled:false,active_job:{id:'current',status:'running',done:2,total:4},
  last_completed_job:{id:'older',status:'completed',matched_count:0,finished:72}};
 assert.equal(state(m).label,'检查中');
 assert.match(state(m).detail,/后续调度已暂停/);
 assert.deepEqual(getMonitorLastResult(m),{label:'已完成 · 无命中',tone:'success',time:72,jobId:'older'});
});

test('older records do not fabricate a match count or expose an active job as a finished result',()=>{
 assert.equal(getMonitorLastResult({}).label,'尚无检查结果');
 const result=getMonitorLastResult({last_status:'completed',last_job:'current',last_run:23,active_job:{id:'current',status:'queued'}});
 assert.deepEqual(result,{label:'已完成',tone:'success',time:23,jobId:undefined});
});

test('start notices distinguish queued delivery, logging only, and unavailable bindings',()=>{
 assert.match(monitorStartNotice({start_notice_channels:2}),/加入推送队列（2 个渠道）/);
 assert.equal(monitorStartNotice({start_notice_channels:0,push_channel_ids:[]}), '仅记录信号。');
 assert.equal(monitorStartNotice({start_notice_channels:0,push_channel_ids:['offline']}), '开始通知未入队。');
 assert.equal(monitorStartNotice({push_channel_ids:['old']}), '');
});

test('spent monitors remain distinct from a manual pause',()=>{
 assert.deepEqual(state({enabled:false,validity_status:'triggered'}),{label:'已触发失效',kind:'ended'});
 assert.deepEqual(state({enabled:false,validity_status:'expired'}),{label:'已到期',kind:'ended'});
 assert.equal(state({enabled:false,validity_status:'active'}).kind,'paused');
});

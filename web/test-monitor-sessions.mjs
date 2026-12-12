import assert from 'node:assert/strict';
import test from 'node:test';
import {loadTS} from './test-load-ts.mjs';

const {zoneFor,closeFor,closeReview,marketsFor,beijingInput,parseBeijingInput,beijingZone,beijingWindows,beijingScheduleGroups,validityLabel,effectiveWindows,marketClocks,sessionPresets,sessionState,timingForEditor,timingIssue,windowIssue}=await loadTS('monitorSessions');
const interval={interval_seconds:120,schedule:null};
const row=(start,end)=>({start,end});
const fixed=(timezone,...times)=>({...interval,schedule:{kind:'daily',weekdays:[0,1,2,3,4],timezone,times}});

test('after-close review is explicit and round-trips independently of regular sessions',()=>{
 const review={start:'19:10',end:'19:40',basis:'close'};
 assert.equal(windowIssue([review],'CN'),'');
 assert.match(windowIssue([{...review,start:'14:10'}],'CN'),/15:00/);
 assert.match(windowIssue([review],'US'),/盘后复查/);
 const value={...interval,session_windows:{CN:[row('09:00','16:00'),review]}};
 assert.deepEqual(timingForEditor(value,'CN').session_windows,value.session_windows);
 assert.deepEqual(effectiveWindows(value,'CN'),[row('09:30','11:30'),row('13:00','15:00'),review]);
 assert.equal(sessionState(interval,true,'CN',{CN:'19:15',US:'06:15'}),'时段外等待');
 assert.equal(sessionState(value,true,'CN',{CN:'19:15',US:'06:15'}),'已启用');
});

test('market presets, adjacent and cross-midnight windows',()=>{
 for(const [market,presets] of Object.entries(sessionPresets))for(const p of presets)assert.equal(windowIssue(p.windows,market),'');
 assert.equal(windowIssue([row('00:00','04:00'),row('20:00','00:00')],'US'),'');
 assert.match(windowIssue([row('23:00','03:15'),row('03:14','05:00')],'US'),/重叠/);
 assert.match(windowIssue([row('24:00','01:00')],'US'),/填写/);
 assert.match(windowIssue([row('11:00','11:00')],'US'),/不同/);
 const windows=Array.from({length:8},(_,index)=>row('10:0'+index,'10:0'+(index+1)));
 assert.equal(windowIssue(windows,'US'),'');
 assert.match(windowIssue([...windows,row('11:00','12:00')],'US'),/1–8/);
 assert.match(windowIssue([],'US'),/1–8/);
});

test('A-share windows intersect actual opening hours and exclude lunch',()=>{
 const range=row('10:00','14:00');
 assert.equal(windowIssue([range],'CN'),'');
 assert.equal(windowIssue([row('09:00','16:00')],'CN'),'');
 assert.match(windowIssue([row('20:00','09:45')],'CN'),/跨日/);
 assert.match(windowIssue([row('11:30','13:00')],'CN'),/交易时间/);
 const value={...interval,session_windows:{CN:[range]}};
 assert.deepEqual(effectiveWindows(value,'CN'),[row('10:00','11:30'),row('13:00','14:00')]);
 for(const t of ['09:59','11:30','12:30','14:00','22:45'])assert.equal(sessionState(value,true,'CN',{CN:t}),'时段外等待');
 for(const t of ['10:00','11:29','13:00'])assert.equal(sessionState(value,true,'CN',{CN:t}),'已启用');
 const atEnd={...value,...fixed('Asia/Shanghai','14:00')};
 assert.equal(sessionState(atEnd,true,'CN',{CN:'14:00'}),'已启用');
 assert.equal(sessionState(atEnd,true,'CN',{CN:'14:01'}),'时段外等待');
});

test('legacy fixed close converts once in its original market time zone',()=>{
 for(const [market,zone,legacy,close] of [['CN','Asia/Shanghai','15:05','15:00'],['US','America/New_York','16:05','16:00']]){
  const old={...fixed(zone,legacy,close),trading_only:false};
  const saved=timingForEditor(old,market);
  assert.deepEqual(saved.schedule.times,[close]);
  assert.deepEqual(saved.session_windows[market],sessionPresets[market][0].windows);
  assert.deepEqual(timingForEditor(saved,market),saved);
  assert.deepEqual(timingForEditor({...old,session_windows:{}},market).schedule.times,[legacy,close]);
  assert.equal(sessionState({...old,schedule:{...old.schedule,times:[legacy]}},true,market,{[market]:close}),'已启用');
 }
 assert.deepEqual(timingForEditor(fixed('Asia/Shanghai','16:05'),'US').schedule.times,['16:05']);
 assert.deepEqual(timingForEditor(interval,'mixed').session_windows,{CN:sessionPresets.CN[0].windows,US:sessionPresets.US[0].windows});
 assert.match(timingIssue(fixed('America/New_York','25:30'),'US'),/HH:MM/);
});

test('market clocks follow DST and status distinguishes known clock exclusions from pause',()=>{
 assert.deepEqual(marketClocks(new Date('2026-07-15T13:30:00Z')),{CN:'21:30',US:'09:30'});
 assert.deepEqual(marketClocks(new Date('2026-12-03T14:30:00Z')),{CN:'22:30',US:'09:30'});
 const overnight={...interval,session_windows:{US:[row('20:30','03:15')]}};
 for(const US of ['20:30','23:59','00:00','03:14'])assert.equal(sessionState(overnight,true,'US',{US}),'已启用');
 assert.equal(sessionState(overnight,true,'US',{US:'03:15'}),'时段外等待');
 assert.equal(sessionState(interval,false,'mixed',{CN:'10:00',US:'09:30'}),'已暂停');
 assert.equal(sessionState(interval,true,'mixed',{CN:'21:30',US:'10:00'}),'已启用');
 assert.equal(sessionState(interval,true,'US',marketClocks(new Date('2026-12-05T15:00:00Z'))),'已启用');
});

test('US windows and fixed weekdays in Beijing follow exchange DST and cross midnight',()=>{
 const winter=new Date('2026-12-04T15:00Z'),summer=new Date('2026-07-17T15:00Z');
 for(const [date,open,close] of [[winter,'22:30','05:00'],[summer,'21:30','04:00']]){
  assert.deepEqual(beijingWindows('US',sessionPresets.US[0].windows,date),[row(open,close)]);
  const schedule={kind:'daily',timezone:'America/New_York',times:['09:30','16:00'],weekdays:[4]};
  assert.deepEqual(beijingScheduleGroups(schedule,date),[{weekdays:[4],times:[open]},{weekdays:[5],times:[close]}]);
  const custom={...row('22:30','03:10'),timezone:beijingZone};
  assert.deepEqual(beijingWindows('US',[custom],date),[custom]);
  assert.equal(sessionState({...interval,session_windows:{US:[custom]}},true,'US',{CN:'01:30',US:'12:30'}),'已启用');
 }
});
test('deadline round-trips as a Beijing wall time and old monitors default to ongoing',()=>{
 const deadline='2035-01-02T01:05',stamp=parseBeijingInput(deadline);
 assert.equal(stamp,Date.parse('2035-01-01T17:05:00Z')/1000);
 assert.equal(beijingInput(stamp),deadline);
 assert.equal(parseBeijingInput('2035-02-31T12:13'),undefined);
 assert.deepEqual(timingForEditor(interval,'US').validity,{mode:'always'});
 assert.match(validityLabel({mode:'until',expires_at:stamp}),/2035-01-02 01:05/);
 assert.equal(timingIssue({...interval,validity:{mode:'once'}},'US'),'');
 assert.match(timingIssue({...interval,validity:{mode:'until',expires_at:1}},'US'),/截止/);
});

test('monitor presets share regular and review windows and preserve editor fields',()=>{
 assert.deepEqual(marketsFor('mixed'),['CN','US']);
 assert.deepEqual(marketsFor('US'),['US']);
 assert.equal(zoneFor('CN'),beijingZone);
 assert.equal(zoneFor('US'),'America/New_York');
 assert.deepEqual([closeFor('CN'),closeFor('US')],['15:00','16:00']);
 assert.equal(sessionPresets.CN[4].windows[2],closeReview);
 assert.equal(sessionPresets.US[6].windows[1],sessionPresets.US[0].windows[0]);
 const extra={original:true};
 const source={...row('20:00','04:00'),extra};
 const converted=beijingWindows('US',[source],new Date('2026-11-01T06:00:00Z'))[0];
 assert.deepEqual(converted,{...row('09:00','17:00'),extra});
 assert.equal(converted.extra,extra);
 assert.equal(source.start,'20:00');
});

test('Beijing weekday rollover handles negative offsets and missing deadlines',()=>{
 const schedule={kind:'daily',timezone:'Asia/Tokyo',times:['00:30','01:00'],weekdays:[0]};
 assert.deepEqual(beijingScheduleGroups(schedule,new Date('2026-01-05T10:00Z')),
  [{weekdays:[6],times:['23:30']},{weekdays:[0],times:['00:00']}]);
 assert.equal(validityLabel(),'一直有效');
 assert.equal(validityLabel({mode:'once'}),'一次性 · 首次命中后失效');
 assert.equal(validityLabel({mode:'until'}),'截止至 待填写（北京）');
 assert.equal(beijingInput(NaN),'');
 assert.equal(parseBeijingInput(''),undefined);
 assert.equal(parseBeijingInput('2035-01-02T01:05:00'),undefined);
});

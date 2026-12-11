export type Market='CN'|'US';
export type MonitorMarket=Market|'mixed';
export const beijingZone='Asia/Shanghai';
export type SessionWindow={start:string;end:string;basis?:'close';timezone?:'Asia/Shanghai'};
export type SessionWindows=Partial<Record<Market,SessionWindow[]>>;
export type DailySchedule={kind:'daily';times:string[];timezone:string;weekdays:number[]};
export type Validity={mode:'always'|'once'}|{mode:'until';expires_at?:number};
export type Timing={interval_seconds:number;schedule:DailySchedule|null;session_windows?:SessionWindows|null;validity?:Validity};

const morning={start:'09:30',end:'11:30'},afternoon={start:'13:00',end:'15:00'};
export const closeReview:SessionWindow={start:'15:00',end:'16:00',basis:'close'};
const regular={start:'09:30',end:'16:00'},pre={start:'04:00',end:'09:30'},post={start:'16:00',end:'20:00'},night={start:'20:00',end:'04:00'};
export const sessionPresets:Record<Market,{name:string;windows:SessionWindow[]}[]>={
 CN:[{name:'常规交易',windows:[morning,afternoon]},{name:'仅上午',windows:[morning]},{name:'仅下午',windows:[afternoon]},
     {name:'盘后复查',windows:[closeReview]},{name:'常规及盘后复查',windows:[morning,afternoon,closeReview]}],
 US:[{name:'常规交易',windows:[regular]},{name:'盘前',windows:[pre]},{name:'盘后',windows:[post]},{name:'夜盘',windows:[night]},
     {name:'常规及盘后',windows:[regular,post]},{name:'盘前至盘后',windows:[pre,regular,post]},{name:'全时段',windows:[pre,regular,post,night]}],
};
export const zoneFor=(market:Market)=>market==='US'?'America/New_York':'Asia/Shanghai';
export const marketsFor=(market:MonitorMarket):Market[]=>market==='mixed'?['CN','US']:[market];
export const closeFor=(market:Market)=>market==='US'?'16:00':'15:00';
export const windowsFor=(timing:Timing,market:Market)=>timing.session_windows?.[market]??sessionPresets[market][0].windows;
const timePattern=/^(?:[01]\d|2[0-3]):[0-5]\d$/;
const minute=(value:string)=>Number(value.slice(0,2))*60+Number(value.slice(3));
const dayNames=['一','二','三','四','五','六','日'];
const offsetFormats=new Map<string,Intl.DateTimeFormat>();
function beijingShift(zone:string,now:Date){
 if(zone===beijingZone)return 0;
 let format=offsetFormats.get(zone);
 if(!format){
  format=new Intl.DateTimeFormat('en-GB',{timeZone:zone,timeZoneName:'longOffset'});
  offsetFormats.set(zone,format);
 }
 const value=format.formatToParts(now).find(part=>part.type==='timeZoneName')?.value||'GMT';
 const offset=/GMT([+-])(\d{2}):(\d{2})/.exec(value);
 const mins=offset?(offset[1]==='-'?-1:1)*(Number(offset[2])*60+Number(offset[3])):0;
 return 480-mins;
}
function shiftClock(time:string,offset:number){
 const absolute=minute(time)+offset,within=(absolute%1440+1440)%1440;
 return {time:String(Math.floor(within/60)).padStart(2,'0')+':'+String(within%60).padStart(2,'0'),day:Math.floor(absolute/1440)};
}
export function beijingWindows(market:Market,windows:SessionWindow[],now=new Date()):SessionWindow[]{
 return windows.map(w=>market==='CN'||w.timezone===beijingZone?{...w}:{
  ...w,start:shiftClock(w.start,beijingShift(zoneFor('US'),now)).time,
  end:shiftClock(w.end,beijingShift(zoneFor('US'),now)).time,
 });
}
export function beijingScheduleGroups(schedule:DailySchedule,now=new Date()){
 const groups=new Map<string,{weekdays:number[];times:string[]}>();
 const offset=beijingShift(schedule.timezone,now);
 for(const time of schedule.times){
  if(!timePattern.test(time))continue;
  const shifted=shiftClock(time,offset);
  const weekdays=schedule.weekdays.map(d=>(d+shifted.day+7)%7).sort();
  const key=weekdays.join(',');
  const group=groups.get(key)||{weekdays,times:[]};
  group.times.push(shifted.time);groups.set(key,group);
 }
 return [...groups.values()];
}
export function scheduleLabel(schedule:DailySchedule,now=new Date()){
 return beijingScheduleGroups(schedule,now).map(({weekdays,times})=>{
  const consecutive=weekdays.length>2&&weekdays.every((day,i)=>day===weekdays[0]+i);
  const days=weekdays.length===7?'每天':consecutive?'周'+dayNames[weekdays[0]]+'至周'+dayNames[weekdays[weekdays.length-1]]:'周'+weekdays.map(i=>dayNames[i]).join('、');
  return days+' '+times.join('、');
 }).join('；');
}
export function beijingInput(stamp?:number){
 return stamp&&Number.isFinite(stamp)?new Date((stamp+8*3600)*1000).toISOString().slice(0,16):'';
}
export function parseBeijingInput(value:string){
 if(!/^\d{4}-\d\d-\d\dT\d\d:\d\d$/.test(value))return undefined;
 const stamp=Date.parse(value+':00+08:00')/1000;
 return beijingInput(stamp)===value?stamp:undefined;
}
export function validityLabel(validity?:Validity){
 if(validity?.mode==='once')return '一次性 · 首次命中后失效';
 if(validity?.mode==='until')return '截止至 '+(beijingInput(validity.expires_at).replace('T',' ')||'待填写')+'（北京）';
 return '一直有效';
}
export function sessionLabel(windows:SessionWindow[]){
 return windows.map(({start,end,basis})=>(basis==='close'?'盘后复查 ':'')+start+'–'+(start>end?'次日 ':'')+end).join('、');
}

export function windowIssue(windows:SessionWindow[],market:Market){
 if(!windows.length||windows.length>8)return '每个市场可设置 1–8 个检查时段。';
 const spans:{start:number;end:number;review:boolean}[]=[];
 for(const {start,end,basis} of windows){
  if(!timePattern.test(start)||!timePattern.test(end))return '请填写每个时段的起止时间。';
  if(start===end)return '起止时间须不同。';
  if(basis==='close'){
   if(market!=='CN'||start<'15:00'||end<=start)return '盘后复查须在 15:00 或以后开始，并在当天结束。';
  }else if(market==='CN'&&!(start<end&&[morning,afternoon].some(r=>start<r.end&&end>r.start)))return 'A 股时段不能跨日，盘中须覆盖上午或下午的交易时间。收盘后请选择「盘后复查」。';
  const review=basis==='close';
  if(end<start){
   spans.push({start:minute(start),end:1440,review});
   if(end!=='00:00')spans.push({start:0,end:minute(end),review});
  }
  else spans.push({start:minute(start),end:minute(end),review});
 }
 spans.sort((a,b)=>Number(a.review)-Number(b.review)||a.start-b.start);
 if(spans.some((r,i)=>i>0&&r.review===spans[i-1].review&&r.start<spans[i-1].end))return '检查时段有重叠，请调整起止时间。';
 return '';
}

export function timingForEditor(value:Timing,market:MonitorMarket):Timing{
 const windows:SessionWindows={...value.session_windows};
 let schedule=value.schedule??null;
 for(const m of marketsFor(market)){
  if(!value.session_windows&&schedule?.timezone===zoneFor(m)){
   const oldClose=m==='US'?'16:05':'15:05';
   schedule={...schedule,times:[...new Set(schedule.times.map(t=>t===oldClose?closeFor(m):t))]};
  }
  windows[m]=windowsFor(value,m).map(r=>({...r}));
 }
 return {interval_seconds:value.interval_seconds,schedule,session_windows:windows,validity:value.validity||{mode:'always'}};
}

export function timingIssue(value:Timing,market:MonitorMarket){
 if(value.validity?.mode==='until'&&!(Number(value.validity.expires_at)>Date.now()/1000))return '请选择晚于当前时间的北京时间截止时刻。';
 if(value.schedule){
  const {times,weekdays}=value.schedule;
  if(!times.length||times.length>24||!times.every(t=>timePattern.test(t)))return '固定时刻请填写 1–24 个 HH:MM 时间。';
  if(!weekdays.length)return '请至少选择一个执行星期。';
 }else if(!Number.isInteger(value.interval_seconds)||value.interval_seconds<30||value.interval_seconds>86400){
  return '检查间隔须为 30–86400 秒。';
 }
 return marketsFor(market).map(m=>windowIssue(windowsFor(value,m),m)).find(Boolean)||'';
}

const clocks={
 CN:new Intl.DateTimeFormat('en-GB',{timeZone:zoneFor('CN'),hour:'2-digit',minute:'2-digit',hourCycle:'h23'}),
 US:new Intl.DateTimeFormat('en-GB',{timeZone:zoneFor('US'),hour:'2-digit',minute:'2-digit',hourCycle:'h23'}),
};
export function marketClocks(now:Date){
 return {CN:clocks.CN.format(now),US:clocks.US.format(now)};
}
export function clockInWindows(time:string,windows:SessionWindow[],includeEnd:boolean){
 return windows.some(({start,end})=>time===end?includeEnd:start<end?time>=start&&time<end:time>=start||time<end);
}
export function effectiveWindows(value:Timing,market:Market):SessionWindow[]{
 const windows=windowsFor(value,market);
 if(market==='US')return windows;
 return windows.flatMap(w=>w.basis==='close'?[w]:[morning,afternoon].map(session=>({
  start:w.start>session.start?w.start:session.start,end:w.end<session.end?w.end:session.end,
 })).filter(r=>r.start<r.end));
}
export function sessionState(value:Timing,enabled:boolean,market:MonitorMarket,clocks:Record<Market,string>){
 if(!enabled)return '已暂停';
 const within=marketsFor(market).some(m=>{
  const schedule=value.schedule;
  const clockMarket=(['CN','US'] as const).find(z=>zoneFor(z)===schedule?.timezone);
  const includeEnd=!!schedule&&(!clockMarket||schedule.times.includes(clocks[clockMarket])||
    (!value.session_windows&&clockMarket===m&&clocks[m]===closeFor(m)&&schedule.times.includes(m==='US'?'16:05':'15:05')));
  const windows=effectiveWindows(value,m);
  return clockInWindows(windows[0]?.timezone===beijingZone?clocks.CN:clocks[m],windows,includeEnd);
 });
 return within?'已启用':'时段外等待';
}

import {monitorTiming} from './monitorTimingModel';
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
const minute=(value:string)=>Number(value.slice(0,2))*60+Number(value.slice(3));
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
 const groups=monitorTiming<{weekdays:number[];times:string[]}[]>('groups',schedule,beijingShift(schedule.timezone,now));
 return groups.map(({weekdays,times})=>({weekdays,times}));
}
export function scheduleLabel(schedule:DailySchedule,now=new Date()){
 return monitorTiming<string>('scheduleLabel',schedule,beijingShift(schedule.timezone,now));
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
 return monitorTiming<string>('sessionLabel',windows);
}

export function windowIssue(windows:SessionWindow[],market:Market){
 return monitorTiming<string>('windowIssue',windows,market);
}

function timingInput(value:Timing){
 const {interval_seconds,schedule,session_windows,validity}=value;
 return {interval_seconds,schedule,session_windows,validity};
}
export function timingForEditor(value:Timing,market:MonitorMarket):Timing{
 const windows:SessionWindows={...value.session_windows};
 const times=monitorTiming<string[]|null>('editorTimes',timingInput(value),market);
 const schedule=times&&value.schedule?{...value.schedule,times}:value.schedule??null;
 for(const m of marketsFor(market))windows[m]=windowsFor(value,m).map(row=>({...row}));
 return {interval_seconds:value.interval_seconds,schedule,session_windows:windows,validity:value.validity||{mode:'always'}};
}
export function timingIssue(value:Timing,market:MonitorMarket){
 const validUntil=value.validity?.mode!=='until'||Number(value.validity.expires_at)>Date.now()/1000;
 return monitorTiming<string>('timingIssue',timingInput(value),market,validUntil);
}
const clocks={
 CN:new Intl.DateTimeFormat('en-GB',{timeZone:zoneFor('CN'),hour:'2-digit',minute:'2-digit',hourCycle:'h23'}),
 US:new Intl.DateTimeFormat('en-GB',{timeZone:zoneFor('US'),hour:'2-digit',minute:'2-digit',hourCycle:'h23'}),
};
export function marketClocks(now:Date){
 return {CN:clocks.CN.format(now),US:clocks.US.format(now)};
}
export function clockInWindows(time:string,windows:SessionWindow[],includeEnd:boolean){
 return monitorTiming<boolean>('contains',time,windows,includeEnd);
}
export function effectiveWindows(value:Timing,market:Market):SessionWindow[]{
 const rows=windowsFor(value,market);
 if(market==='US')return rows;
 const parts=monitorTiming<(number|[string,string])[]>('mainlandParts',rows);
 return parts.map(part=>typeof part==='number'?rows[part]:{start:part[0],end:part[1]});
}
export function sessionState(value:Timing,enabled:boolean,market:MonitorMarket,clocks:Record<Market,string>){
 return monitorTiming<string>('sessionState',timingInput(value),enabled,market,clocks);
}

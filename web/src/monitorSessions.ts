import {monitorTiming} from './monitorTimingModel';
export type Market='CN'|'US';
export type MonitorMarket=Market|'mixed';
export type SessionWindow={start:string;end:string;basis?:'close';timezone?:'Asia/Shanghai'};
export type SessionWindows=Partial<Record<Market,SessionWindow[]>>;
export type DailySchedule={kind:'daily';times:string[];timezone:string;weekdays:number[]};
export type Validity={mode:'always'|'once'}|{mode:'until';expires_at?:number};
export type Timing={interval_seconds:number;schedule:DailySchedule|null;session_windows?:SessionWindows|null;validity?:Validity};

type Preset=[name:string,parts:string[]];
const preset=monitorTiming<{
 zones:{CN:'Asia/Shanghai';US:'America/New_York'};markets:Record<MonitorMarket,Market[]>;
 close:Record<Market,string>;beijingMinutes:number;parts:Record<string,SessionWindow>;CN:Preset[];US:Preset[];
}>('presets');
export const beijingZone=preset.zones.CN;
export const closeReview=preset.parts.review;
function presets(market:Market){
 return preset[market].map(([name,parts])=>({name,windows:parts.map(key=>preset.parts[key])}));
}
export const sessionPresets={CN:presets('CN'),US:presets('US')};
export const zoneFor=(market:Market)=>preset.zones[market];
export const marketsFor=(market:MonitorMarket)=>[...preset.markets[market]];
export const closeFor=(market:Market)=>preset.close[market];
export const windowsFor=(timing:Timing,market:Market)=>timing.session_windows?.[market]??sessionPresets[market][0].windows;
const offsetFormats=new Map<string,Intl.DateTimeFormat>();
function utcOffset(zone:string,now:Date){
 if(zone===beijingZone)return preset.beijingMinutes;
 let format=offsetFormats.get(zone);
 if(!format){
  format=new Intl.DateTimeFormat('en-GB',{timeZone:zone,timeZoneName:'longOffset'});
  offsetFormats.set(zone,format);
 }
 const value=format.formatToParts(now).find(part=>part.type==='timeZoneName')?.value||'GMT';
 const offset=/GMT([+-])(\d{2}):(\d{2})/.exec(value);
 return offset?(offset[1]==='-'?-1:1)*(Number(offset[2])*60+Number(offset[3])):0;
}
export function beijingWindows(market:Market,windows:SessionWindow[],now=new Date()):SessionWindow[]{
 const times=monitorTiming<([string,string]|null)[]>('beijingWindows',market,
  windows.map(({start,end,timezone})=>({start,end,timezone})),utcOffset(zoneFor(market),now));
 return times.map((pair,i)=>pair?{...windows[i],start:pair[0],end:pair[1]}:{...windows[i]});
}
export function beijingScheduleGroups(schedule:DailySchedule,now=new Date()){
 const groups=monitorTiming<{weekdays:number[];times:string[]}[]>('groups',schedule,utcOffset(schedule.timezone,now));
 return groups.map(({weekdays,times})=>({weekdays,times}));
}
export function scheduleLabel(schedule:DailySchedule,now=new Date()){
 return monitorTiming<string>('scheduleLabel',schedule,utcOffset(schedule.timezone,now));
}
export function beijingInput(stamp?:number){
 const millis=monitorTiming<number|null>('wallMillis',stamp);
 return millis===null?'':new Date(millis).toISOString().slice(0,16);
}
export function parseBeijingInput(value:string){
 const stamp=Date.parse(value+':00+08:00')/1000;
 return monitorTiming<boolean>('wallValid',value,beijingInput(stamp))?stamp:undefined;
}
export function validityLabel(validity?:Validity){
 const input=validity?.mode==='until'?beijingInput(validity.expires_at):'';
 return monitorTiming<string>('validityLabel',validity?.mode,input);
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
 const expires=value.validity?.mode==='until'?Number(value.validity.expires_at):undefined;
 return monitorTiming<string>('timingIssue',timingInput(value),market,expires,Date.now()/1000);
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

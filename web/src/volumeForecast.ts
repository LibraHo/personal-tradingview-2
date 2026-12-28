import {useEffect,useMemo,useState} from 'react';
import type {Bar} from './indicators';
import {plotGeometry} from './plotGeometry';

type Window=[number,number];
const iso=(date:Date)=>date.toISOString().slice(0,10);
const markets=['Asia/Shanghai','America/New_York'].map(timeZone=>({
 day:new Intl.DateTimeFormat('sv-SE',{timeZone,year:'numeric',month:'2-digit',day:'2-digit'}),
 clock:new Intl.DateTimeFormat('en-GB',{timeZone,hour:'2-digit',minute:'2-digit',hourCycle:'h23'}),
}));

function groupStart(day:string,period:string){
 if(period==='1mo')return day.slice(0,7)+'-01';
 if(period!=='1w')return day;
 const date=new Date(day+'T00:00:00Z');
 date.setUTCDate(date.getUTCDate()-(date.getUTCDay()+6)%7);
 return iso(date);
}

// Pair the calendar service's start and end labels. This preserves short final
// bars, exchange holidays, lunch breaks, and early closes without a second clock.
export function forecastWindows(starts:number[],ends:number[],bar:Bar,period:string,aggregate:boolean,us:boolean){
 if(starts.length!==ends.length)return [];
 if(!aggregate){
  const index=(bar.bar_label==='end'?ends:starts).indexOf(bar.time);
  return index<0?[]:[[starts[index],ends[index]] as Window];
 }
 const group=groupStart(bar.trade_date,period),windows:Window[]=[];
 for(let i=0;i<starts.length;i++){
  const day=markets[+us].day.format(starts[i]*1000);
  if(groupStart(day,period)!==group)break;
  windows.push([starts[i],ends[i]]);
 }
 return windows;
}

export function volumeBaseline(bars:Bar[],aggregate:boolean,us:boolean){
 const last=bars.at(-1);
 if(!last)return 0;
 const typical:number[]=[],matching:number[]=[];
 const clock=markets[+us].clock,slot=clock.format(last.time*1000);
 for(let i=bars.length-2;i>=0&&matching.length<20;i--){
  const bar=bars[i],v=bar.volume;
  if(v===null||!Number.isFinite(v)||v<0||bar.time>=last.time||(!aggregate&&bar.session!==last.session))continue;
  if(typical.length<20)typical.push(v);
  // US daylight-saving changes are whole hours. Most minute bars can be
  // rejected before asking Intl to format an exchange-local timestamp.
  if(aggregate||((last.time-bar.time)%3600===0&&clock.format(bar.time*1000)===slot))matching.push(v);
 }
 const sample=matching.length>=3?matching:typical;
 if(sample.length<3)return 0;
 sample.sort((a,b)=>a-b);
 const mid=Math.floor(sample.length/2);
 return (sample[mid]+sample[Math.floor((sample.length-1)/2)])/2;
}

export function tradingProgress(windows:Window[],now:number){
 if(!windows.length||now<windows[0][0]||now>=windows[windows.length-1][1])return null;
 let elapsed=0,duration=0;
 for(const [open,close] of windows){
  elapsed+=Math.max(0,Math.min(close,now)-open);
  duration+=close-open;
 }
 return duration>0?elapsed/duration:null;
}

export function useVolumeForecast(module:WebAssembly.Module,symbol:string,period:string,mode:string,bars:Bar[],enabled:boolean,refresh:number){
 const bar=bars.at(-1),us=symbol.startsWith('US.');
 const aggregate=!period.endsWith('m')||(!us&&period==='240m');
 const query=enabled&&bar?new URLSearchParams({symbol,period:aggregate?'60m':period,
  mode:aggregate?'regular':mode,day:groupStart(bar.trade_date,period)}).toString():'';
 const [grid,setGrid]=useState<{query:string;starts:number[];ends:number[]}>();
 useEffect(()=>{
  if(!query)return;
  const controller=new AbortController();
  const read=async(label:string)=>{
   const res=await fetch('/api/chart/time-grid?'+query+'&label='+label,{signal:controller.signal});
   if(!res.ok)throw Error();
   const {times}=await res.json();
   if(!Array.isArray(times)||!times.every(Number.isFinite))throw Error();
   return times as number[];
  };
  Promise.all([read('start'),read('end')]).then(([starts,ends])=>{
   if(!controller.signal.aborted)setGrid({query,starts,ends});
  }).catch(()=>{if(!controller.signal.aborted)setGrid(undefined)});
  return ()=>controller.abort();
 },[query,refresh]);
 const windows=useMemo(()=>bar&&grid?.query===query?forecastWindows(grid.starts,grid.ends,bar,period,aggregate,us):[],
  [grid,query,bar?.time,bar?.trade_date,bar?.bar_label,period,aggregate,us]);
 const baseline=useMemo(()=>windows.length?volumeBaseline(bars,aggregate,us):0,[windows,bars,aggregate,us]);
 const [,tick]=useState(0);
 useEffect(()=>{
  if(!windows.length||!baseline)return;
  const end=windows[windows.length-1][1]*1000;
  let timer:ReturnType<typeof setTimeout>;
  function schedule(){
   const wait=end-Date.now();
   if(wait>0)timer=setTimeout(()=>{tick(n=>n+1);schedule()},Math.min(wait,15000));
  }
  schedule();
  return ()=>clearTimeout(timer);
 },[windows,baseline]);
 const progress=tradingProgress(windows,Date.now()/1000);
 if(!bar||bar.volume==null||progress===null||!baseline)return undefined;
 const total=Math.round(plotGeometry(module).volume_total(bar.volume,baseline,progress));
 return Number.isFinite(total)&&total>bar.volume?total:undefined;
}

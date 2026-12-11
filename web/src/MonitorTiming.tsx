import {useEffect,useState} from 'react';
import {beijingInput,beijingScheduleGroups,beijingWindows,beijingZone,parseBeijingInput,scheduleLabel,clockInWindows,closeFor,closeReview,effectiveWindows,marketClocks,marketsFor,sessionLabel,sessionPresets,timingForEditor,timingIssue,windowsFor,type Market,type MonitorMarket,type SessionWindow,type Timing} from './monitorSessions';
export {marketClocks} from './monitorSessions';
export {timingForEditor,timingIssue,sessionState,type Timing} from './monitorSessions';
const dayNames=['一','二','三','四','五','六','日'];
const intervals=[30,60,120,300,600,900,1800,3600];
function duration(seconds:number){
 if(seconds>=3600&&seconds%3600===0)return (seconds/3600)+' 小时';
 if(seconds>=60&&seconds%60===0)return (seconds/60)+' 分钟';
 return seconds+' 秒';
}

export function useMarketClocks(){
 const [clocks,setClocks]=useState(()=>marketClocks(new Date()));
 useEffect(()=>{
  let timer:number;
  function update(){
   setClocks(marketClocks(new Date()));
   timer=window.setTimeout(update,60000-Date.now()%60000);
  }
  update();return ()=>window.clearTimeout(timer);
 },[]);
 return clocks;
}

export function timingText(value:Timing,market:MonitorMarket){
 const {schedule}=timingForEditor(value,market);
 const frequency=schedule?scheduleLabel(schedule):value.interval_seconds>=30?'每 '+duration(value.interval_seconds)+'检查':'请设置扫描间隔';
 const sessions=marketsFor(market).map(m=>(market==='mixed'?(m==='US'?'美股 ':'A 股 '):'')+sessionLabel(beijingWindows(m,effectiveWindows(value,m)))).join(' / ');
 return (schedule?'北京时间 ':'')+frequency+' · '+(schedule?'':'北京时间 ')+sessions;
}

function SessionFields({market,windows,onChange}:{market:Market;windows:SessionWindow[];onChange:(windows:SessionWindow[])=>void}){
 const [customizing,setCustomizing]=useState(false);
 const presets=sessionPresets[market];
 const preset=presets.find(p=>p.windows.length===windows.length&&p.windows.every(w=>windows.some(r=>r.start===w.start&&r.end===w.end&&r.basis===w.basis&&(market!=='US'||!r.timezone))));
 const custom=customizing||!preset;
 const shown=beijingWindows(market,windows);
 function saveCustom(rows:SessionWindow[]){
  onChange(market==='US'?rows.map(row=>({...row,timezone:beijingZone})):rows);
 }
 function changePreset(name:string){
  setCustomizing(name==='custom');
  const next=presets.find(p=>p.name===name);
  if(next)onChange(next.windows.map(w=>({...w})));
  else if(preset)saveCustom(shown);
 }
 const label=market==='US'?'美股检查时段':'A 股检查时段';
 return <section className="monitor-sessions" aria-label={label}>
  <label>{label}<select aria-label={label} value={custom?'custom':preset.name} onChange={e=>changePreset(e.target.value)}>
   {presets.map(p=><option key={p.name} value={p.name}>{p.name}</option>)}<option value="custom">自定义时段</option>
  </select></label>
  <small>{market==='CN'?'北京时间，盘中自动跳过午休':windows.some(row=>!row.timezone)?'北京时间，随美股夏冬令时调整':'北京时间'}{!custom&&' · '+sessionLabel(shown)}</small>
  {market==='CN'&&windows.some(w=>w.basis==='close')&&<small>盘后复查使用当日收盘的最后一根 K 线，同一根收线命中只推送一次。</small>}
  {custom&&market==='US'&&windows.some(row=>!row.timezone)&&<small>修改后，时段将固定为输入的北京时间。</small>}
  {custom&&<div className="monitor-windows">{shown.map((row,i)=><div key={i} className="monitor-window">
   {market==='CN'&&<label>检查方式<select aria-label={label+' '+(i+1)+' 检查方式'} value={row.basis||'regular'}
    onChange={e=>saveCustom(shown.map((w,index)=>index===i?(e.target.value==='close'?{...closeReview}:{start:'09:30',end:'11:30'}):w))}>
    <option value="regular">盘中</option><option value="close">盘后复查</option></select></label>}
   {(['start','end'] as const).map(key=><label key={key}>{key==='start'?'开始':'结束'}<input aria-label={label+' '+(i+1)+(key==='start'?' 开始':' 结束')} type="time" required step={60} value={row[key]}
     onChange={e=>saveCustom(shown.map((w,index)=>index===i?{...w,[key]:e.target.value}:w))}/></label>)}
   {row.start>row.end&&market==='US'&&<small>次日结束</small>}
   <button type="button" disabled={windows.length===1} aria-label={'移除'+label+' '+(i+1)} onClick={()=>saveCustom(shown.filter((_,index)=>index!==i))}>移除</button>
  </div>)}<button type="button" disabled={windows.length>=8} onClick={()=>saveCustom([...shown,{start:'',end:''}])}>添加时段</button></div>}
 </section>;
}

export function TimingFields({value,market,onChange}:{value:Timing;market:MonitorMarket;onChange:(value:Timing)=>void}){
 const schedule=value.schedule;
 const [customInterval,setCustomInterval]=useState(false);
 const [lastFixed,setLastFixed]=useState<Timing['schedule']>(schedule);
 const custom=customInterval||!intervals.includes(value.interval_seconds);
 const local=market==='US'?'US':'CN';
 const windows=beijingWindows(local,effectiveWindows(value,local));
 const close=beijingWindows(local,[{start:closeFor(local),end:closeFor(local)}])[0].end;
 const defaultTime=clockInWindows(close,windows,true)?close:windows[0]?.start||close;
 const issue=timingIssue(value,market);
 const groups=schedule?beijingScheduleGroups(schedule):[];
 const weekdays=market==='CN'?[0,1,2,3,4]:[0,1,2,3,4,5,6];
 const skippedTimes=!issue&&schedule&&market!=='mixed'?groups.flatMap(g=>g.times).filter(t=>!clockInWindows(t,windows,true)):[];
 const validity=value.validity||{mode:'always'};
 return <div className="monitor-timing">
  <div className="scan-controls"><label>执行方式<select value={schedule?'daily':'interval'} onChange={e=>{
   if(e.target.value==='interval'){setLastFixed(schedule);onChange({...value,schedule:null})}
   else onChange({...value,interval_seconds:Number.isInteger(value.interval_seconds)&&value.interval_seconds>=30&&value.interval_seconds<=86400?value.interval_seconds:120,
    schedule:lastFixed||{kind:'daily',timezone:beijingZone,times:[defaultTime],weekdays}});
  }}><option value="interval">时段内按间隔检查</option><option value="daily">按固定时刻检查</option></select></label>
  {schedule&&schedule.timezone!==beijingZone?<div className="monitor-legacy-time"><strong>执行时间（北京时间）</strong>
    <span>{scheduleLabel(schedule)}</span><small>此任务跟随原时区的夏冬令时。</small>
    <button type="button" onClick={()=>onChange({...value,schedule:{...schedule,timezone:beijingZone,times:groups.length===1?groups[0].times:[''],weekdays:groups.length===1?groups[0].weekdays:weekdays}})}>重新设置北京时间</button>
   </div>:schedule?<><label>执行时间（北京时间，多个用逗号分隔）<input required placeholder="09:35, 15:00" value={schedule.times.join(',')} onChange={e=>onChange({...value,schedule:{...schedule,times:e.target.value.split(/[,，]/).map(t=>t.trim())}})}/></label>
   <div className="monitor-weekdays" role="group" aria-label="执行星期（北京时间）"><small>北京星期</small>{dayNames.map((name,i)=><label key={name}><input type="checkbox" checked={schedule.weekdays.includes(i)} onChange={e=>onChange({...value,schedule:{...schedule,weekdays:e.target.checked?[...schedule.weekdays,i].sort():schedule.weekdays.filter(day=>day!==i)}})}/>周{name}</label>)}</div></>:<>
   <label>扫描间隔<select aria-label="扫描间隔" value={custom?'custom':String(value.interval_seconds)} onChange={e=>{
    const choice=e.target.value;setCustomInterval(choice==='custom');
    if(choice!=='custom')onChange({...value,interval_seconds:Number(choice)});
   }}>{intervals.map(seconds=><option key={seconds} value={seconds}>{duration(seconds)}</option>)}<option value="custom">自定义秒数</option></select></label>
   {custom&&<label>自定义间隔（秒）<input type="number" required min={30} max={86400} step={1} value={value.interval_seconds||''} onChange={e=>onChange({...value,interval_seconds:Number(e.target.value)})}/></label>}
  </>}</div>
  {marketsFor(market).map(m=><SessionFields key={m} market={m} windows={windowsFor(value,m)} onChange={windows=>onChange({...value,session_windows:{...value.session_windows,[m]:windows}})}/>)}
  <small>{schedule?schedule.timezone===beijingZone?'按北京日期和时刻检查。'+(market==='CN'?'':'美股周五收盘对应北京周六清晨。'):'固定时刻可在时段结束当分钟检查收线。':'按间隔检查，到时段结束时停止。'}</small>
  {skippedTimes.length>0&&<small role="status">{skippedTimes.join('、')} 位于所选检查时段外，届时将跳过。</small>}
  <section className="monitor-validity" aria-label="监控有效期">
   <label>有效期<select value={validity.mode} onChange={e=>{
    const mode=e.target.value;
    onChange({...value,validity:mode==='until'?{mode:'until'}:{mode:mode==='once'?'once':'always'}});
   }}><option value="always">一直有效</option><option value="once">一次性</option><option value="until">指定截止时间</option></select></label>
   {validity.mode==='until'&&<label>截止时间（北京时间）<input type="datetime-local" required step={60} value={beijingInput(validity.expires_at)} onChange={e=>onChange({...value,validity:{mode:'until',expires_at:parseBeijingInput(e.target.value)}})}/></label>}
   {validity.mode==='once'&&<small>首次命中条件后，自动停止盯盘。</small>}
  </section>
  {issue&&<p role="alert">{issue}</p>}
 </div>;
}

export function EditMonitorTiming({value,market,onSave,onClose}:{value:Timing;market:MonitorMarket;onSave:(timing:Timing)=>Promise<void>;onClose:()=>void}){
 const [draft,setDraft]=useState<Timing>(()=>timingForEditor(value,market));
 const [saving,setSaving]=useState(false),[error,setError]=useState('');
 const invalid=timingIssue(draft,market);
 return <form className="monitor-time-editor" onSubmit={async e=>{
  e.preventDefault();if(invalid||saving)return;setSaving(true);setError('');
  try{await onSave(draft);onClose()}catch(reason){setError((reason as Error).message)}finally{setSaving(false)}
 }}><fieldset disabled={saving}><legend>调整执行时间</legend><TimingFields value={draft} onChange={setDraft} market={market}/>
 <div className="scan-actions"><button type="submit" disabled={!!invalid}>保存时间</button><button type="button" onClick={onClose}>取消</button></div>
 {error&&<p role="alert">{error}</p>}</fieldset></form>;
}

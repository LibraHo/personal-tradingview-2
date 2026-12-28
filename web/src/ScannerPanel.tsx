import {useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react';
import {closeOnlyRule} from './stockWatchSignals';
import {ruleText,ruleHint,checkText,periodName,lineName} from './scanRuleModel';
export {ruleText} from './scanRuleModel';
import {createScanner} from './scanPanelModel';
import {catalog,operators,operand,defaultRule,type Operand,type Rule} from './scanner';
import {editor,presetInput} from './scannerEditor';
import {Activity, Bell} from 'lucide-react';
import {TimingFields,timingText,timingForEditor,timingIssue,type Timing} from './MonitorTiming';
import './daily-review.css';
import './scanner.css';
import {NewsConditions} from './NewsWatch';
import {scannerApi} from './scannerClient';
import MonitorTaskList,{TaskDialog} from './MonitorTaskList';
import {monitorStartNotice} from './monitorTaskStatus';
import {PushProfilePicker,usePushProfiles} from './MonitorPushProfiles';
import ScanScopePicker from './ScanScopePicker';
import RunPushAudit from './RunPushAudit';
import {jobStatus,jobPhase} from './scanHistoryModel';
import ScanJobDetails from './ScanJobDetails';
import ScanJobHistory,{JobControls,formatScanTime} from './ScanJobHistory';
type Group={id:string;name:string;symbols:string[]};
const {periods,limits}=editor;
export function OperandEditor({value,onChange,market,label}:{value:Operand;onChange:(v:Operand)=>void;market:'CN'|'US';label:string}){
  return <div className="scan-operand">
    <label>{label}<select aria-label={label} value={value.name} onChange={e=>onChange(operand(e.target.value))}>{editor[market].names.map(key=><option key={key} value={key}>{catalog[key].label}</option>)}</select></label>
    {value.name==='NUMBER'?<label className="scan-threshold">比较数值<input aria-label="比较数值" type="number" value={value.value} onChange={e=>onChange({...value,value:Number(e.target.value)})}/></label>:<label>输出线<select aria-label="指标输出" value={value.line} onChange={e=>onChange({...value,line:e.target.value})}>{catalog[value.name].lines.map(line=><option key={line} value={line}>{lineName(line)}</option>)}</select></label>}
    <details className="scan-operand-extra"><summary>历史取值与参数{value.offset?` · ${value.offset}根前`:''}{value.scale!==undefined&&value.scale!==1?` · ×${value.scale}`:''}</summary>
    {value.name!=='NUMBER'&&<label>取值偏移（0＝当前，非比较阈值）<input aria-label="指标偏移" type="number" min="0" max={limits.offset} value={value.offset??0} onChange={e=>onChange({...value,offset:Number(e.target.value)})}/></label>}
    <label>输出倍数<input aria-label="输出倍数" type="number" step="0.1" value={value.scale??1} onChange={e=>onChange({...value,scale:Number(e.target.value)})}/></label>
    {Object.entries(value.params).map(([key,n])=><label key={key}>{key}<input aria-label={key} type="number" min="1" max={limits.parameter} value={n} onChange={e=>onChange({...value,params:{...value.params,[key]:Number(e.target.value)}})}/></label>)}
    </details>
  </div>;
}
function HistoryEditor({rule:r,onChange}:{rule:Rule;onChange:(r:Rule)=>void}){
 const mode=r.temporal||editor.defaults.temporal;
 const timing=editor.timing.find(([key])=>key===mode);
 return <div className="scan-controls scan-history"><label>条件在几根前结束<input aria-label="条件偏移" type="number" min="0" max={limits.offset} value={r.offset??0} onChange={e=>onChange({...r,offset:Number(e.target.value)})}/></label>
 <label>满足方式<select aria-label="满足方式" value={mode} onChange={e=>onChange({...r,temporal:e.target.value})}>{editor.timing.map(([key,label])=><option key={key} value={key}>{label}</option>)}</select></label>
 {timing?.[2]&&<label>窗口根数<input type="number" min="1" max={limits.window} value={r.window??1} onChange={e=>onChange({...r,window:Number(e.target.value)})}/></label>}
 {timing?.[3]&&<><label>{timing[3]}<input type="number" min="1" max={limits.window} value={r.min_count??1} onChange={e=>onChange({...r,min_count:Number(e.target.value)})}/></label><label>最多（留空不限）<input type="number" min="1" max={limits.window} value={r.max_count??''} onChange={e=>onChange({...r,max_count:e.target.value===''?null:Number(e.target.value)})}/></label></>}
 </div>
}
export default function ScannerPanel({market,groups:inputGroups,savedGroups,onOpen,initialScope,onNotifications,names={}}:{market:'US'|'CN';groups:Group[];savedGroups:string;onOpen:(symbol:string,period:string)=>void;onClose:()=>void;initialScope?:string;onNotifications:(id?:string)=>void;names?:Record<string,string>}){
 const [tab,setTab]=useState<'monitors'|'configure'|'history'>(initialScope?'configure':'monitors');
 const [loaded,setLoaded]=useState(false);
 const marketName=market==='US'?'美股':'沪深 A 股';
 const [panel]=useState(createScanner);
 const groups=useMemo(()=>panel.groups(inputGroups,market),[panel,inputGroups,market]);
 const [rules,setRules]=useState<Rule[]>([defaultRule()]),[join,setJoin]=useState('all'),[selected,setSelected]=useState<string[]>(['1d']);
 const [scope,setScope]=useState(initialScope?'groups':'all'),[chosen,setChosen]=useState<string[]>(initialScope?[initialScope]:[]),[explicit,setExplicit]=useState('');
 const [lookback,setLookback]=useState(1),[previewRequested,setLive]=useState(true),[name,setName]=useState('刚变六红'),[id,setId]=useState('');
 const [plans,setPlans]=useState<any[]>([]),[monitors,setMonitors]=useState<any[]>([]),[job,setJob]=useState<any>(null),[message,setMessage]=useState(''),[busy,setBusy]=useState(false);
 const [historyMonitor,setHistoryMonitor]=useState<{id:string;name:string}|null>(null);
 const [history,setHistory]=useState<any[]>([]);
 const [historyCursor,setHistoryCursor]=useState<string|null>(null),[nextHistoryCursor,setNextHistoryCursor]=useState<string|null>(null);
 const [advanced,setAdvanced]=useState(false),[preset,setPreset]=useState('reach');
 const [preview,setPreview]=useState<{key:string;rows:any[];loading:boolean;error:string}>({key:'',rows:[],loading:true,error:''});
 const [previewQuery,setPreviewQuery]=useState('');
 const [previewAttempt,setPreviewAttempt]=useState(0);
 const resultsRef=useRef<HTMLElement|null>(null);
 useEffect(()=>{if(job?.id)resultsRef.current?.scrollIntoView({behavior:'smooth',block:'start'})},[job?.id]);
 const [monitorLoadError,setMonitorLoadError]=useState(''),[monitorAttempt,reloadMonitors]=useState(0);
 const profiles=usePushProfiles();
 const [newestMonitor,setNewestMonitor]=useState(''),[monitorSuccess,setMonitorSuccess]=useState('');
 const [returnToCreate,setReturnToCreate]=useState(false),[monitorName,setMonitorName]=useState<string|null>(null);
 const [newsWatch,chooseNews]=useState(false);
 const [creating,setCreating]=useState(false),[monitorPlanId,setMonitorPlanId]=useState('');
 // Capture each committed view separately. Returning to the same tab does
 // not revive callbacks from its previous visit.
 const view=useMemo(()=>({ticket:0}),[market,tab,creating,historyCursor,historyMonitor?.id]);
 useLayoutEffect(()=>{
  view.ticket=panel.activate({market,tab,creating,cursor:historyCursor,monitor:historyMonitor?.id});
  return ()=>{view.ticket=0};
 },[panel,view,market,tab,creating,historyCursor,historyMonitor?.id]);
 const here=()=>panel.current('view',view.ticket);
 const [planListState,setPlanListState]=useState<'loading'|'ready'|'error'>('loading'),[planAttempt,reloadPlans]=useState(0);
 const [pushIds,setPushIds]=useState<string[]>([]);
 const [libraryId,setLibraryId]=useState(''),[copyName,setCopyName]=useState<string|null>(null);
 const [eventMode,setEventMode]=useState('on_enter');
 const [timing,setTiming]=useState<Timing>(()=>timingForEditor({interval_seconds:120,schedule:null},market)),[follow,setFollow]=useState(true),[backfill,setBackfill]=useState(false);
 useEffect(()=>{
  if(!creating||tab!=='monitors')return;
  const controller=new AbortController();
  const {path,ticket}=panel.read('configure');
  setPlanListState('loading');
  scannerApi(path,'GET',undefined,controller.signal).then(result=>{
   if(!controller.signal.aborted&&panel.current('plans',ticket)){setPlans(result.items);setPlanListState('ready')}
  }).catch(()=>{if(!controller.signal.aborted&&panel.current('plans',ticket))setPlanListState('error')});
  return ()=>controller.abort();
 },[creating,tab,planAttempt]);
 const listRequest=()=>panel.read(tab,{market,monitor:historyMonitor?.id,cursor:historyCursor});
 const refresh=async(signal?:AbortSignal,request=listRequest())=>{
  const {path,channel,ticket}=request;
  const current=()=>!signal?.aborted&&panel.current(channel,ticket);
  try{
   const result=await scannerApi(path,'GET',undefined,signal);
   if(!current())return;
   if(channel==='plans')setPlans(result.items);
   if(channel==='monitors'){setMonitors(result.items);setMonitorLoadError('')}
   if(channel==='history'){setHistory(result.items);setNextHistoryCursor(result.next_cursor||null)}
   setLoaded(true);
  }catch(e){
   if(!current())return;
   if(channel==='monitors')setMonitorLoadError((e as Error).message);
   throw e;
  }
 };
 const action=async(fn:()=>Promise<void>)=>{
  if(!panel.begin())return;
  setBusy(true);
  try{await fn()}catch(e){if(here())setMessage(String(e instanceof Error?e.message:e))}
  finally{panel.end();setBusy(false)}
 };
 useEffect(()=>{
  const controller=new AbortController();
  let timer:number;
  setLoaded(false);setMonitorLoadError('');
  async function poll(){
   const request=listRequest();
   try{await refresh(controller.signal,request)}
   catch(e){if(!controller.signal.aborted&&tab!=='monitors')setMessage((e as Error).message)}
   finally{if(!controller.signal.aborted&&request.delay)timer=window.setTimeout(poll,request.delay)}
  }
  void poll();
  return()=>{controller.abort();clearTimeout(timer)};
 },[tab,historyCursor,historyMonitor,market,monitorAttempt]);
 const {rows,pollMs,empty,retry}=useMemo(()=>panel.job(job,market),[panel,job,market]);
 function showJob(value:any){
  panel.next('open');panel.next('detail');
  setJob(value);
 }
 useEffect(()=>{
  if(tab!=='history'||!job?.id||!pollMs)return;
  const controller=new AbortController();
  let timer:number;
  async function poll(){
   const {path,ticket}=panel.read('detail',{id:job.id});
   const current=()=>!controller.signal.aborted&&panel.current('detail',ticket);
   try{const result=await scannerApi(path,'GET',undefined,controller.signal);if(current())setJob(result)}
   catch(e){if(current())setMessage((e as Error).message)}
   finally{if(!controller.signal.aborted)timer=window.setTimeout(poll,pollMs)}
  }
  timer=window.setTimeout(poll,pollMs);
  return()=>{controller.abort();clearTimeout(timer)};
 },[tab,job?.id,job?.status,pollMs,panel]);
 const controlJob=(ident:string,operation:'pause'|'resume'|'cancel'|'retry')=>void action(async()=>{
  const request=panel.jobAction(ident,operation,job?.id);
  const changed=await scannerApi(request.path,'POST');
  if(!here())return;
  if(request.show)showJob(changed);
  if(operation!=='retry')setMessage(panel.job({status:changed.status},market).message);
  await refresh();
 });
 async function startScan(force=false){
  const saved=matchesSaved?activePlan!:await save();
  const request=panel.run(saved,force,groups);
  const submitted=await scannerApi(request.path,'POST',request.body);
  const notice=panel.submitted(submitted);
  if(!here())return;
  setMessage(notice);
  setHistoryMonitor(null);setHistoryCursor(null);showJob(submitted);setTab('history');
 }

 const selection=useMemo(()=>panel.selection({market,scope,chosen,explicit,groups}),[panel,market,scope,chosen,explicit,groups]);
 const closeOnly=rules.some(closeOnlyRule);
 const live=previewRequested&&!closeOnly;
 const draft=useMemo(()=>({name,rules,join,periods:selected,lookback,live,scope:selection.target}),[name,rules,join,selected,lookback,live,selection]);
 async function save(copy=false){
  const request=panel.save(id,draft.name,copy,copyName);
  const saved=await scannerApi(request.path,request.method,{...draft,name:request.name});
  if(!here())return saved;
  const receipt=panel.saved(saved,plans);
  setName(saved.name);setRules(saved.rules);setCopyName(null);
  setId(saved.id);setLibraryId(saved.id);
  setPlans(old=>{
   const i=old===plans?receipt.index:old.findIndex(p=>p.id===saved.id);
   if(i===null||i<0)return [saved,...old];
   const updated=[...old];updated[i]=saved;return updated;
  });
  setMessage(receipt.message);return saved;
 }

 function load(p:any){
  setCopyName(null);
  const loaded=panel.editor(p,market);
  setLibraryId(p.id);setPreset('custom');setId(loaded.id);setName(p.name);setRules(p.rules);setJoin(p.join);
  setSelected(p.periods);setLookback(p.lookback);setLive(loaded.live);
  setScope(loaded.scope);setChosen(loaded.chosen);setExplicit(loaded.explicit);setMessage(loaded.message);
 }
 const scopeKey=JSON.stringify(selection.target);
 const previewKey=JSON.stringify([scopeKey,selection.grouped?savedGroups:'',previewAttempt]);
 useEffect(()=>{
  if(tab!=='configure')return;
  const controller=new AbortController(),target=JSON.parse(scopeKey);
  const empty=selection.empty;
  setPreview({key:previewKey,rows:[],loading:!empty,error:''});
  if(empty)return()=>controller.abort();
  const timer=window.setTimeout(()=>{scannerApi('scope-preview','POST',target,controller.signal).then(v=>{if(!controller.signal.aborted)setPreview({key:previewKey,rows:v.rows,loading:false,error:''})}).catch(e=>{if(!controller.signal.aborted)setPreview({key:previewKey,rows:[],loading:false,error:e.message})})},250);
  return()=>{controller.abort();clearTimeout(timer)};
 },[tab,scopeKey,previewKey]);
 const {waiting:waitingForScope,canSave:planReady}=panel.ready(selection.ready,rules.length,selected.length,preview,previewKey);
 const previewRows=useMemo(()=>panel.preview(preview.rows,previewQuery,names),[panel,preview.rows,previewQuery,names]);
 const currentMonitors=useMemo(()=>panel.tasks(monitors,market),[panel,monitors,market]);
 function template(kind:string){
   const result=panel.preset(presetInput(kind));
   setPreset(kind);setJoin('all');setRules(result.rules);setName(result.name);
   if(result.period){setSelected([result.period]);setLookback(1)}
   setMessage('已填入条件，保存后生效。');
 }
 const {visiblePlans,activePlan,matchesSaved,monitorPlans,monitorPlan}=useMemo(
  ()=>panel.library(plans,market,id,monitorPlanId,draft),[panel,plans,market,id,monitorPlanId,draft]);
 const monitorScope=monitorPlan?.scope;
 function openCreate(){
  chooseNews(false);
  setMonitorSuccess('');setCreating(true);setReturnToCreate(false);setMonitorName(null);setMonitorPlanId(id);
  setPushIds([]);setTiming(timingForEditor({interval_seconds:120,schedule:null},market));setEventMode('on_enter');
  setFollow(true);setBackfill(false);setMessage('');
 }
 function newMonitorPlan(){
  setCreating(false);setTab('configure');setReturnToCreate(true);setMessage('');
  setId('');setLibraryId('');setCopyName(null);setPreset('reach');setRules([defaultRule()]);setJoin('all');
  setSelected(['1d']);setLookback(1);setLive(true);setName('新监控条件');setScope('all');setChosen([]);setExplicit('');
 }
 function continueMonitor(savedId:string){
  setMonitorPlanId(savedId);setMonitorName(null);setReturnToCreate(false);setTab('monitors');setCreating(true);setMessage('');
 }
 async function createMonitor(){
  if(newsWatch&&market==='CN'){
   const created=await scannerApi('news-watch','POST',{});
   if(!here())return;
   panel.next('monitors');
   setMonitors(list=>[created,...list.filter(item=>item.id!==created.id)]);setNewestMonitor(created.id);
   setCreating(false);setMessage('');setMonitorSuccess('已启用「重要新闻与计划风险」。仅站内通知，可在详情中设置推送。');
   await refresh();return;
  }
  const config=panel.monitor({id:monitorPlan?.id,name:monitorName??monitorPlan?.name,timing,
   issue:timingIssue(timing,market),follow,backfill,eventMode,pushIds});
  if(!config)return;
  const created=await scannerApi('monitors','POST',config);
  panel.created();
  if(!here())return;
  panel.next('monitors');
  setMonitors(list=>[created,...list.filter(item=>item.id!==created.id)]);setNewestMonitor(created.id);
  setCreating(false);setMessage('');setMonitorSuccess('已新增并启用监控「'+config.name+'」。'+monitorStartNotice(created));await refresh();
 }
 async function openJob(ident:string){
  if(panel.busy()||!here())return;
  const {ticket,path}=panel.read('open',{id:ident});
  try{
   const loadedJob=await scannerApi(path);
   if(!here())return;
   const edit=panel.resolveJob(ticket,loadedJob.monitor_id);
   if(!edit)return;
   if(edit.clear){setHistoryMonitor(null);setHistoryCursor(null)}
   setJob(loadedJob);setTab('history');
  }catch(e){
   if(here()&&panel.current('open',ticket))setMessage((e as Error).message);
  }
 }
 return <section className="daily-review monitor-workspace" aria-label="行情监控">
 <div className="review-page-header"><div className="review-page-title"><span className="review-title-icon"><Activity size={23}/></span><div><h1>行情监控</h1><p>{marketName} · 个股盯盘与分组定时任务</p></div></div><button type="button" onClick={()=>onNotifications()}><Bell size={15}/>推送设置</button></div>
 <nav className="review-tabs" aria-label="监控内容">{([['monitors','后台监控'],['configure','条件扫描'],['history','扫描记录']] as const).map(([key,label])=><button key={key} type="button" aria-pressed={tab===key} onClick={()=>{setMessage('');setMonitorSuccess('');setTab(key);setCreating(false);setReturnToCreate(false)}}>{label}</button>)}</nav>
 {tab==='monitors'&&monitorSuccess&&!creating&&!message&&<p role="status" className="review-success">{monitorSuccess}</p>}
 {message&&!creating&&<p role="status" className="review-note">{message}</p>}
 {tab==='configure'&&<section className="scanner-panel scan-simple" aria-label="条件扫描"><header><h2>条件扫描</h2></header>
 <fieldset disabled={busy}>
 <section className="scan-plan-library" aria-label="扫描方案">
  <div className="scan-plan-line"><label>已保存方案<select aria-label="已保存方案" value={libraryId} onChange={e=>setLibraryId(e.target.value)}>
   <option value="">选择方案</option>{visiblePlans.map(p=><option key={p.id} value={p.id}>{p.name} · v{p.version}{!p.scope?.market?'（旧方案）':''}</option>)}
  </select></label><button type="button" disabled={!libraryId} onClick={()=>{const p=visiblePlans.find(p=>p.id===libraryId);if(p)load(p)}}>载入方案</button><button type="button" onClick={()=>{
    setId('');setLibraryId('');setCopyName(null);setPreset('reach');setRules([defaultRule()]);setJoin('all');
    setSelected(['1d']);setLookback(1);setLive(true);setName('新扫描方案');setScope('all');setChosen([]);setExplicit('');setMessage('');
   }}>新建方案</button></div>
  <div className="scan-plan-line"><label>方案名称<input maxLength={100} value={name} onChange={e=>setName(e.target.value)}/></label>
   {returnToCreate?<><button type="button" className="mt-add" disabled={!name.trim()||!planReady} onClick={()=>void action(async()=>{const saved=matchesSaved?activePlan!:await save();if(here())continueMonitor(saved.id)})}>保存条件并返回新增监控</button><button type="button" onClick={()=>continueMonitor('')}>取消并返回</button></>:<button type="button" disabled={!name.trim()||!planReady||matchesSaved} onClick={()=>void action(async()=>{await save()})}>{id?'保存修改':'保存方案'}</button>}
   {id&&<button type="button" disabled={!name.trim()||!planReady} onClick={()=>setCopyName((name.slice(0,96)+' 副本').trim())}>另存为新方案</button>}
  </div>
  {copyName!==null&&<div className="scan-plan-line"><label>新方案名称<input maxLength={100} value={copyName} onChange={e=>setCopyName(e.target.value)}/></label>
   <button type="button" disabled={!copyName.trim()||!planReady} onClick={()=>void action(async()=>{await save(true)})}>保存副本</button><button type="button" onClick={()=>setCopyName(null)}>取消</button></div>}
  <small>{activePlan?'当前方案 · '+activePlan.name+' · v'+activePlan.version+(matchesSaved?'':' · 有未保存修改'):'当前草稿 · 尚未保存'}</small>
  {activePlan&&<details><summary>外部触发与方案管理</summary><p>外部服务使用具有管理权限的 Bearer 凭证，向此接口发起一次扫描。</p><code>POST /api/v1/plans/{id}/run</code>
   <button type="button" onClick={()=>{if(window.confirm('删除「'+activePlan.name+'」？'))void action(async()=>{await scannerApi('plans/'+id,'DELETE');if(!here())return;setId('');setLibraryId('');setMessage('已删除方案，当前条件保留为草稿。');await refresh()})}}>删除方案</button></details>}
 </section>
 <div className="scan-market-switch" aria-label="当前扫描市场"><strong>{marketName}</strong><span>跟随左侧市场 · 仅扫描{marketName}标的</span></div>
 <ScanScopePicker key={market} panel={panel} market={market} groups={groups} scope={scope} setScope={setScope} chosen={chosen} setChosen={setChosen} explicit={explicit} setExplicit={setExplicit}/>
 <div className="scan-scope-preview" aria-live="polite">{waitingForScope?<p>正在读取实际扫描名单…</p>:preview.error?<><p role="alert">{preview.error}</p><button type="button" onClick={()=>setPreviewAttempt(n=>n+1)}>重试读取名单</button></>:!preview.rows.length?<p>请先选择含标的的分组、板块，或输入标的代码。</p>:<details><summary>将扫描 <strong>{preview.rows.length}</strong> 个{marketName}标的 · 查看名单</summary><input aria-label="搜索扫描名单" placeholder="搜索名称或代码" value={previewQuery} onChange={e=>setPreviewQuery(e.target.value)}/><div className="scan-preview-list">{previewRows.map(r=><div key={r.symbol}><span>{r.name}</span><small>{r.symbol} · {r.groups}</small></div>)}</div></details>}</div>
 <div className="scan-basics scan-condition-basics">
 <label><span>想找什么</span><select aria-label="常用条件" value={preset} onChange={e=>{if(e.target.value==='custom'){setPreset('custom');setAdvanced(true)}else template(e.target.value)}}>{editor[market].presets.map(([key,label])=><option key={key} value={key}>{label}</option>)}</select></label>
 <label><span>看哪个周期</span><select aria-label="扫描周期" value={selected.length===1?selected[0]:'multi'} onChange={e=>{if(e.target.value==='multi')setAdvanced(true);else setSelected([e.target.value])}}>{periods.map(p=><option key={p} value={p}>{periodName(p)}</option>)}<option value="multi">选择多个周期…</option></select></label></div>
 <div className="scan-summary"><strong>当前条件{rules.length>1?` · ${join==='all'?'全部满足':'任一满足'}`:''}</strong><ul>{rules.map((r,i)=><li key={i}>{r.name&&<strong>{r.name}： </strong>}{ruleText(r)}<small>{ruleHint(r)}</small></li>)}</ul><small>{selected.map(periodName).join('、')||'尚未选择周期'} · {live?'盘中预览':'收盘确认'} · {lookback===1?'只看最新一根':`最近 ${lookback} 根内命中`}</small></div>
 <details className="scan-fold scan-custom" open={advanced} onToggle={e=>setAdvanced(e.currentTarget.open)}><summary>编辑条件与更多设置 <span>指标、参数、历史组合、多周期</span></summary><div onChange={()=>setPreset('custom')}>
 <p>每个条件都能改。日线的一根代表一个交易日；“刚达到”看变化，“等于”可持续满足。</p>
 <div className="scan-controls"><label>条件组合<select value={join} onChange={e=>setJoin(e.target.value)}><option value="all">全部满足</option><option value="any">任一满足</option></select></label><label>最近几根内命中<input type="number" min="1" max={limits.lookback} value={lookback} onChange={e=>setLookback(Number(e.target.value))}/></label><label><input type="checkbox" checked={live} disabled={closeOnly} onChange={e=>setLive(e.target.checked)}/>包含盘中预览</label></div>
 <div className="scan-periods">{periods.map(p=><label key={p}><input type="checkbox" checked={selected.includes(p)} onChange={e=>setSelected(v=>e.target.checked?[...v,p]:v.filter(x=>x!==p))}/>{periodName(p)}</label>)}</div>
 {rules.map((r,i)=><div className="scan-rule" key={i}>
  <label className="scan-rule-name">条件 {i+1} 名称<input aria-label="条件名称" maxLength={100} placeholder="例如：绿灯刚降到三以下" value={r.name||''} onChange={e=>setRules(v=>v.map((x,j)=>j===i?{...x,name:e.target.value}:x))}/></label>
  <div className="scan-rule-settings">
   <label>条件周期<select aria-label="条件周期" value={r.period||''} onChange={e=>setRules(v=>v.map((x,j)=>j===i?{...x,period:e.target.value||undefined}:x))}><option value="">跟随决策周期</option>{periods.map(p=><option key={p} value={p}>{periodName(p)}</option>)}</select></label>
   <label>比较方式<select aria-label="比较方式" value={r.op} onChange={e=>setRules(v=>v.map((x,j)=>j===i?{...x,op:e.target.value}:x))}>{Object.entries(operators).map(([op,label])=><option key={op} value={op}>{label}</option>)}</select></label>
  </div>
  <div className="scan-rule-operands">
   <OperandEditor label="左侧指标" market={market} value={r.left} onChange={left=>setRules(v=>v.map((x,j)=>j===i?{...x,left}:x))}/>
   <OperandEditor label="比较目标" market={market} value={r.right} onChange={right=>setRules(v=>v.map((x,j)=>j===i?{...x,right}:x))}/>
  </div>
  <p className="scan-rule-hint">{ruleHint(r)}</p>
  <HistoryEditor rule={r} onChange={rule=>setRules(v=>v.map((x,j)=>j===i?rule:x))}/>
  <div className="scan-rule-actions"><button disabled={rules.length>=limits.rules} onClick={()=>setRules(v=>[...v,structuredClone(r)])}>复制条件</button><button onClick={()=>setRules(v=>v.filter((_,j)=>j!==i))}>删除</button></div>
 </div>)}
 <button disabled={rules.length>=limits.rules} onClick={()=>{setPreset('custom');setRules(v=>[...v,defaultRule()])}}>添加条件</button></div></details>
 <div className="scan-start"><button className="scan-primary" disabled={!planReady} onClick={()=>void action(()=>startScan())}>{matchesSaved?'开始扫描':'保存并扫描一次'}</button><button disabled={!planReady||!matchesSaved||busy} onClick={()=>void action(()=>startScan(true))}>重新扫描</button><span>{waitingForScope?'正在核对扫描名单…':!selection.ready?'请先确认上方的扫描名单。':!rules.length?'请添加至少一个条件。':!selected.length?'请至少选择一个周期。':'由 NAS 执行，关掉页面也能继续。'}</span></div>
 </fieldset></section>}
 {tab==='history'&&<section className="scanner-panel scan-simple" aria-label="扫描记录面板">
 {historyMonitor&&<div className="scan-job-actions"><strong>{historyMonitor.name}</strong><button onClick={()=>{setHistoryMonitor(null);setHistoryCursor(null);showJob(null)}}>查看全部扫描</button></div>}
 {loaded?<ScanJobHistory jobs={history} selectedId={job?.id} busy={busy} hasMore={!!nextHistoryCursor} isOlder={!!historyCursor} onOlder={()=>setHistoryCursor(nextHistoryCursor)} onLatest={()=>setHistoryCursor(null)} onSelect={openJob} onControl={controlJob}/>:<p>正在读取扫描记录…</p>}
 {job&&<section ref={resultsRef} className="scan-results" aria-label="扫描命中结果">
  <header><div><h3>{marketName} · 命中 {rows.length} 个</h3><p>{job.plan?.name} · {jobStatus(job.status)} · {job.total?'已检查 '+job.done+' / '+job.total:'尚未读取名单'}{job.failures?.length?' · '+job.failures.length+' 个暂无法判断':''}</p></div><JobControls job={job} busy={busy} onControl={controlJob}/></header>
  <div className="scan-job-progress">
   <div><strong>{job.queue_position?'排队第 '+job.queue_position+' 位':jobPhase(job.phase)||jobStatus(job.status)}</strong><span>{job.current_symbol} {job.current_period?periodName(job.current_period):''}</span><span>{job.progress_percent!=null?job.progress_percent+'%':''}</span></div>
   <progress aria-label="扫描进度" value={job.done||0} max={job.total||1}/>
   <dl><div><dt>创建</dt><dd>{formatScanTime(job.created)}</dd></div><div><dt>开始</dt><dd>{formatScanTime(job.started)}</dd></div><div><dt>完成</dt><dd>{formatScanTime(job.finished)}</dd></div><div><dt>扫描模式</dt><dd>{job.plan?.live?'包含未收线 K 线':'仅收线 K 线'}</dd></div></dl>
   <small className="scan-job-id">任务 {job.id} · {job.source==='monitor'||job.monitor_id?'定时监控':job.source==='browser'?'页面提交':job.source==='api'?'API 提交':'历史任务'}</small>
   {!!job.controls?.length&&<details><summary>任务操作记录</summary>{job.controls.map((entry:any,index:number)=><p key={index}>{entry.action==='pause'?'暂停':entry.action==='resume'?'继续':'取消'} · {formatScanTime(entry.time)}</p>)}</details>}
  </div>
  {job.monitor_id&&<RunPushAudit job={job}/>}
  <ScanJobDetails key={job.id} job={job}/>
  {rows.length>0?<div className="scan-table"><table className="market-table"><thead><tr><th>名称 / 代码</th><th>周期 / 所属分组</th><th>触发时间（北京）</th><th>命中条件</th></tr></thead><tbody>{rows.map((r:any)=><tr key={r.symbol+r.period}><td><button onClick={()=>onOpen(r.symbol,r.period)}>{names[r.symbol]||r.name||r.symbol}</button><small>{r.symbol}</small></td><td>{periodName(r.period)}<small>{r.groups?.join('、')}</small></td><td>{formatScanTime(r.time)}<small>{r.confirmed?'收盘确认':'盘中预览'}</small></td><td>{(r.checks||[]).map((c:any,i:number)=><div className="scan-check" key={i}>{checkText(c,job.plan?.rules?.[i],i)}</div>)}</td></tr>)}</tbody></table></div>:<div className="scan-result-empty">{empty}</div>}
  {job.error&&<p role="alert">{job.error}</p>}
  {job.failures?.length>0&&<details className="scan-failures"><summary>{job.failures.length} 项未能判断 · 查看失败原因</summary>{job.failures.map((r:any)=><p key={r.symbol+r.period}>{r.symbol} · {periodName(r.period)}{r.detected_at?' · '+formatScanTime(r.detected_at):''}：{r.error}</p>)}</details>}
  {job.retry_of&&<p>重试来源任务：{job.retry_of}</p>}
  {retry&&<button disabled={busy} onClick={()=>controlJob(job.id,'retry')}>按当前行情重试未完成项</button>}
 </section>}
 </section>}
 {tab==='monitors'&&<>
  <MonitorTaskList key={market+newestMonitor} newestId={newestMonitor} tasks={currentMonitors} loaded={loaded} loadError={monitorLoadError} onRetry={()=>reloadMonitors(n=>n+1)}
   onAdd={openCreate} onRefresh={async()=>{if(here())await refresh()}} onMessage={text=>{if(here()){setMessage('');setMonitorSuccess(text)}}} onJob={openJob} onHistory={(id,name)=>{setHistoryMonitor({id,name});setHistoryCursor(null);showJob(null);setMessage('');setTab('history')}} groups={groups} names={names}
   taskMarket={panel.market} formatRule={ruleText} periodName={periodName} profiles={profiles}/>
  {creating&&<TaskDialog title="新增监控" busy={busy} onClose={()=>{setCreating(false);setMessage('')}}><form className="monitor-create" onSubmit={e=>{e.preventDefault();void action(createMonitor)}}>
  <fieldset disabled={busy}><legend className="mt-sr-only">监控设置</legend>
   {market==='CN'&&<div className="mt-source" role="group" aria-label="监控类型">
    <button type="button" aria-pressed={!newsWatch} onClick={()=>{chooseNews(false);setMessage('')}}>行情条件</button>
    <button type="button" aria-pressed={newsWatch} onClick={()=>{chooseNews(true);setMessage('')}}>重要新闻与计划风险</button>
   </div>}
   {newsWatch&&market==='CN'?<>
    <NewsConditions/>
    {currentMonitors.some((m:any)=>m.news_trigger)?<p role="status">已有此任务，请返回监控列表搜索「重要新闻」管理。</p>:<p>默认仅站内通知。不会开启自动采集、调用 AI 或执行交易。</p>}
    {message&&<p role="alert" className="review-error">{message}</p>}
    <div className="mt-dialog-actions"><button type="button" onClick={()=>{setCreating(false);setMessage('')}}>取消</button>
     <button className="mt-add" type="submit" disabled={!loaded||currentMonitors.some((m:any)=>m.news_trigger)}>创建并启用</button></div>
   </>:<>
   <div className="mt-create-section"><h3>监控条件</h3><button type="button" onClick={newMonitorPlan}>新建条件</button></div>
   {planListState==='loading'?<p role="status">正在读取条件方案…</p>:planListState==='error'?<p role="alert">读取条件方案失败 <button type="button" onClick={()=>reloadPlans(n=>n+1)}>重试</button></p>:
    !monitorPlans.length?<p>当前市场还没有已保存的条件。点击「新建条件」，保存后继续设置监控。</p>:
    <label>已保存条件<select required aria-label="定时任务条件方案" value={monitorPlan?.id||''} onChange={e=>{setMonitorPlanId(e.target.value);setMonitorName(null)}}>
     {monitorPlans.map(p=><option key={p.id} value={p.id}>{p.name} · v{p.version}</option>)}</select></label>}
   {monitorPlan&&planListState==='ready'&&<>
    <label>任务名称<input required maxLength={100} value={monitorName??monitorPlan.name} onChange={e=>setMonitorName(e.target.value)}/></label>
    <div className="monitor-plan-preview"><strong>{monitorPlan.periods.map(periodName).join('、')} · {monitorPlan.live?'含盘中预览':'收盘确认'}</strong>
     <p>范围 · {monitorScope.symbols?.join('、')||monitorScope.groups?.map((gid:string)=>groups.find(g=>g.id===gid)?.name||gid).join('、')||(monitorScope.kind==='favorites'?'雷达收藏':'全部自选')}</p>
     <ul>{monitorPlan.rules.map((rule:Rule,i:number)=><li key={i}>{ruleText(rule)}</li>)}</ul>
    </div>
    <h3>检查时间</h3>
    <TimingFields value={timing} onChange={setTiming} market={market}/>
    <p className="schedule-summary" role="status">{timingText(timing,market)} · {eventMode==="on_enter"?"进入条件时提醒一次":"每根命中 K 线提醒"}</p>
    <PushProfilePicker profiles={profiles} ids={pushIds} onChange={setPushIds}/>
    {pushIds.length>0&&<small>启用时会发送一条开始通知，之后按监控条件推送。</small>}
    <details><summary>触发与检查范围</summary><label>重复提醒<select value={eventMode} onChange={e=>setEventMode(e.target.value)}><option value="on_enter">进入条件时一次</option><option value="each_bar">每根命中 K 线一次</option></select></label>
     <label><input type="checkbox" checked={follow} onChange={e=>setFollow(e.target.checked)}/>跟随关注列表变更</label>
     <label><input type="checkbox" checked={backfill} onChange={e=>setBackfill(e.target.checked)}/>回填最近 50 根历史事件</label>
    </details>
   </>}
   {message&&<p role="alert" className="review-error">{message}</p>}
   <div className="mt-dialog-actions"><button type="button" onClick={()=>{setCreating(false);setMessage('')}}>取消</button><button className="mt-add" type="submit" disabled={planListState!=='ready'||!monitorPlan||!(monitorName??monitorPlan.name).trim()||!!timingIssue(timing,market)}>创建并启用</button></div>
   </>}
  </fieldset>
 </form></TaskDialog>}
 </>}
 </section>;
}

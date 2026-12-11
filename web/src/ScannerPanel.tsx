import {useEffect,useRef,useState} from 'react';
import {catalog,operators,operand,defaultRule,type Operand,type Rule} from './scanner';
import {tdxCatalog} from './tdxIndicators';
import {Activity, Bell} from 'lucide-react';
import {TimingFields,timingForEditor,timingIssue,type Timing} from './MonitorTiming';
import './daily-review.css';
import './scanner.css';
import {scannerApi} from './scannerClient';
import MonitorTaskList,{TaskDialog} from './MonitorTaskList';
import {monitorStartNotice} from './monitorTaskStatus';
import {PushProfilePicker,usePushProfiles} from './MonitorPushProfiles';
import ScanScopePicker from './ScanScopePicker';
import RunPushAudit from './RunPushAudit';
import ScanJobDetails from './ScanJobDetails';
import ScanJobHistory,{JobControls,jobStatusLabels,jobPhaseLabels,formatScanTime} from './ScanJobHistory';
type Group={id:string;name:string;symbols:string[]};
const periods=['1m','5m','15m','30m','60m','120m','240m','1d','1w','1mo'];
const labels:Record<string,string>={main:'数值',REDS:'红灯数',GREENS:'绿灯数',close:'收盘价',open:'开盘价',high:'最高价',low:'最低价',volume:'成交量',average:'平均成交量',macd:'DIF',signal:'DEA',hist:'柱值',upper:'上轨',mid:'中轨',lower:'下轨'};
const periodName=(p:string)=>({'1d':'日线','1w':'周线','1mo':'月线'}[p]||p.replace('m',' 分钟'));
function operandText(o:Operand){
 const base=o.name==='NUMBER'?String(o.value):`${catalog[o.name]?.label.split(' · ')[0]||o.name} · ${labels[o.line]||o.line}`;
 return `${o.offset?`${o.offset}根前的 `:''}${base}${o.scale&&o.scale!==1?` × ${o.scale}`:''}`;
}
export function ruleText(r:Rule){
 const mode=r.temporal||'current';
 const timing=r.offset===1?'上一根':r.offset?`${r.offset}根前`:'当前';
 const range=r.max_count===r.min_count?`恰好 ${r.min_count}`:r.max_count?`${r.min_count??1}–${r.max_count}`:`至少 ${r.min_count??1}`;
 const history=mode==='streak'?(r.max_count?`，连续第 ${r.max_count===r.min_count?r.min_count:range} 根`:`，已连续至少 ${r.min_count??1} 根`):mode==='all'?`，最近 ${r.window??1} 根每根满足`:mode==='any'?`，最近 ${r.window??1} 根至少一次`:mode==='count'?`，最近 ${r.window??1} 根满足 ${range} 次`:'';
 const simpleRed=r.left.name==='SIXPULSE'&&r.left.line==='REDS'&&!r.left.offset&&(r.left.scale??1)===1&&r.right.name==='NUMBER'&&r.right.value===6&&(r.right.scale??1)===1&&!r.right.offset&&['eq','reach'].includes(r.op);
 const condition=simpleRed?(r.op==='reach'?'刚变六红':'六红'):`${operandText(r.left)} ${operators[r.op]||r.op} ${operandText(r.right)}`;
 return `${r.period?periodName(r.period)+' · ':''}${timing}：${condition}${history}`;
}
function availableInMarket(name:string,market:'CN'|'US'){
 return !tdxCatalog[name]?.market||tdxCatalog[name].market===market;
}
export function OperandEditor({value,onChange,market,label}:{value:Operand;onChange:(v:Operand)=>void;market:'CN'|'US';label:string}){
  return <div className="scan-operand">
    <label>{label}<select aria-label={label} value={value.name} onChange={e=>onChange(operand(e.target.value))}>{Object.entries(catalog).filter(([key])=>availableInMarket(key,market)).map(([key,item])=><option key={key} value={key}>{item.label}</option>)}</select></label>
    {value.name==='NUMBER'?<label className="scan-threshold">比较数值<input aria-label="比较数值" type="number" value={value.value} onChange={e=>onChange({...value,value:Number(e.target.value)})}/></label>:<label>输出线<select aria-label="指标输出" value={value.line} onChange={e=>onChange({...value,line:e.target.value})}>{catalog[value.name].lines.map(line=><option key={line} value={line}>{labels[line]||line}</option>)}</select></label>}
    <details className="scan-operand-extra"><summary>历史取值与参数{value.offset?` · ${value.offset}根前`:''}{value.scale!==undefined&&value.scale!==1?` · ×${value.scale}`:''}</summary>
    {value.name!=='NUMBER'&&<label>取值偏移（0＝当前，非比较阈值）<input aria-label="指标偏移" type="number" min="0" max="250" value={value.offset??0} onChange={e=>onChange({...value,offset:Number(e.target.value)})}/></label>}
    <label>输出倍数<input aria-label="输出倍数" type="number" step="0.1" value={value.scale??1} onChange={e=>onChange({...value,scale:Number(e.target.value)})}/></label>
    {Object.entries(value.params).map(([key,n])=><label key={key}>{key}<input aria-label={key} type="number" min="1" max="500" value={n} onChange={e=>onChange({...value,params:{...value.params,[key]:Number(e.target.value)}})}/></label>)}
    </details>
  </div>;
}
function ruleHint(r:Rule){
 const hints:Record<string,string>={rise_eq:'前一根 < 阈值，本根 = 阈值；阈值为 3 时，仅从下方升到 3，2→4 不算。',fall_eq:'前一根 > 阈值，本根 = 阈值；阈值为 3 时，仅从上方降到 3，4→2 不算。',cross_above:'前一根 ≤ 阈值，本根 > 阈值；2→3 不算超过 3，3→4 才算。',cross_below:'前一根 ≥ 阈值，本根 < 阈值；4→3 不算小于 3，3→2 才算。',reach:'前一根 < 阈值，本根 ≥ 阈值；阈值为 3 时，2→3、2→4 都算。',fall:'前一根 > 阈值，本根 ≤ 阈值；阈值为 3 时，4→3、4→2 都算。',enter_eq:'前一根 ≠ 阈值，本根 = 阈值；阈值为 3 时，2→3、4→3 算，3→3 不算。',eq:'只判断相等，可持续满足，不要求刚发生变化。',lt:'只判断当前小于，可持续满足，不要求刚发生变化。',lte:'只判断当前小于等于，可持续满足，不要求刚发生变化。',gt:'只判断当前大于，可持续满足，不要求刚发生变化。',gte:'只判断当前大于等于，可持续满足，不要求刚发生变化。'};
 const six=r.left.name==='SIXPULSE'&&['REDS','GREENS'].includes(r.left.line)&&!r.left.offset&&(r.left.scale??1)===1&&r.right.name==='NUMBER'&&(r.right.scale??1)===1;
 const allowed=six&&['lt','lte','eq','gt','gte'].includes(r.op)?Array.from({length:7},(_,v)=>v).filter(v=>({lt:v<r.right.value,lte:v<=r.right.value,eq:v===r.right.value,gt:v>r.right.value,gte:v>=r.right.value}[r.op])):null;
 return (hints[r.op]||'')+(allowed?` 当前允许的${labels[r.left.line]}：${allowed.length?allowed.join('、'):'无'}。`:'');
}
function checkText(c:any,r:Rule|undefined,i:number){
 const n=(v:any)=>typeof v==='number'?String(Number(v.toFixed(3))):'—';
 if(!r)return `${i+1}: ${n(c.left)} / ${n(c.right)}`;
 const symbols:Record<string,string>={gt:'>',gte:'≥',lt:'<',lte:'≤',eq:'=',cross_above:'>',cross_below:'<',reach:'≥',fall:'≤',enter_eq:'=',rise_eq:'=',fall_eq:'='};
 const change=['cross_above','cross_below','reach','fall','enter_eq','rise_eq','fall_eq'].includes(r.op);
 return `${r.name||'条件 '+(i+1)}：${operandText(r.left)} ${n(c.left)} ${symbols[r.op]||r.op} ${r.right.name==='NUMBER'?'':operandText(r.right)+' '}${n(c.right)}${change?`；前一根 ${n(c.previous_left)}（比较值 ${n(c.previous_right)}）`:''}；${c.ok?'满足':'不满足'}${c.left_time?`；取值 ${formatScanTime(c.left_time)}`:''}${c.streak!==undefined?`；连续${c.streak_exact?'':'至少'}${c.streak}根`:''}${c.count!==undefined?`；${c.window}根中${c.count}次`:''}`;
}
function HistoryEditor({rule:r,onChange}:{rule:Rule;onChange:(r:Rule)=>void}){
 const mode=r.temporal||'current';
 return <div className="scan-controls scan-history"><label>条件在几根前结束<input aria-label="条件偏移" type="number" min="0" max="250" value={r.offset??0} onChange={e=>onChange({...r,offset:Number(e.target.value)})}/></label>
 <label>满足方式<select aria-label="满足方式" value={mode} onChange={e=>onChange({...r,temporal:e.target.value})}><option value="current">该根满足（可持续）</option><option value="streak">连续满足第几根</option><option value="all">窗口内每根满足</option><option value="any">窗口内至少一根满足</option><option value="count">窗口内满足次数</option></select></label>
 {['all','any','count'].includes(mode)&&<label>窗口根数<input type="number" min="1" max="250" value={r.window??1} onChange={e=>onChange({...r,window:Number(e.target.value)})}/></label>}
 {['streak','count'].includes(mode)&&<><label>{mode==='streak'?'连续至少几根':'至少几次'}<input type="number" min="1" max="250" value={r.min_count??1} onChange={e=>onChange({...r,min_count:Number(e.target.value)})}/></label><label>最多（留空不限）<input type="number" min="1" max="250" value={r.max_count??''} onChange={e=>onChange({...r,max_count:e.target.value===''?null:Number(e.target.value)})}/></label></>}
 </div>
}
export default function ScannerPanel({market,groups:inputGroups,savedGroups,onOpen,initialScope,onNotifications,names={}}:{market:'US'|'CN';groups:Group[];savedGroups:string;onOpen:(symbol:string,period:string)=>void;onClose:()=>void;initialScope?:string;onNotifications:(id?:string)=>void;names?:Record<string,string>}){
 const [tab,setTab]=useState<'monitors'|'configure'|'history'>(initialScope?'configure':'monitors');
 const [loaded,setLoaded]=useState(false);
 const marketName=market==='US'?'美股':'沪深 A 股';
 const belongs=(symbol:string)=>market==='US'?symbol.startsWith('US.'):symbol.startsWith('SH.')||symbol.startsWith('SZ.');
 const groups=inputGroups.map(g=>({...g,symbols:g.symbols.filter(belongs)}));
 const [rules,setRules]=useState<Rule[]>([defaultRule()]),[join,setJoin]=useState('all'),[selected,setSelected]=useState<string[]>(['1d']);
 const [scope,setScope]=useState(initialScope?'groups':'all'),[chosen,setChosen]=useState<string[]>(initialScope?[initialScope]:[]),[explicit,setExplicit]=useState('');
 const [lookback,setLookback]=useState(1),[live,setLive]=useState(true),[name,setName]=useState('刚变六红'),[id,setId]=useState('');
 const [plans,setPlans]=useState<any[]>([]),[monitors,setMonitors]=useState<any[]>([]),[job,setJob]=useState<any>(null),[message,setMessage]=useState(''),[busy,setBusy]=useState(false);
 const [historyMonitor,setHistoryMonitor]=useState<{id:string;name:string}|null>(null);
 const [history,setHistory]=useState<any[]>([]);
 const [historyCursor,setHistoryCursor]=useState<string|null>(null),[nextHistoryCursor,setNextHistoryCursor]=useState<string|null>(null);
 const actionBusy=useRef(false),pendingRun=useRef<{key:string;id:string}|null>(null);
 const [advanced,setAdvanced]=useState(false),[preset,setPreset]=useState('reach');
 const [preview,setPreview]=useState<{key:string;rows:any[];loading:boolean;error:string}>({key:'',rows:[],loading:true,error:''});
 const [previewQuery,setPreviewQuery]=useState('');
 const [previewAttempt,setPreviewAttempt]=useState(0);
 const resultsRef=useRef<HTMLElement|null>(null);
 useEffect(()=>{if(job?.id)resultsRef.current?.scrollIntoView({behavior:'smooth',block:'start'})},[job?.id]);
 const [monitorLoadError,setMonitorLoadError]=useState(''),[monitorAttempt,reloadMonitors]=useState(0);
 const monitorRequest=useRef(0),pendingMonitor=useRef<{payload:string;id:string}|null>(null);
 const profiles=usePushProfiles();
 const [newestMonitor,setNewestMonitor]=useState(''),[monitorSuccess,setMonitorSuccess]=useState('');
 const [returnToCreate,setReturnToCreate]=useState(false),[monitorName,setMonitorName]=useState<string|null>(null);
 const [creating,setCreating]=useState(false),[monitorPlanId,setMonitorPlanId]=useState('');
 const [planListState,setPlanListState]=useState<'loading'|'ready'|'error'>('loading'),[planAttempt,reloadPlans]=useState(0);
 const [pushIds,setPushIds]=useState<string[]>([]);
 const [libraryId,setLibraryId]=useState(''),[copyName,setCopyName]=useState<string|null>(null);
 const [eventMode,setEventMode]=useState('on_enter');
 const [timing,setTiming]=useState<Timing>(()=>timingForEditor({interval_seconds:120,schedule:null},market)),[follow,setFollow]=useState(true),[backfill,setBackfill]=useState(false);
 useEffect(()=>{
  if(!creating||tab!=='monitors')return;
  const controller=new AbortController();
  setPlanListState('loading');
  scannerApi('plans','GET',undefined,controller.signal).then(result=>{
   if(!controller.signal.aborted){setPlans(result.items);setPlanListState('ready')}
  }).catch(()=>{if(!controller.signal.aborted)setPlanListState('error')});
  return ()=>controller.abort();
 },[creating,tab,planAttempt]);
 const refresh=async(signal?:AbortSignal)=>{
  if(tab==='configure'){
   const result=await scannerApi('plans','GET',undefined,signal);
   if(!signal?.aborted)setPlans(result.items);
  }else if(tab==='monitors'){
   const request=++monitorRequest.current;
   try{
    const result=await scannerApi('monitors','GET',undefined,signal);
    if(!signal?.aborted&&request===monitorRequest.current){setMonitors(result.items);setMonitorLoadError('')}
   }catch(e){if(!signal?.aborted&&request===monitorRequest.current)setMonitorLoadError((e as Error).message);throw e}
  }else{
   const query=new URLSearchParams({limit:'50',market,include_mixed:'true'});
   if(historyMonitor)query.set('monitor_id',historyMonitor.id);
   if(historyCursor)query.set('cursor',historyCursor);
   const result=await scannerApi('jobs?'+query,'GET',undefined,signal);
   if(!signal?.aborted){setHistory(result.items);setNextHistoryCursor(result.next_cursor||null)}
  }
 };
 const action=async(fn:()=>Promise<void>)=>{
  if(actionBusy.current)return;
  actionBusy.current=true;setBusy(true);
  try{await fn()}catch(e){setMessage(String(e instanceof Error?e.message:e))}
  finally{actionBusy.current=false;setBusy(false)}
 };
 useEffect(()=>{
  const controller=new AbortController();
  let timer:number;
  setLoaded(false);setMonitorLoadError('');
  async function poll(){
   try{await refresh(controller.signal);if(!controller.signal.aborted)setLoaded(true)}
   catch(e){if(!controller.signal.aborted&&tab!=='monitors')setMessage((e as Error).message)}
   finally{if(!controller.signal.aborted&&tab!=='configure')timer=window.setTimeout(poll,5000)}
  }
  void poll();
  return()=>{controller.abort();clearTimeout(timer)};
 },[tab,historyCursor,historyMonitor,market,monitorAttempt]);
 const awaitingPush=job?.push_audit?.signals?.some((signal:any)=>signal.deliveries.some((d:any)=>['pending','sending','retry'].includes(d.status)))||false;
 useEffect(()=>{
  if(tab!=='history'||!job||!awaitingPush&&!['queued','running','pausing','cancelling'].includes(job.status))return;
  const controller=new AbortController();
  let timer:number;
  async function poll(){
   try{const result=await scannerApi('jobs/'+job.id,'GET',undefined,controller.signal);if(!controller.signal.aborted)setJob(result)}
   catch(e){if(!controller.signal.aborted)setMessage((e as Error).message)}
   finally{if(!controller.signal.aborted)timer=window.setTimeout(poll,2500)}
  }
  timer=window.setTimeout(poll,2500);
  return()=>{controller.abort();clearTimeout(timer)};
 },[tab,job?.id,job?.status,awaitingPush]);
 const controlJob=(ident:string,operation:'pause'|'resume'|'cancel')=>void action(async()=>{
  const changed=await scannerApi('jobs/'+ident+'/'+operation,'POST');
  if(job?.id===ident)setJob(changed);
  setMessage(changed.status==='pausing'?'正在暂停，当前数据请求结束后停止。':changed.status==='cancelling'?'正在取消，当前数据请求结束后停止。':jobStatusLabels[changed.status]||changed.status);
  await refresh();
 });
 async function startScan(force=false){
  const key=JSON.stringify({plan:body(),force,groups:groups.map(group=>({id:group.id,symbols:group.symbols}))});
  if(pendingRun.current?.key!==key)pendingRun.current={key,id:crypto.getRandomValues(new Uint32Array(4)).join('-')};
  const saved=matchesSaved?activePlan:await save();
  const submitted=await scannerApi('plans/'+saved.id+'/run','POST',{request_id:pendingRun.current.id,force});
  pendingRun.current=null;setHistoryMonitor(null);setHistoryCursor(null);setJob(submitted);setTab('history');
  setMessage(submitted.reused?(submitted.reuse_reason==='fresh_result'?'已复用已有结果；需要更新行情时点击“重新扫描”。':'已找到相同任务，继续跟踪原任务。'):'后台任务已创建，可查看进度、暂停或取消。');
 }

 function body(){
  let target:any={kind:scope};
  if(scope==='groups'){
   const transient=groups.filter(g=>chosen.includes(g.id)&&g.id.startsWith('radar-selection-'));
   target=transient.length?{kind:'symbols',symbols:[...new Set(groups.filter(g=>chosen.includes(g.id)).flatMap(g=>g.symbols))]}:{kind:'groups',groups:chosen};
  }
  if(['symbols','members','sectors'].includes(scope))target={kind:scope==='sectors'?'symbols':scope,symbols:explicit.split(/[,，\s]+/).filter(Boolean).map(s=>s.toUpperCase()),...(scope==='sectors'?{selection:'sectors'}:{})};
  target.market=market;
  return {name,rules,join,periods:selected,lookback,live,scope:target};
 }
 async function save(copy=false){
  const input=body();
  if(copy)input.name=(copyName||'').trim();
  const saved=await scannerApi('plans'+(id&&!copy?'/'+id:''),id&&!copy?'PUT':'POST',input);
  setName(saved.name);setRules(saved.rules);setCopyName(null);
  setId(saved.id);setLibraryId(saved.id);setPlans(old=>old.some(item=>item.id===saved.id)?old.map(item=>item.id===saved.id?saved:item):[saved,...old]);
  setMessage('方案已保存到 NAS · 版本 '+saved.version);return saved;
 }

 function load(p:any){
  setCopyName(null);
  const old=!p.scope?.market;setLibraryId(p.id);setPreset('custom');setId(old?'':p.id);setName(p.name);setRules(p.rules);setJoin(p.join);setSelected(p.periods);setLookback(p.lookback);setLive(p.live??true);
  setScope(p.scope.selection==='sectors'?'sectors':p.scope.kind);setChosen((p.scope.groups||[]).filter((g:string)=>g.startsWith(market+':')));setExplicit((p.scope.symbols||[]).filter(belongs).join(','));
  setMessage(old?`已按${marketName}载入旧方案副本。`:`已载入「${p.name}」 · 版本 ${p.version}`);
 }
 const scopeKey=JSON.stringify(body().scope);
 const previewKey=JSON.stringify([scopeKey,['all','groups','favorites'].includes(scope)?savedGroups:'',previewAttempt]);
 useEffect(()=>{
  if(tab!=='configure')return;
  const controller=new AbortController(),target=JSON.parse(scopeKey);
  const empty=target.kind==='groups'&&!target.groups?.length||['symbols','members'].includes(target.kind)&&!target.symbols?.length;
  setPreview({key:previewKey,rows:[],loading:!empty,error:''});
  if(empty)return()=>controller.abort();
  const timer=window.setTimeout(()=>{scannerApi('scope-preview','POST',target,controller.signal).then(v=>{if(!controller.signal.aborted)setPreview({key:previewKey,rows:v.rows,loading:false,error:''})}).catch(e=>{if(!controller.signal.aborted)setPreview({key:previewKey,rows:[],loading:false,error:e.message})})},250);
  return()=>{controller.abort();clearTimeout(timer)};
 },[tab,scopeKey,previewKey]);
 const waitingForScope=preview.loading||preview.key!==previewKey;
 const scopeGroups=groups.filter(group=>scope==='all'||scope==='groups'&&chosen.includes(group.id)||scope==='favorites'&&group.id.endsWith(':radar-favorites'));
 const scopeReady=['all','groups','favorites'].includes(scope)?scopeGroups.some(group=>group.symbols.length>0):explicit.split(/[,，\s]+/).some(Boolean);
 const planReady=scopeReady&&rules.length>0&&selected.length>0;
 const planMarket=(p:any)=>{
  if(p?.scope?.market)return p.scope.market;
  const codes=p?.scope?.symbols||[],ids=p?.scope?.groups||[];
  if(codes.length&&codes.every((c:string)=>c.startsWith('US.'))||ids.length&&ids.every((c:string)=>c.startsWith('US:')))return 'US';
  if(codes.length&&codes.every((c:string)=>c.startsWith('SH.')||c.startsWith('SZ.'))||ids.length&&ids.every((c:string)=>c.startsWith('CN:')))return 'CN';
  return 'mixed';
 };
 const currentMonitors=monitors.filter(m=>[market,'mixed'].includes(planMarket(m.plan)));
 const formulaPresets:Record<string,string>={YAOGU_BUY:'买入',YAOGU_START:'启动',YAOGU_TRACK:'追踪',CHIEF_RESONANCE:'共振',HAOYUNLAI_WAVE:'转强确认'};
 function template(kind:string){
   setPreset(kind);
   const red=():Rule=>({...defaultRule(),op:'eq'});
   setJoin('all');
   const formulaLine=formulaPresets[kind];
   if(formulaLine){
    setRules([{left:{...operand(kind),line:formulaLine},op:'eq',right:{...operand('NUMBER'),value:1}}]);
    setName(kind==='CHIEF_RESONANCE'?'主力共振':catalog[kind].label);

    const period=tdxCatalog[kind]?.period;
    if(period){setSelected([period]);setLookback(1)}
   }
   if(kind==='reach'){setRules([defaultRule()]);setName('刚变六红')}
   if(kind==='green3'||kind==='green3plus'){setRules([{name:kind==='green3'?'刚变三绿':'刚达到至少三绿',left:{...operand('SIXPULSE'),line:'GREENS'},op:kind==='green3'?'enter_eq':'reach',right:{...operand('NUMBER'),value:3}}]);setName(kind==='green3'?'刚变三绿（恰好三个）':'刚达到至少三绿')}
   if(kind==='state'){setRules([red()]);setName('当前六红（持续满足）')}
   if(kind==='streak'){setRules([{...red(),temporal:'streak',min_count:2,max_count:3}]);setName('连续六红第 2–3 根')}
   if(kind==='return'){const green=operand('SIXPULSE');green.line='GREENS';setRules([red(),{left:green,op:'gte',right:{...operand('NUMBER'),value:3},offset:1,temporal:'streak',min_count:1,max_count:1},{...red(),offset:2,temporal:'streak',min_count:3,max_count:null}]);setName('六红至少 3 根 → 三绿 1 根 → 六红')}
   setMessage('已填入条件，保存后生效。');
 }
 const rows=(job?.results||[]).filter((r:any)=>r.status==='matched'&&r.match&&r.valid!==false&&belongs(r.symbol));
 const visiblePlans=plans.filter(p=>p.scope?.selection!=='watch'&&(!p.scope?.market||p.scope.market===market));
 const activePlan=visiblePlans.find(p=>p.id===id);
 const draft=body();
 const matchesSaved=Boolean(activePlan&&Object.entries(draft).every(([key,value])=>key==='scope'
  ?Object.entries(value).every(([field,setting])=>JSON.stringify(setting)===JSON.stringify(activePlan.scope[field]))
  :JSON.stringify(value)===JSON.stringify(activePlan[key])));
 const monitorPlans=visiblePlans.filter(p=>planMarket(p)===market);
 const monitorPlan=monitorPlans.find(p=>p.id===monitorPlanId)||monitorPlans[0];
 const monitorScope=monitorPlan?.scope;
 function openCreate(){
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
  if(!monitorPlan||!(monitorName??monitorPlan.name).trim()||timingIssue(timing,market))return;
  const config={plan_id:monitorPlan.id,name:(monitorName??monitorPlan.name).trim(),...timing,
   follow_watchlists:follow,backfill,event_mode:eventMode,push_channel_ids:pushIds};
  const payload=JSON.stringify(config);
  if(pendingMonitor.current?.payload!==payload){
   pendingMonitor.current={payload,id:Array.from(crypto.getRandomValues(new Uint8Array(16)),byte=>byte.toString(16).padStart(2,'0')).join('')};
  }
  const created=await scannerApi('monitors','POST',{...config,request_id:pendingMonitor.current.id});
  pendingMonitor.current=null;
  ++monitorRequest.current;setMonitors(list=>[created,...list.filter(item=>item.id!==created.id)]);setNewestMonitor(created.id);
  setCreating(false);setMessage('');setMonitorSuccess('已新增并启用监控「'+(monitorName??monitorPlan.name).trim()+'」。'+monitorStartNotice(created));await refresh();
 }
 const running=job&&['queued','running','pausing','cancelling'].includes(job.status);
 const statusLabel=jobStatusLabels;
 function openJob(ident:string){
  void action(async()=>{const loadedJob=await scannerApi('jobs/'+ident);if(historyMonitor&&historyMonitor.id!==loadedJob.monitor_id){setHistoryMonitor(null);setHistoryCursor(null)}setJob(loadedJob);setTab('history')});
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
   {returnToCreate?<><button type="button" className="mt-add" disabled={!name.trim()||!planReady} onClick={()=>void action(async()=>{const saved=matchesSaved?activePlan:await save();continueMonitor(saved.id)})}>保存条件并返回新增监控</button><button type="button" onClick={()=>continueMonitor('')}>取消并返回</button></>:<button type="button" disabled={!name.trim()||!planReady||matchesSaved} onClick={()=>void action(async()=>{await save()})}>{id?'保存修改':'保存方案'}</button>}
   {id&&<button type="button" disabled={!name.trim()||!planReady} onClick={()=>setCopyName((name.slice(0,96)+' 副本').trim())}>另存为新方案</button>}
  </div>
  {copyName!==null&&<div className="scan-plan-line"><label>新方案名称<input maxLength={100} value={copyName} onChange={e=>setCopyName(e.target.value)}/></label>
   <button type="button" disabled={!copyName.trim()||!planReady} onClick={()=>void action(async()=>{await save(true)})}>保存副本</button><button type="button" onClick={()=>setCopyName(null)}>取消</button></div>}
  <small>{activePlan?'当前方案 · '+activePlan.name+' · v'+activePlan.version+(matchesSaved?'':' · 有未保存修改'):'当前草稿 · 尚未保存'}</small>
  {activePlan&&<details><summary>外部触发与方案管理</summary><p>外部服务使用具有管理权限的 Bearer 凭证，向此接口发起一次扫描。</p><code>POST /api/v1/plans/{id}/run</code>
   <button type="button" onClick={()=>{if(window.confirm('删除「'+activePlan.name+'」？'))void action(async()=>{await scannerApi('plans/'+id,'DELETE');setId('');setLibraryId('');setMessage('已删除方案，当前条件保留为草稿。');await refresh()})}}>删除方案</button></details>}
 </section>
 <div className="scan-market-switch" aria-label="当前扫描市场"><strong>{marketName}</strong><span>跟随左侧市场 · 仅扫描{marketName}标的</span></div>
 <ScanScopePicker market={market} groups={groups} scope={scope} setScope={setScope} chosen={chosen} setChosen={setChosen} explicit={explicit} setExplicit={setExplicit}/>
 <div className="scan-scope-preview" aria-live="polite">{waitingForScope?<p>正在读取实际扫描名单…</p>:preview.error?<><p role="alert">{preview.error}</p><button type="button" onClick={()=>setPreviewAttempt(n=>n+1)}>重试读取名单</button></>:!preview.rows.length?<p>请先选择含标的的分组、板块，或输入标的代码。</p>:<details><summary>将扫描 <strong>{preview.rows.length}</strong> 个{marketName}标的 · 查看名单</summary><input aria-label="搜索扫描名单" placeholder="搜索名称或代码" value={previewQuery} onChange={e=>setPreviewQuery(e.target.value)}/><div className="scan-preview-list">{preview.rows.filter(r=>(r.name+' '+r.symbol).toLowerCase().includes(previewQuery.toLowerCase())).map(r=><div key={r.symbol}><span>{names[r.symbol]||r.name}</span><small>{r.symbol} · {r.groups.join('、')}</small></div>)}</div></details>}</div>
 <div className="scan-basics scan-condition-basics">
 <label><span>想找什么</span><select aria-label="常用条件" value={preset} onChange={e=>{if(e.target.value==='custom'){setPreset('custom');setAdvanced(true)}else template(e.target.value)}}><option value="reach">刚变六红</option><option value="green3">刚变三绿（恰好三个）</option><option value="green3plus">刚达到至少三绿</option><option value="state">现在是六红</option><option value="streak">六红第 2–3 根</option><option value="return">短暂三绿后恢复六红</option>{Object.keys(formulaPresets).filter(k=>availableInMarket(k,market)).map(k=><option key={k} value={k}>{k==='HAOYUNLAI_WAVE'?'好运来 · 转强确认':catalog[k].label.split(' · ')[0]}</option>)}<option value="custom">自定义条件 / 已保存方案</option></select></label>
 <label><span>看哪个周期</span><select aria-label="扫描周期" value={selected.length===1?selected[0]:'multi'} onChange={e=>{if(e.target.value==='multi')setAdvanced(true);else setSelected([e.target.value])}}>{periods.map(p=><option key={p} value={p}>{periodName(p)}</option>)}<option value="multi">选择多个周期…</option></select></label></div>
 <div className="scan-summary"><strong>当前条件{rules.length>1?` · ${join==='all'?'全部满足':'任一满足'}`:''}</strong><ul>{rules.map((r,i)=><li key={i}>{r.name&&<strong>{r.name}： </strong>}{ruleText(r)}<small>{ruleHint(r)}</small></li>)}</ul><small>{selected.map(periodName).join('、')||'尚未选择周期'} · {live?'盘中预览':'收盘确认'} · {lookback===1?'只看最新一根':`最近 ${lookback} 根内命中`}</small></div>
 <details className="scan-fold scan-custom" open={advanced} onToggle={e=>setAdvanced(e.currentTarget.open)}><summary>编辑条件与更多设置 <span>指标、参数、历史组合、多周期</span></summary><div onChange={()=>setPreset('custom')}>
 <p>每个条件都能改。日线的一根代表一个交易日；“刚达到”看变化，“等于”可持续满足。</p>
 <div className="scan-controls"><label>条件组合<select value={join} onChange={e=>setJoin(e.target.value)}><option value="all">全部满足</option><option value="any">任一满足</option></select></label><label>最近几根内命中<input type="number" min="1" max="50" value={lookback} onChange={e=>setLookback(Number(e.target.value))}/></label><label><input type="checkbox" checked={live} onChange={e=>setLive(e.target.checked)}/>包含盘中预览</label></div>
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
  <div className="scan-rule-actions"><button disabled={rules.length>=12} onClick={()=>setRules(v=>[...v,structuredClone(r)])}>复制条件</button><button onClick={()=>setRules(v=>v.filter((_,j)=>j!==i))}>删除</button></div>
 </div>)}
 <button disabled={rules.length>=12} onClick={()=>{setPreset('custom');setRules(v=>[...v,defaultRule()])}}>添加条件</button></div></details>
 <div className="scan-start"><button className="scan-primary" disabled={!planReady} onClick={()=>void action(()=>startScan())}>{matchesSaved?'开始扫描':'保存并扫描一次'}</button><button disabled={!planReady||!matchesSaved||busy} onClick={()=>void action(()=>startScan(true))}>重新扫描</button><span>{waitingForScope?'正在核对扫描名单…':!scopeReady?'请先确认上方的扫描名单。':!rules.length?'请添加至少一个条件。':!selected.length?'请至少选择一个周期。':'由 NAS 执行，关掉页面也能继续。'}</span></div>
 </fieldset></section>}
 {tab==='history'&&<section className="scanner-panel scan-simple" aria-label="扫描记录面板">
 {historyMonitor&&<div className="scan-job-actions"><strong>{historyMonitor.name}</strong><button onClick={()=>{setHistoryMonitor(null);setHistoryCursor(null);setJob(null)}}>查看全部扫描</button></div>}
 {loaded?<ScanJobHistory jobs={history} selectedId={job?.id} busy={busy} hasMore={!!nextHistoryCursor} isOlder={!!historyCursor} onOlder={()=>setHistoryCursor(nextHistoryCursor)} onLatest={()=>setHistoryCursor(null)} onSelect={openJob} onControl={controlJob}/>:<p>正在读取扫描记录…</p>}
 {job&&<section ref={resultsRef} className="scan-results" aria-label="扫描命中结果">
  <header><div><h3>{marketName} · 命中 {rows.length} 个</h3><p>{job.plan?.name} · {statusLabel[job.status]||job.status} · {job.total?'已检查 '+job.done+' / '+job.total:'尚未读取名单'}{job.failures?.length?' · '+job.failures.length+' 个暂无法判断':''}</p></div><JobControls job={job} busy={busy} onControl={controlJob}/></header>
  <div className="scan-job-progress">
   <div><strong>{job.queue_position?'排队第 '+job.queue_position+' 位':jobPhaseLabels[job.phase]||statusLabel[job.status]}</strong><span>{job.current_symbol} {job.current_period?periodName(job.current_period):''}</span><span>{job.progress_percent!=null?job.progress_percent+'%':''}</span></div>
   <progress aria-label="扫描进度" value={job.done||0} max={job.total||1}/>
   <dl><div><dt>创建</dt><dd>{formatScanTime(job.created)}</dd></div><div><dt>开始</dt><dd>{formatScanTime(job.started)}</dd></div><div><dt>完成</dt><dd>{formatScanTime(job.finished)}</dd></div><div><dt>扫描模式</dt><dd>{job.plan?.live?'包含未收线 K 线':'仅收线 K 线'}</dd></div></dl>
   <small className="scan-job-id">任务 {job.id} · {job.source==='monitor'||job.monitor_id?'定时监控':job.source==='browser'?'页面提交':job.source==='api'?'API 提交':'历史任务'}</small>
   {!!job.controls?.length&&<details><summary>任务操作记录</summary>{job.controls.map((entry:any,index:number)=><p key={index}>{entry.action==='pause'?'暂停':entry.action==='resume'?'继续':'取消'} · {formatScanTime(entry.time)}</p>)}</details>}
  </div>
  {job.monitor_id&&<RunPushAudit job={job}/>}
  <ScanJobDetails job={job}/>
  {rows.length>0?<div className="scan-table"><table className="market-table"><thead><tr><th>名称 / 代码</th><th>周期 / 所属分组</th><th>触发时间（北京）</th><th>命中条件</th></tr></thead><tbody>{rows.map((r:any)=><tr key={r.symbol+r.period}><td><button onClick={()=>onOpen(r.symbol,r.period)}>{names[r.symbol]||r.name||r.symbol}</button><small>{r.symbol}</small></td><td>{periodName(r.period)}<small>{r.groups?.join('、')}</small></td><td>{formatScanTime(r.time)}<small>{r.confirmed?'收盘确认':'盘中预览'}</small></td><td>{(r.checks||[]).map((c:any,i:number)=><div className="scan-check" key={i}>{checkText(c,job.plan?.rules?.[i],i)}</div>)}</td></tr>)}</tbody></table></div>:<div className="scan-result-empty">{running?'任务尚未完成，命中结果会陆续显示。':job.status==='paused'?'任务已暂停，点击“继续任务”完成剩余标的。':job.status==='cancelled'?'扫描已取消，已完成部分没有命中。':job.status==='failed'||job.status==='interrupted'?'本次扫描未正常完成，请查看下方原因。':job.failures?.length?'已完成部分暂无命中；另有标的数据异常。':'本次没有找到符合条件的标的。'}</div>}
  {job.error&&<p role="alert">{job.error}</p>}
  {job.failures?.length>0&&<details className="scan-failures"><summary>{job.failures.length} 项未能判断 · 查看失败原因</summary>{job.failures.map((r:any)=><p key={r.symbol+r.period}>{r.symbol} · {periodName(r.period)}{r.detected_at?' · '+formatScanTime(r.detected_at):''}：{r.error}</p>)}</details>}
  {job.retry_of&&<p>重试来源任务：{job.retry_of}</p>}
  {['partial','failed'].includes(job.status)&&<button disabled={busy} onClick={()=>void action(async()=>{setJob(await scannerApi('jobs/'+job.id+'/retry','POST'));await refresh()})}>按当前行情重试未完成项</button>}
 </section>}
 </section>}
 {tab==='monitors'&&<>
  <MonitorTaskList key={market+newestMonitor} newestId={newestMonitor} tasks={currentMonitors} loaded={loaded} loadError={monitorLoadError} onRetry={()=>reloadMonitors(n=>n+1)}
   onAdd={openCreate} onRefresh={refresh} onMessage={text=>{setMessage('');setMonitorSuccess(text)}} onJob={openJob} onHistory={(id,name)=>{setHistoryMonitor({id,name});setHistoryCursor(null);setJob(null);setMessage('');setTab('history')}} groups={groups} names={names}
   taskMarket={planMarket} formatRule={ruleText} periodName={periodName} profiles={profiles}/>
  {creating&&<TaskDialog title="新增监控" busy={busy} onClose={()=>{setCreating(false);setMessage('')}}><form className="monitor-create" onSubmit={e=>{e.preventDefault();void action(createMonitor)}}>
  <fieldset disabled={busy}><legend className="mt-sr-only">监控设置</legend>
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
    <PushProfilePicker profiles={profiles} ids={pushIds} onChange={setPushIds}/>
    {pushIds.length>0&&<small>启用时会发送一条开始通知，之后按监控条件推送。</small>}
    <details><summary>触发与检查范围</summary><label>重复提醒<select value={eventMode} onChange={e=>setEventMode(e.target.value)}><option value="on_enter">进入条件时一次</option><option value="each_bar">每根命中 K 线一次</option></select></label>
     <label><input type="checkbox" checked={follow} onChange={e=>setFollow(e.target.checked)}/>跟随关注列表变更</label>
     <label><input type="checkbox" checked={backfill} onChange={e=>setBackfill(e.target.checked)}/>回填最近 50 根历史事件</label>
    </details>
   </>}
   {message&&<p role="alert" className="review-error">{message}</p>}
   <div className="mt-dialog-actions"><button type="button" onClick={()=>{setCreating(false);setMessage('')}}>取消</button><button className="mt-add" type="submit" disabled={planListState!=='ready'||!monitorPlan||!(monitorName??monitorPlan.name).trim()||!!timingIssue(timing,market)}>创建并启用</button></div>
  </fieldset>
 </form></TaskDialog>}
 </>}
 </section>;
}

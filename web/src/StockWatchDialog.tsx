import {useEffect,useRef,useState} from 'react';
import {createPortal} from 'react-dom';
import {Bell, Check, Pause, Play, Plus, Trash2, X} from 'lucide-react';
import {periodNames,type PlanPeriod} from './tradeBookClient';
import {marketAnalysisRequest} from './marketAnalysisClient';
import {OperandEditor,ruleText} from './ScannerPanel';
import {EditMonitorTiming,TimingFields,timingText,timingForEditor,timingIssue,useMarketClocks,type Timing} from './MonitorTiming';
import {getMonitorState,getMonitorLastResult,monitorStartNotice,type MonitorExecution} from './monitorTaskStatus';
import {validityLabel} from './monitorSessions';
import {formatScanTime} from './ScanJobHistory';
import {createScanner} from './scanPanelModel';
import {scannerApi} from './scannerClient';
import {MonitorPushEditor,PushProfilePicker,pushSummary,usePushProfiles} from './MonitorPushProfiles';
import {operand,operators,type Rule} from './scanner';
import {closeOnlyRule,signalGroups} from './stockWatchSignals';
import './stock-watch.css';

type Draft={name:string;rules:Rule[];periods:PlanPeriod[];join:string;live:boolean;lookback:number};
type Monitor=Timing&MonitorExecution&{id:string;name:string;enabled:boolean;push_channels?:number;push_channel_ids?:string[];plan:Draft&{scope:{kind:string;symbols?:string[]}}};
export type TradeWatch={name:string;conditions?:unknown;price:number|null;op:string};
type Props={preset?:TradeWatch;symbol:string;stockName?:string;initialPeriod:PlanPeriod;onClose:()=>void};
type Tab='plan'|'signals'|'ai'|'saved';

export default function StockWatchDialog(props:Props){
 // A new instrument must not inherit pending AI drafts, timing or receipts.
 return <WatchEditor key={props.symbol} {...props}/>;
}

function WatchEditor({preset,symbol,stockName,initialPeriod,onClose}:Props){
 const dialog=useRef<HTMLDialogElement>(null);
 const aiRequest=useRef<AbortController|null>(null);
 const [panel]=useState(createScanner);
 const [tab,setTab]=useState<Tab>(preset?'plan':'signals'),[group,setGroup]=useState('MACD'),[index,setIndex]=useState(0);
 const [period,setPeriod]=useState(initialPeriod),[live,setLive]=useState(false);
 const [eventMode,setEventMode]=useState('on_enter');
 const [custom,setCustom]=useState<Rule>({left:{...operand('PRICE'),line:'close'},op:'cross_above',right:operand('SMA')});
 const [instruction,setInstruction]=useState(''),[draft,setDraft]=useState<Draft|null>(null);
 const [items,setItems]=useState<Monitor[]>([]),[reading,setReading]=useState(true),[readError,setReadError]=useState(''),[attempt,reload]=useState(0);
 const [busy,setBusy]=useState(''),[error,setError]=useState(''),[notice,setNotice]=useState('');
 const [deleting,setDeleting]=useState('');
 const profiles=usePushProfiles();
 const [pushIds,setPushIds]=useState<string[]>([]),[editingPush,setEditingPush]=useState('');
 const market=symbol.startsWith('US.')?'US':'CN';
 const [timing,setTiming]=useState<Timing>(()=>timingForEditor({interval_seconds:120,schedule:null},market));
 const [editingTime,setEditingTime]=useState('');
 const clocks=useMarketClocks(),invalidTiming=timingIssue(timing,market);
 const signal=signalGroups[group]?.[index];
 const closeOnly=closeOnlyRule(signal?.rule??custom);
 const [direction,setDirection]=useState(preset?.op);
 const converted=preset?panel.tradeWatch<Draft|{error:string}>({...preset,op:direction,period:initialPeriod}):null;
 const plan=tab==='plan'?(converted&&'rules' in converted?converted:null):panel.watchPlan<Draft>({signal,group,custom,period,live,tab,draft});
 const {canStart,mutating,poll,generate:aiBody}=panel.watchState({
  tab,busy,symbol,period,instruction,hasPlan:!!plan,issue:invalidTiming,
 });
 useEffect(()=>{
   const el=dialog.current;el?.showModal();return ()=>{aiRequest.current?.abort();el?.close()};
 },[]);
 useEffect(()=>{
   const control=new AbortController();let loading=false;
   async function read(){
    if(loading||panel.busy())return;
    loading=true;const version=panel.next('monitors');
    try{
     const r=await scannerApi('monitors','GET',undefined,control.signal);
     if(!control.signal.aborted&&panel.current('monitors',version)){
       setItems(panel.watches<Monitor>(r.items,symbol));
       setReadError('');
     }
    }catch(e){if(!control.signal.aborted&&panel.current('monitors',version))setReadError((e as Error).message)}
    finally{loading=false;if(!control.signal.aborted&&panel.current('monitors',version))setReading(false)}
   }
   setReading(true);void read();
   const timer=poll?window.setInterval(()=>{if(!document.hidden)void read()},poll):undefined;
   return ()=>{control.abort();window.clearInterval(timer)};
 },[symbol,attempt,tab,poll,panel]);
 async function act(kind:string,fn:()=>Promise<void>){
   if(!panel.begin())return;
   panel.next('monitors');setReading(false);setBusy(kind);setError('');setNotice('');
   try{await fn()}catch(e){if((e as Error).name!=='AbortError')setError((e as Error).message)}
   finally{panel.end();setBusy('')}
 }
 function selectTab(next:Tab){setTab(next);setError('');setNotice('');setDeleting('');setEditingTime('');setEditingPush('')}
 function generate(){
   if(!aiBody)return;
   return act('ai',async()=>{
     const controller=new AbortController();aiRequest.current=controller;setDraft(null);
     const result=await marketAnalysisRequest<Draft>(aiBody,controller.signal);
     if(!controller.signal.aborted)setDraft(result.rules.some(closeOnlyRule)?{...result,live:false}:result);
   });
 }
 function start(){
   if(!canStart)return;
   return act('save',async()=>{
     const request=panel.watch({symbol,plan,timing,eventMode,pushIds,issue:invalidTiming});
     if(!request)return;
     const monitor:Monitor=await scannerApi('stock-watches','POST',request);
     const next=panel.watchReceipt(items,'save',symbol,monitor.id,monitor);
     panel.created();
     setItems(next);setNotice('已创建并启用「'+monitor.name+'」。'+monitorStartNotice(monitor));setTab('saved');reload(n=>n+1);
   });
 }
 function toggle(m:Monitor){
   return act('toggle',async()=>{
     const command=panel.change(m,'toggle',true);
     const result:Monitor=await scannerApi(command.path,command.method);
     setItems(panel.watchReceipt(items,'toggle',symbol,m.id,result));
     setNotice(command.message);reload(n=>n+1);
   });
 }
 function remove(m:Monitor){
   return act('delete',async()=>{
     const command=panel.change(m,'delete',true);
     await scannerApi(command.path,command.method);
     setItems(panel.watchReceipt(items,'delete',symbol,m.id));setDeleting('');
     setNotice(command.message);reload(n=>n+1);
   });
 }
 const tabs:[Tab,string][]=[['signals','选择信号'],['ai','AI 设置'],['saved','我的提醒']];
 if(preset)tabs.unshift(['plan',preset.name]);
 const close=()=>{if(!mutating)onClose()};
 return createPortal(<dialog ref={dialog} className="stock-watch-dialog" aria-labelledby="watch-heading"
    onCancel={e=>{e.preventDefault();close()}} onKeyDown={e=>e.stopPropagation()}>
   <header className="watch-head"><div className="watch-heading"><Bell size={20}/><h2 id="watch-heading">个股盯盘</h2></div>
     <button type="button" aria-label="关闭盯盘" disabled={mutating} onClick={close}><X size={18}/></button>
   </header>
   <p className="watch-symbol"><strong>{stockName||symbol}</strong>{stockName&&stockName!==symbol&&<span>{symbol}</span>}</p>
   <nav aria-label="盯盘功能">{tabs.map(([key,label])=><button key={key} disabled={!!busy} aria-pressed={tab===key} onClick={()=>selectTab(key)}>{label}{key==='saved'&&items.length>0?' ('+items.length+')':''}</button>)}</nav>
   <div className="watch-body" inert={mutating}>
   {tab!=='saved'&&<fieldset className="watch-schedule" disabled={!!busy}><legend>监控时间</legend>
     <TimingFields value={timing} onChange={setTiming} market={market}/>
     {!invalidTiming&&<p className="watch-schedule-summary">{timingText(timing,market)}</p>}
   </fieldset>}
   {tab==='plan'&&<div className="watch-summary">
     {!preset?.conditions&&<label>触发方向<select aria-label="触发方向" value={direction} onChange={e=>setDirection(e.target.value)}>
       <option value="gte">价格 ≥ 参考价</option><option value="lte">价格 ≤ 参考价</option></select></label>}
     {converted&&'error' in converted&&<p role="alert">{converted.error}</p>}
     {plan&&<><strong>{plan.name} · {periodNames[plan.periods[0]]} · {plan.live?'盘中预览':'收盘确认'} · {plan.join==='all'?'全部满足':'任一满足'}</strong>
     <ul>{plan.rules.map((r,i)=><li key={i}>{r.period&&periodNames[r.period as PlanPeriod]} {ruleText(r)}</li>)}</ul>
     <p>启动后独立运行，修改或删除计划不会同步调整提醒。可在「我的提醒」管理。</p></>}
   </div>}
   {tab==='signals'&&<>
     <div className="watch-fields"><label>指标<select aria-label="指标" value={group} onChange={e=>{setGroup(e.target.value);setIndex(0)}}>{[...Object.keys(signalGroups),'自定义'].map(g=><option key={g}>{g}</option>)}</select></label>
       <label>K 线周期<select aria-label="K 线周期" value={period} onChange={e=>setPeriod(e.target.value as PlanPeriod)}>{Object.entries(periodNames).map(([p,label])=><option key={p} value={p}>{label}</option>)}</select></label></div>
     {signal?(group==='缠论'?['背驰 · 收盘锁定','买卖点 · 候选','买卖点 · 收盘锁定']:['触发信号']).map((title,section)=>(
       <fieldset key={title} className={group==='缠论'&&section>0?'watch-choices watch-chan':'watch-choices'}>
         <legend>{title}</legend><div>{signalGroups[group].map((s,i)=>{
           const chan=group==='缠论';
           if(chan && (/^(DIV|TREND|RANGE)_/.test(s.rule.left.line)?0:closeOnlyRule(s.rule)?2:1)!==section)return null;
           return <button type="button" key={s.label} aria-pressed={index===i} onClick={()=>setIndex(i)}>
             {chan?s.label.split(' · ')[0]:s.label}{index===i&&<Check size={14}/>}
           </button>;
         })}</div>
       </fieldset>
     )):
       <div className="watch-custom"><OperandEditor market={market} label="观察指标" value={custom.left} onChange={left=>setCustom({...custom,left})}/>
       <label>比较方式<select value={custom.op} onChange={e=>setCustom({...custom,op:e.target.value})}>{Object.entries(operators).map(([op,label])=><option key={op} value={op}>{label}</option>)}</select></label>
       <OperandEditor market={market} label="比较对象" value={custom.right} onChange={right=>setCustom({...custom,right})}/></div>}
     <p className="watch-summary">{periodNames[period]}{plan?.live?'盘中':'收盘'} · {signal?.detail||ruleText(custom)}</p>
   </>}
   {tab==='ai'&&<><label>描述提醒条件<textarea rows={3} maxLength={1200} value={instruction} disabled={!!busy} onChange={e=>{setInstruction(e.target.value);setDraft(null)}} placeholder="例如：15 分钟收盘出现 MACD 底部结构，且 KDJ 的 K 值低于 20 时提醒我"/></label>
     <button className="watch-generate" disabled={!aiBody} onClick={generate}>{busy==='ai'?'正在生成…':draft?'重新生成条件':'生成条件'}</button>
     {draft&&<div className="watch-summary"><strong>{draft.name}</strong><p>{draft.periods.map(p=>periodNames[p]).join('、')} · {draft.live?'盘中预览':'收盘确认'} · {draft.join==='all'?'全部满足':'任一满足'} · 最近 {draft.lookback} 根</p>
       <ul>{draft.rules.map((r,i)=><li key={i}>{ruleText(r)}</li>)}</ul></div>}</>}
   {tab!=='saved'&&<PushProfilePicker profiles={profiles} ids={pushIds} onChange={setPushIds} disabled={!!busy}/>}
   {tab!=='saved'&&<details className="watch-options"><summary>信号与重复提醒设置</summary>
     {tab==='signals'&&<label>确认时机<select disabled={closeOnly} value={plan?.live?'live':'close'} onChange={e=>setLive(e.target.value==='live')}><option value="close">收盘确认</option><option value="live">盘中预览</option></select></label>}
     <label>重复提醒<select value={eventMode} onChange={e=>setEventMode(e.target.value)}><option value="on_enter">进入条件时一次</option><option value="each_bar">每根命中 K 线一次</option></select></label>
   </details>}
   {tab==='saved'&&<><div className="watch-list-tools"><h3>本股提醒{!reading&&!readError&&<small> {items.length}</small>}</h3>
      <button type="button" className="watch-add" disabled={!!busy} onClick={()=>selectTab('signals')}><Plus size={15}/>新增提醒</button></div>
     {notice&&<p role="status" className="watch-feedback">{notice}</p>}
     {readError&&<p role="alert">{readError} <button onClick={()=>reload(n=>n+1)}>重新读取</button></p>}
     {reading&&!items.length&&<p role="status">正在读取提醒…</p>}
     {!reading&&!items.length&&!readError&&<p>这只股票还没有提醒。</p>}
     {items.map(m=>{
      const current=getMonitorState(m,market,clocks),result=getMonitorLastResult(m);
      const editOpen=editingTime===m.id||editingPush===m.id;
      return <article className="watch-item" key={m.id} aria-label={m.name}>
       <div className="watch-item-title"><h4>{m.name||m.plan.name}</h4><span className={'watch-state '+current.kind} title={current.detail}>{current.label}</span></div>
       <dl className="watch-facts"><dt>最近结果</dt><dd className={'watch-outcome '+result.tone}>{result.label}{result.time&&<time dateTime={new Date(result.time*1000).toISOString()}>{formatScanTime(result.time)} 北京时间</time>}</dd>
        <dt>检查设置</dt><dd>{m.plan.periods.map(p=>periodNames[p]).join('、')} · {timingText(m,market)}</dd>
        <dt>有效期</dt><dd>{validityLabel(m.validity)}</dd>
        <dt>通知推送</dt><dd>{pushSummary(m.push_channel_ids,profiles,m.push_channels)}</dd></dl>
       {m.last_error&&<small className="watch-error">{m.last_error}</small>}
       {deleting!==m.id&&!editOpen&&<div className="watch-item-actions">
        {current.kind!=='ended'&&<button disabled={!!busy} onClick={()=>void toggle(m)}>{m.enabled?<Pause size={13}/>:<Play size={13}/>} {m.enabled?'暂停':'恢复'}</button>}
        <button disabled={!!busy} onClick={()=>{setDeleting('');setEditingPush('');setEditingTime(m.id)}}>调整时间和有效期</button><button disabled={!!busy} onClick={()=>{setDeleting('');setEditingTime('');setEditingPush(m.id)}}>编辑推送</button>
        <button className="watch-delete" disabled={!!busy} onClick={()=>{setError('');setNotice('');setDeleting(m.id);setEditingTime('');setEditingPush('')}}><Trash2 size={13}/>删除</button></div>}
       {deleting===m.id&&<div className="watch-confirm" role="group" aria-label={'删除「'+m.name+'」'}>
        <strong>删除「{m.name}」？</strong><p>删除后停止后续检查，历史扫描记录保留。</p><div className="watch-item-actions">
         <button autoFocus disabled={!!busy} onClick={()=>{setError('');setDeleting('')}}>取消</button>
         <button className="watch-delete" disabled={!!busy} onClick={()=>void remove(m)}>{busy==='delete'?'删除中…':'确认删除'}</button></div></div>}
       {editingTime===m.id&&<EditMonitorTiming key={m.id} value={m} market={market} onClose={()=>setEditingTime('')}
        onSave={async values=>{await scannerApi('monitors/'+m.id,'PUT',values);reload(n=>n+1)}}/>}
       {editingPush===m.id&&<MonitorPushEditor key={m.id} monitor={m} profiles={profiles} onClose={()=>setEditingPush('')} onSaved={()=>reload(n=>n+1)}/>}
      </article>})}</>}
   {error&&<p role="alert" className="watch-error">{error}</p>}</div>
   {tab!=='saved'&&<footer><button type="button" disabled={!!busy} onClick={close}>取消</button><button className="watch-start" disabled={!canStart} onClick={start}>{busy==='save'?'正在启动…':'启动监控'}</button></footer>}
 </dialog>,document.body);
}

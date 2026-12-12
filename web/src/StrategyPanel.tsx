import {useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react';
import type {Indicator} from './indicators';
import './strategies.css';

import {catalog,initial,newIndicatorSource,importChart,lineOptions,armState,sourceParameters,strategyLifetimes,
 type Rule,type Source,type Config,type Group} from './strategyEditor';

const {names,lines,operators,periods,maximum}=catalog;
const clock=(v:number)=>new Date(v*1000).toLocaleString('zh-CN',{hour12:false});

function Conditions({label,group,onChange,options}:{label:string;group:Group;onChange:(g:Group)=>void;options:{value:string;label:string}[]}){
 const patch=(index:number,p:Partial<Rule>)=>onChange({...group,conditions:group.conditions.map((r,i)=>i===index?{...r,...p}:r)});
 return <section className="strategy-conditions"><div className="strategy-section-title"><h3>{label}条件</h3><select aria-label={label+'条件组合'} value={group.join} onChange={e=>onChange({...group,join:e.target.value as 'all'|'any'})}><option value="all">全部满足</option><option value="any">任一满足</option></select></div>
  <datalist id={'strategy-lines-'+label}>{options.map(o=><option key={o.value} value={o.value}>{o.label}</option>)}</datalist>
  {group.conditions.map((r,i)=><div className="strategy-condition" key={i}><input aria-label={`${label}左侧 ${i+1}`} list={'strategy-lines-'+label} value={r.left} onChange={e=>patch(i,{left:e.target.value})}/><select aria-label={`${label}比较 ${i+1}`} value={r.op} onChange={e=>patch(i,{op:e.target.value})}>{operators.map(([k,v])=><option key={k} value={k}>{v}</option>)}</select><input aria-label={`${label}右侧 ${i+1}`} list={'strategy-lines-'+label} value={r.right} placeholder="指标输出或数字" onChange={e=>patch(i,{right:e.target.value.trim()!==''&&Number.isFinite(Number(e.target.value))?Number(e.target.value):e.target.value})}/><button aria-label={`删除${label}条件 ${i+1}`} onClick={()=>onChange({...group,conditions:group.conditions.filter((_,n)=>n!==i)})}>×</button></div>)}
  <button disabled={group.conditions.length>=maximum} onClick={()=>onChange({...group,conditions:[...group.conditions,catalog.condition]})}>＋ 添加条件</button>{!group.conditions.length&&<small>该方向不触发</small>}
 </section>;
}

export default function StrategyPanel({symbol,period,mode,indicators,onClose,onOpenTrading}:{symbol:string;period:string;mode:string;indicators:Indicator[];onClose:()=>void;onOpenTrading:()=>void}){
 const [draft,setDraft]=useState<Config>(()=>initial(symbol,period,mode));
 const [items,setItems]=useState<any[]>([]),[events,setEvents]=useState<any[]>([]),[eventId,setEventId]=useState('');
 const [accounts,setAccounts]=useState<any[]>([]),[acc,setAcc]=useState(''),[tradeState,setTradeState]=useState<any>({});
 const [error,setError]=useState(''),[notice,setNotice]=useState(''),[busy,setBusy]=useState(false),[result,setResult]=useState<any>(null);
 const [newSource,setNewSource]=useState('EMA'),[armTarget,setArmTarget]=useState<any>(null),[armConfirm,setArmConfirm]=useState('');
 const [fields,setFields]=useState<Record<string,{raw:string;error?:string}>>({});
 const parametersError=draft.sources.map(s=>fields[s.id]?.error).find(Boolean);
 const revision=useRef(0),loadId=useRef(0);
 const api=async(path:string,body?:any,check?:()=>void)=>{
  let token='';if(body!==undefined){const auth=await fetch('/api/trade/auth').then(r=>r.json());if(!auth.authenticated)throw Error('请重新登录交易平台');token=auth.csrf}
  check?.();
  const r=await fetch('/api/trade/'+path,{method:body===undefined?'GET':'POST',headers:body===undefined?{}:{'Content-Type':'application/json','X-CSRF-Token':token},body:body===undefined?undefined:JSON.stringify(body)});
  const data=await r.json();if(!r.ok)throw Error(typeof data.detail==='string'?data.detail:'请求失败');return data;
 };
 const load=async()=>{
  const id=++loadId.current;
  const r=await api('strategies');if(id!==loadId.current)return;setItems(r.strategies);
  const a=await api('accounts');if(id!==loadId.current)return;setAccounts(a.accounts);
  const s=await api('state');if(id===loadId.current)setTradeState(s);
 };
 useEffect(()=>{
  let active=true;
  const refresh=()=>{if(document.hidden)return;load().catch(e=>{if(active)setError(e.message)})};
  refresh();const timer=setInterval(refresh,15000);
  document.addEventListener('visibilitychange',refresh);
  return()=>{active=false;loadId.current++;clearInterval(timer);document.removeEventListener('visibilitychange',refresh)};
 },[]);
 useEffect(()=>{if(!eventId)return;let active=true;const read=()=>api('strategies/events?id='+encodeURIComponent(eventId)).then(r=>{if(active)setEvents(r.events)}).catch(e=>{if(active)setError(e.message)});void read();const timer=setInterval(()=>{if(!document.hidden)void read()},15000);return()=>{active=false;clearInterval(timer)}},[eventId]);
 const perform=async(fn:()=>Promise<void>)=>{if(busy)return;setBusy(true);setError('');setNotice('');try{await fn()}catch(e){setError(e instanceof Error?e.message:String(e))}finally{setBusy(false)}};
 const invalidate=()=>{revision.current++;setResult(null);setNotice('')};
 const replaceDraft=(next:Config)=>{invalidate();setDraft(next);setFields({});setError('')};
 const patch=(p:Partial<Config>)=>{invalidate();setDraft(d=>({...d,...p}))};
 const execution=(p:Record<string,any>)=>patch({execution:{...draft.execution,...p}});
 const sourcePatch=(id:string,p:Partial<Source>)=>patch({sources:draft.sources.map(s=>s.id===id?{...s,...p}:s)});
 const editField=(s:Source,raw:string)=>{
  const field=sourceParameters(s.name,raw);
  setFields(prev=>({...prev,[s.id]:{raw,error:field.error}}));
  if(field.params)sourcePatch(s.id,{params:{...s.params,...field.params}});
  else invalidate();
 };
 const options=useMemo(()=>lineOptions(draft.sources,result?.series),[draft.sources,result]);
 const importSources=()=>{patch(importChart(indicators));setFields({});setNotice('已复制图表指标和参数。请选择输出线并添加买卖条件；之后图表修改不会悄悄改变已保存策略。')};
 const test=()=>perform(async()=>{
  if(parametersError)throw Error(parametersError);
  const captured=revision.current;
  setResult(null);
  try{
   const r=await api('strategies/test',draft);
   if(captured!==revision.current)return;
   setResult(r);setNotice('试算完成，仅检查最近已收线，不下单。可在输出列表核对指标数值。');
  }catch(e){if(captured===revision.current)throw e}
 });
 const save=()=>perform(async()=>{
  if(parametersError)throw Error(parametersError);
  const captured=revision.current;
  const r=await api('strategies/save',draft);
  if(captured===revision.current){
   replaceDraft({...r.config,id:r.id});setNotice('已保存到 NAS。修改策略后需重新启动监控，自动执行默认关闭。');
  }else{
   setDraft(d=>({...d,id:r.id}));setNotice('已保存提交时的版本，之后的编辑尚未保存。');
  }
  await load();
 });
 const [clockTick,tick]=useState(0);
 const grants=strategyLifetimes(items,armTarget,tradeState.unlock);
 useEffect(()=>{
  if(grants.next===null)return;
  const timer=setTimeout(()=>tick(n=>n+1),Math.max(1,Math.ceil(grants.next*1000-Date.now())));
  return()=>clearTimeout(timer);
 },[grants.next,clockTick]);
 const authorization=(pending:boolean)=>armState(grants.valid?armTarget?.id:undefined,acc,accounts,tradeState.unlock,armConfirm,pending);
 const arm=armTarget?authorization(busy):null;
 const latest=useRef<typeof authorization|null>(null);
 useLayoutEffect(()=>{latest.current=authorization;return()=>{latest.current=null}});
 useEffect(()=>{
  if(armTarget&&!grants.valid){setArmTarget(null);setError('策略已变更，请重新核对后再授权')}
  if(!arm?.confirmed)setArmConfirm('');
 },[armTarget,grants.valid,arm?.confirmed]);
 const enable=()=>perform(async()=>{
  const current=authorization(false);
  const check=()=>{
   const live=latest.current?.(false);
   if(!live?.request||live.consent!==current.consent)throw Error('授权条件已变化，请重新核对账户与解锁状态');
  };
  check();
  await api('strategies/arm',current.request,check);
  setArmTarget(null);await load();
 });
 return <section className="strategy-panel" aria-label="自定义策略"><div className="strategy-title"><div><h2>自定义策略</h2><p>指标条件 → 收线确认 → 记录信号 / 限时执行</p></div><button onClick={onOpenTrading}>账户与解锁</button><button aria-label="关闭策略编辑器" onClick={onClose}>关闭</button></div>
  {error&&<div role="alert" className="strategy-error">{error}</div>}{notice&&<div role="status" className="strategy-notice">{notice}</div>}
  <div className="strategy-list">{items.map(item=><article key={item.id}><div><strong>{item.config.name}</strong><small>{item.config.symbol} · {item.config.period} · {item.enabled?'后台监控':'已暂停'} · {grants.active.includes(item.id)?`自动执行至 ${clock(item.arm.expires)}`:'仅记录信号'}</small><p>{item.status}</p></div><div className="strategy-row-actions"><button disabled={busy} onClick={()=>{replaceDraft({...item.config,id:item.id})}}>编辑</button><button disabled={busy} onClick={()=>perform(async()=>{await api('strategies/start',{id:item.id,enabled:!item.enabled});await load()})}>{item.enabled?'暂停监控':'启动监控'}</button><button disabled={busy||!item.enabled} onClick={()=>grants.active.includes(item.id)?perform(async()=>{await api('strategies/disarm',{id:item.id});await load()}):(setArmTarget(item),setArmConfirm(''))}>{grants.active.includes(item.id)?'关闭自动执行':'启用自动执行…'}</button><button onClick={()=>{setEventId(item.id);setEvents([])}}>记录</button><button disabled={busy} onClick={()=>perform(async()=>{if(!confirm('删除此策略并停止监控？已提交订单不会撤销。'))return;await api('strategies/delete',{id:item.id});if(eventId===item.id){setEventId('');setEvents([])}await load()})}>删除</button></div></article>)}{!items.length&&<p>还没有策略。先配置并试算，再保存和启动监控。</p>}</div>
  <div className="strategy-section-title"><h3>{draft.id?'编辑策略':'新建策略'}</h3><button disabled={busy} onClick={()=>replaceDraft(initial(symbol,period,mode))}>新建 / 带入当前图表</button></div>
  <div className="strategy-fields"><label>名称<input aria-label="策略名称" value={draft.name} onChange={e=>patch({name:e.target.value})}/></label><label>股票<input aria-label="策略股票" value={draft.symbol} onChange={e=>patch({symbol:e.target.value.toUpperCase()})}/></label><label>收线周期<select aria-label="策略周期" value={draft.period} onChange={e=>patch({period:e.target.value})}>{periods.map(p=><option key={p}>{p}</option>)}</select></label><label>计算行情时段<select aria-label="策略行情时段" value={draft.mode} onChange={e=>patch({mode:e.target.value})}><option value="regular">仅常规</option><option value="extended">盘前 + 盘中 + 盘后</option><option value="all">含隔夜全时段</option></select></label></div>
  <div className="strategy-section-title"><h3>指标源</h3><button disabled={busy} onClick={()=>perform(async()=>importSources())}>引用当前图表指标</button></div>
  <p className="strategy-help">输出写为“源ID:线名”，例如 vwap:main；也可选 close（收盘价）或输入数字。Python 指标输出买入信号 0/1 时，可设为“上穿 0”。参数为保存时的快照。</p>
  <div className="strategy-sources">{draft.sources.map(s=><details key={(draft.id||"new")+s.id}><summary><strong>{s.title||s.name}</strong><span>{s.id} · {lines[s.name]?.join(' / ')||'Python 输出线'}</span></summary><div className="strategy-source-body"><button onClick={()=>patch({sources:draft.sources.filter(x=>x.id!==s.id)})}>移除指标源</button>{s.name==='PYTHON'?<><label>Python 指标代码<textarea aria-label={s.id+' Python 代码'} value={s.params.code||''} onChange={e=>sourcePatch(s.id,{params:{...s.params,code:e.target.value}})} spellCheck={false}/></label><label>参数 JSON<input aria-label={s.id+' Python 参数'} value={fields[s.id]?.raw??JSON.stringify(s.params.inputs||{})} onChange={e=>editField(s,e.target.value)}/></label></>:s.name==='VWAP'?<label>VWAP 重置<select value={s.params.reset||'session'} onChange={e=>sourcePatch(s.id,{params:{...s.params,reset:e.target.value}})}><option value="session">每个交易时段</option><option value="day">每交易日</option><option value="never">不重置（依赖历史窗口起点）</option></select></label>:s.name==='BBI'?<label>BBI 周期<input aria-label={s.id+' BBI 周期'} value={fields[s.id]?.raw??(s.params.periods||catalog.bbi).join(',')} onChange={e=>editField(s,e.target.value)}/></label>:<div className="strategy-fields">{(s.name==='MACD'?['fast','slow','signal']:['period']).map((key,i)=><label key={key}>{key}<input aria-label={s.id+' '+key} type="number" min="1" max="500" value={s.params[key]??(s.name==='MACD'?[12,26,9][i]:14)} onChange={e=>sourcePatch(s.id,{params:{...s.params,[key]:Number(e.target.value)}})}/></label>)}</div>}</div></details>)}</div>
  <div className="strategy-add"><select aria-label="新增策略指标" value={newSource} onChange={e=>setNewSource(e.target.value)}>{names.map(n=><option key={n}>{n}</option>)}</select><button disabled={draft.sources.length>=maximum} onClick={()=>patch({sources:[...draft.sources,newIndicatorSource(newSource,'s'+Date.now().toString(36))]})}>＋ 指标源</button></div>
  <div className="strategy-condition-grid"><Conditions label="买入" group={draft.buy} onChange={buy=>patch({buy})} options={options}/><Conditions label="卖出" group={draft.sell} onChange={sell=>patch({sell})} options={options}/></div>
  <label className="strategy-check"><input type="checkbox" checked={draft.cross_session} onChange={e=>patch({cross_session:e.target.checked})}/>允许跨交易时段判断上穿 / 下穿（默认关闭，避免 VWAP 重置跳变）</label>
  <details className="strategy-execution"><summary>触发后的交易配置 · 当前默认仅监控</summary><div className="strategy-fields"><label>买入整股<input aria-label="策略买入股数" type="number" min="1" value={draft.execution.qty} onChange={e=>execution({qty:Number(e.target.value)})}/></label><label>卖出可卖持仓 %<input type="number" min="1" max="100" value={draft.execution.sell_percent} onChange={e=>execution({sell_percent:Number(e.target.value)})}/></label><label>订单交易时段<select value={draft.execution.session} onChange={e=>execution({session:e.target.value,protection:null})}><option value="RTH">常规 RTH</option></select></label><label>限价偏移 %<input type="number" min="0" max="2" step="0.01" value={draft.execution.offset_percent} onChange={e=>execution({offset_percent:Number(e.target.value)})}/></label><label>偏离信号价上限 %<input type="number" min="0.01" max="5" step="0.1" value={draft.execution.max_deviation} onChange={e=>execution({max_deviation:Number(e.target.value)})}/></label><label>每次授权最多执行<input type="number" min="1" max="10" value={draft.execution.max_executions} onChange={e=>execution({max_executions:Number(e.target.value)})}/></label></div><label className="strategy-check"><input type="checkbox" checked={draft.execution.flat_only} onChange={e=>execution({flat_only:e.target.checked})}/>空仓才买入；已有未结束订单时暂停本次操作</label><label className="strategy-check"><input type="checkbox" checked={!!draft.execution.protection} disabled={draft.execution.session!=='RTH'} onChange={e=>execution({protection:e.target.checked?catalog.protection:null})}/>买入成交后跟进止损（仅实盘 RTH）</label>{draft.execution.protection&&<div className="strategy-fields"><label>止损 %<input type="number" min="0.1" max="99" step="0.1" value={draft.execution.protection.percent} onChange={e=>execution({protection:{...draft.execution.protection,percent:Number(e.target.value)}})}/></label><label>止损类型<select value={draft.execution.protection.mode} onChange={e=>execution({protection:{...draft.execution.protection,mode:e.target.value}})}><option value="STOP">止损市价</option><option value="STOP_LIMIT">止损限价</option></select></label><label>美元容限<input type="number" min="0" step="0.01" value={draft.execution.protection.tolerance} onChange={e=>execution({protection:{...draft.execution.protection,tolerance:Number(e.target.value)}})}/></label></div>}<p className="strategy-help">使用限价 DAY 单：买价向上、卖价向下偏移，并限制距信号收盘价的距离；不保证成交。未开启成交后止损时，买入不会自动附加止损。跟进止损复用现有 NAS 功能，非券商原生附加单，存在成交后的未保护时间；交易锁定或授权到期会暂停跟进。</p></details>
  {parametersError&&<p className="strategy-error">{parametersError}</p>}<div className="strategy-row-actions"><button disabled={busy||!!parametersError} onClick={test}>{busy?'处理中…':'试算最近收线 · 不下单'}</button><button className="strategy-primary" disabled={busy||!!parametersError} onClick={save}>保存策略</button></div>
  {result&&<div className="strategy-result"><strong>{result.stale?'缓存试算（不可据此自动交易）':'最近已完成 K 线'} · {clock(result.bar_time)}</strong><p>买入：{result.buy?'满足':'未满足'} · 卖出：{result.sell?'满足':'未满足'} · {result.closed_count} 根已完成 K 线</p><div>{Object.entries(result.latest_values||{}).map(([k,v])=><span key={k}>{k} <b>{v==null?'预热不足':Number(v).toFixed(4)}</b></span>)}</div></div>}
  {eventId&&<div className="strategy-events"><h3>运行记录</h3>{events.map(e=><details key={e.id}><summary><time>{clock(e.created)}</time><strong>{e.kind}</strong><span>{e.message}</span></summary><pre>{JSON.stringify(e.detail,null,2)}</pre></details>)}{!events.length&&<p>还没有运行记录。</p>}</div>}
  <p className="strategy-help">只判断已完成的分钟 K 线；最后不足一个完整周期的时段 K 线会保守延后判断。后台约 15 秒一轮，按任务耗时顺延。关闭编辑器和网页不会停止已启动的监控；请点“暂停监控”。启动时不追历史信号，断线错过的信号不补单。监控可选全时段，自动下单首版仅常规时段 RTH。第一版每条策略一个股票和周期，最多 8 个监控；不含回测、跨周期组合和自动做空。</p>
  {armTarget&&<div className="strategy-arm-backdrop"><section role="dialog" aria-modal="true" aria-label="授权策略自动执行" className="strategy-arm"><h3>授权自动执行 · {armTarget.config.name}</h3><p>{armTarget.config.symbol} · {armTarget.config.period} · 限价 DAY · {armTarget.config.execution.session}<br/>买入 {armTarget.config.execution.qty} 股 / 卖出可卖持仓 {armTarget.config.execution.sell_percent}%<br/>最多 {armTarget.config.execution.max_executions} 次，最长 10 分钟，并受实盘解锁剩余时间限制。</p><label>账户<select aria-label="策略执行账户" disabled={busy} value={acc} onChange={e=>{setAcc(e.target.value);setArmConfirm('')}}><option value="">选择账户</option>{accounts.map(a=><option key={a.acc_id} value={a.acc_id}>{a.trd_env==='REAL'?'实盘 · 真实资金':'模拟'} · 尾号 {a.acc_id.slice(-4)}</option>)}</select></label>{arm?.locked&&<p className="strategy-error">请先在下方交易面板手动解锁此实盘账户，再重新打开此授权窗口。</p>}<label className="strategy-check"><input aria-label="确认策略后台自动下单" type="checkbox" disabled={busy||!arm?.consent} checked={!!arm?.confirmed} onChange={e=>setArmConfirm(e.target.checked?arm?.consent||'':'')}/>我确认关闭网页后仍可能自动提交订单；锁定、退出或到期停止新单，已提交订单继续有效。</label><div className="strategy-row-actions"><button disabled={busy} onClick={()=>setArmTarget(null)}>取消</button><button className="strategy-primary" disabled={!arm?.request} onClick={enable}>确认限时启用</button></div></section></div>}
 </section>;
}

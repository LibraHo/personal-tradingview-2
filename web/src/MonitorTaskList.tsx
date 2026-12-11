import {useEffect,useId,useRef,useState,type ReactNode} from 'react';
import {ArrowDown,ArrowUp,ChevronLeft,ChevronRight,ClipboardList,Pause,Play,Plus,Search,Trash2,X} from 'lucide-react';
import {EditMonitorTiming,timingText,useMarketClocks,type Timing} from './MonitorTiming';
import {scheduleLabel,validityLabel,type MonitorMarket} from './monitorSessions';
import {getMonitorState,getMonitorLastResult,type MonitorExecution} from './monitorTaskStatus';
import {MonitorPushEditor,pushSummary,type usePushProfiles} from './MonitorPushProfiles';
import {formatScanTime} from './ScanJobHistory';
import {scannerApi} from './scannerClient';
import type {Rule} from './scanner';
import './monitor-task-list.css';

export function TaskDialog({title,children,onClose,busy=false,small=false}:{title:string;children:ReactNode;onClose:()=>void;busy?:boolean;small?:boolean}){
 const dialog=useRef<HTMLDialogElement>(null);
 const titleId=useId();
 useEffect(()=>{const el=dialog.current;if(!el)return;el.showModal();return ()=>el.close()},[]);
 return <dialog ref={dialog} className={'monitor-task-dialog'+(small?' compact':'')} aria-labelledby={titleId}
  onCancel={event=>{event.preventDefault();if(!busy)onClose()}}>
  <header><h2 id={titleId}>{title}</h2><button type="button" aria-label="关闭窗口" disabled={busy} onClick={onClose}><X size={17}/></button></header>
  {children}
 </dialog>;
}
type PlanScope={market?:string;kind?:string;selection?:string;symbols?:string[];groups?:string[]};
type Task=Timing&MonitorExecution&{
 id:string;name:string;enabled:boolean;plan:{name?:string;scope?:PlanScope;periods:string[];rules:Rule[];live?:boolean;join?:string};
 event_mode:string;push_channel_ids?:string[];push_channels?:number;last_job?:string;last_run?:number;last_status?:string;last_error?:string;
 active_job?:{id:string;status:string;done:number;total:number}|null;
 last_completed_job?:{id:string;status:string;done:number;total:number;matched_count:number;failure_count:number;finished:number}|null;
};
function describeScope(scope:PlanScope={},groups:{id:string;name:string}[],names:Record<string,string>){
 const codes=scope.symbols||[];
 if(codes.length)return codes.map(code=>names[code]&&names[code]!==code?names[code]+' '+code:code).join('、');
 if(scope.groups?.length)return scope.groups.map(id=>groups.find(g=>g.id===id||g.id===id.replace(/^(CN|US):/,''))?.name||id).join('、');
 return scope.kind==='favorites'?'雷达收藏':'全部自选';
}
type Filter='all'|'enabled'|'paused'|'ended'|'issue';
type Sort='name'|'state'|'last';
const perPage=20;
export default function MonitorTaskList({tasks,newestId,loaded,loadError,onRetry,onAdd,onRefresh,onMessage,onJob,onHistory,groups,names,taskMarket,formatRule,periodName,profiles}:{
 tasks:Task[];newestId:string;loaded:boolean;loadError:string;onRetry:()=>void;onAdd:()=>void;onRefresh:()=>Promise<void>;onMessage:(message:string)=>void;onJob:(id:string)=>void;onHistory:(id:string,name:string)=>void;
 groups:{id:string;name:string}[];names:Record<string,string>;taskMarket:(plan:Task['plan'])=>MonitorMarket;formatRule:(r:Rule)=>string;periodName:(p:string)=>string;profiles:ReturnType<typeof usePushProfiles>
}){
 const clocks=useMarketClocks();
 const [query,setQuery]=useState(''),[filter,setFilter]=useState<Filter>('all'),[page,setPage]=useState(0);
 const [sort,setSort]=useState<{key:Sort;ascending:boolean}|null>(null);
 const [panel,setPanel]=useState<{id:string;view:'detail'|'timing'|'push'|'delete'}|null>(null);
 const [pending,setPending]=useState(''),lock=useRef(false),[error,setError]=useState('');
 const selected=tasks.find(t=>t.id===panel?.id);
 function close(){setPanel(null);setError('')}
 function show(id:string,view:NonNullable<typeof panel>['view']){setError('');setPanel({id,view})}
 async function change(task:Task,operation:'pause'|'start'|'delete'){
  if(lock.current)return;
  lock.current=true;setPending(task.id);setError('');
  try{
   if(operation==='delete')await scannerApi('monitors/'+task.id,'DELETE');
   else await scannerApi('monitors/'+task.id+'/'+operation,'POST');
   close();onMessage('已'+({delete:'删除',pause:'暂停',start:'恢复'}[operation])+'监控「'+task.name+'」');
   await onRefresh();
  }catch(e){setError((e as Error).message)}finally{lock.current=false;setPending('')}
 }
 const items=tasks.map(task=>({task,scope:describeScope(task.plan.scope,groups,names),state:getMonitorState(task,taskMarket(task.plan),clocks),last:getMonitorLastResult(task)}));
 const filters:{key:Filter;label:string;count:number}[]=[
  {key:'all',label:'全部',count:items.length},{key:'enabled',label:'已启用',count:items.filter(x=>x.task.enabled).length},
  {key:'paused',label:'已暂停',count:items.filter(x=>!x.task.enabled&&x.state.kind!=='ended').length},{key:'ended',label:'已失效',count:items.filter(x=>x.state.kind==='ended').length},{key:'issue',label:'最近异常',count:items.filter(x=>['warning','error'].includes(x.last.tone)).length}
 ];
 const term=query.trim().toLocaleLowerCase();
 const matching=items.filter(({task,scope,last,state})=>(filter==='all'||filter==='enabled'&&task.enabled||filter==='paused'&&!task.enabled&&state.kind!=='ended'||filter==='ended'&&state.kind==='ended'||filter==='issue'&&['warning','error'].includes(last.tone))&&
  (!term||(task.name+' '+scope+' '+(task.plan.name||'')).toLocaleLowerCase().includes(term)));
 if(sort)matching.sort((a,b)=>{
  const cmp=sort.key==='last'?(a.last.time||0)-(b.last.time||0):(sort.key==='name'?a.task.name:a.state.label).localeCompare(sort.key==='name'?b.task.name:b.state.label,'zh-CN',{numeric:true});
  return sort.ascending?cmp:-cmp;
 });
 if(!sort&&newestId){
  const index=matching.findIndex(item=>item.task.id===newestId);
  if(index>0)matching.unshift(...matching.splice(index,1));
 }
 const currentPage=Math.min(page,Math.max(0,Math.ceil(matching.length/perPage)-1));
 function sortedHeading(key:Sort,title:string){
  const active=sort?.key===key;
  return <th scope="col" aria-sort={active?(sort.ascending?'ascending':'descending'):'none'}><button type="button" onClick={()=>{
   setSort({key,ascending:active?!sort.ascending:key!=='last'});setPage(0)
  }}>{title}{active&&(sort.ascending?<ArrowUp size={12}/>:<ArrowDown size={12}/>)}</button></th>
 }
 return <section className="review-history monitor-task-list" aria-label="后台监控面板">
  <div className="mt-heading"><div><h2>监控任务</h2>{loaded&&<span>{tasks.length} 个</span>}</div><button className="mt-add" onClick={onAdd}><Plus size={16}/>新增监控</button></div>
  {loadError&&<div className="review-error" role="alert">任务列表读取失败 · {loadError}<button onClick={onRetry}>重试</button></div>}
  {error&&!panel&&<p className="review-error" role="alert">{error}</p>}
  {!loaded?(loadError?null:<p className="review-loading" role="status">正在读取监控任务…</p>):tasks.length===0?<div className="mt-empty"><ClipboardList aria-hidden="true"/><h3>当前市场暂无监控任务</h3><p>点击「新增监控」选择条件和执行时间。</p></div>:<>
   <div className="mt-toolbar"><div className="mt-filters" role="group" aria-label="筛选监控任务">{filters.map(f=><button key={f.key} aria-pressed={f.key===filter} onClick={()=>{setFilter(f.key);setPage(0)}}>{f.label}<span>{f.count}</span></button>)}</div>
    <label className="mt-search"><Search size={15}/><input type="search" aria-label="搜索监控任务" placeholder="搜索任务、代码或范围" value={query} onChange={e=>{setQuery(e.target.value);setPage(0)}}/></label></div>
   {matching.length===0?<div className="mt-empty"><h3>没有符合筛选条件的任务</h3><button onClick={()=>{setFilter('all');setQuery('');setPage(0)}}>清除筛选</button></div>:
   <table aria-label="监控任务列表" className="market-table mt-table"><thead><tr>{sortedHeading('name','任务 / 范围')}{sortedHeading('state','当前状态')}{sortedHeading('last','最近结果')}<th scope="col">操作</th></tr></thead>
    <tbody>{matching.slice(currentPage*perPage,(currentPage+1)*perPage).map(({task,scope,state,last})=><tr key={task.id}>
     <td className="mt-name"><button onClick={()=>show(task.id,'detail')}>{task.name}</button><small title={scope}>{scope}</small></td>
     <td className="mt-current" data-label="当前状态"><span className={'mt-state '+state.kind}><i/>{state.label}</span><small>{state.detail|| (task.schedule?'北京 '+scheduleLabel(task.schedule):'每 '+(task.interval_seconds%60===0?task.interval_seconds/60+' 分钟':task.interval_seconds+' 秒'))}</small><small>{validityLabel(task.validity)}</small></td>
     <td className={'mt-result '+last.tone} data-label="最近结果">{last.jobId?<button onClick={()=>onJob(last.jobId!)}>{last.label}</button>:<span>{last.label}</span>}{last.time&&<small title={formatScanTime(last.time)+' 北京时间'}>{formatScanTime(last.time)}</small>}</td>
     <td className="mt-actions"><div className="mt-action-buttons">
      <button onClick={()=>onHistory(task.id,task.name)}>扫描记录</button>
      <button onClick={()=>show(task.id,'detail')}>详情</button>
      {state.kind!=='ended'&&<button disabled={!!pending} onClick={()=>void change(task,task.enabled?'pause':'start')}>{task.enabled?<Pause size={13}/>:<Play size={13}/>} {task.enabled?'暂停':'恢复'}</button>}
      <button className="mt-remove" disabled={!!pending} onClick={()=>show(task.id,'delete')}><Trash2 size={13}/>删除</button>
     </div></td>
    </tr>)}</tbody></table>}
   {matching.length>perPage&&<div className="mt-paging"><small>第 {currentPage*perPage+1}–{Math.min((currentPage+1)*perPage,matching.length)} 个，共 {matching.length} 个</small><button aria-label="上一页任务" disabled={currentPage===0} onClick={()=>setPage(currentPage-1)}><ChevronLeft size={16}/></button><button aria-label="下一页任务" disabled={(currentPage+1)*perPage>=matching.length} onClick={()=>setPage(currentPage+1)}><ChevronRight size={16}/></button></div>}
  </>}
  {selected&&panel&&<TaskDialog small={panel.view==='delete'} busy={!!pending} title={panel.view==='delete'?'删除监控':panel.view==='timing'?'调整执行时间':panel.view==='push'?'编辑推送':'任务详情'} onClose={close}>
   {panel.view==='delete'?<div className="mt-dialog-body"><p className="mt-delete-copy">删除「<strong>{selected.name}</strong>」？</p><p>后续定时检查会停止。已产生的扫描记录可在「扫描记录」查看。</p>
    <div className="mt-dialog-actions"><button autoFocus disabled={!!pending} onClick={close}>取消</button><button className="mt-delete-confirm" disabled={!!pending} onClick={()=>void change(selected,'delete')}>{pending?'正在删除…':'确认删除'}</button></div></div>:
    panel.view==='timing'?<EditMonitorTiming value={selected} market={taskMarket(selected.plan)} onClose={()=>show(selected.id,'detail')} onSave={async values=>{await scannerApi('monitors/'+selected.id,'PUT',values);await onRefresh()}}/>:
    panel.view==='push'?<MonitorPushEditor profiles={profiles} monitor={selected} onClose={()=>show(selected.id,'detail')} onSaved={()=>{void onRefresh().catch(e=>setError(e.message))}}/>:
    <div className="mt-dialog-body"><h3>{selected.name}</h3>
     <dl className="mt-fields"><dt>监控范围</dt><dd>{describeScope(selected.plan.scope,groups,names)}</dd>
      <dt>监控条件</dt><dd>{selected.plan.periods.map(periodName).join('、')} · {selected.plan.join==='any'?'任一条件命中':'全部条件命中'} · {selected.plan.live?'含盘中预览':'收盘确认'}<ul>{selected.plan.rules.map((r,i)=><li key={i}>{formatRule(r)}</li>)}</ul></dd>
      <dt>检查时间</dt><dd>{timingText(selected,taskMarket(selected.plan))}</dd>
      <dt>有效期</dt><dd>{validityLabel(selected.validity)}<button onClick={()=>show(selected.id,'timing')}>调整时间和有效期</button></dd>
      <dt>通知推送</dt><dd>{pushSummary(selected.push_channel_ids,profiles,selected.push_channels)} · {selected.event_mode==='each_bar'?'每根命中一次':'进入条件时一次'}<button onClick={()=>show(selected.id,'push')}>编辑推送</button></dd>
     </dl>{selected.last_error&&<p className="review-error">上次异常 · {selected.last_error}</p>}
     {selected.active_job&&<button onClick={()=>{close();onJob(selected.active_job!.id)}}>查看本次检查</button>}</div>}
   {error&&<p role="alert" className="review-error">{error}</p>}
  </TaskDialog>}
 </section>
}

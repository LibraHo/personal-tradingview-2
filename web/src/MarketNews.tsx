import {createContext,useEffect,useRef,useState} from 'react';
import {X,RefreshCw,ChartCandlestick,ChevronDown} from 'lucide-react';
import './marketNews.css';

type Result={result:{tone?:string;status?:string;impact?:string;comparison?:string;verify?:string}};
export type Story={symbol:string;name:string;id:number;title:string;day:string;anchor?:string;kind:string;topic:string;important:boolean;
 financials?:{period_text?:string;eps_actual?:number;revenue_actual?:number};
 links?:{title:string;source:string;url:string}[];interpretation?:Result;insights?:Result[];moves?:Record<string,{from:string;to:string;stock:number;index:number;excess:number}>};
type Snapshot={as_of:string;revision:number;groups:{name:string;symbols:string[]}[];events:Story[];names:Record<string,string>;
 desk:{plans:{symbol:string;status:string;period:string;side:string;updated_at:string}[]};checks:{symbol:string;events:number[];upcoming:number[];updated_at:string}[]};
type Status={auto:boolean;running?:string;batch:boolean;queued:boolean;error?:string;revision:number};
export type FocusStory=Pick<Story,'symbol'|'day'|'title'>;
export const NewsFocus=createContext<FocusStory|null>(null);

export function Performance({item}:{item:Story}){
 const [days,choose]=useState(()=>[5,3,1].find(n=>item.moves?.[n])??5);
 const move=item.moves?.[days];
 return <div className="news-performance"><div><strong>事件后表现</strong>{[1,3,5].map(n=><button key={n} onClick={()=>choose(n)} aria-pressed={n===days}>{n===1?'首日':n+' 日'}</button>)}</div>
 {move?<><div>{[['个股',move.stock],['上证',move.index],['相对',move.excess]].map(([label,v])=><span key={label}>{label} <b style={{color:Number(v)>0?'var(--market-up)':Number(v)<0?'var(--market-down)':undefined}}>{typeof v==='number'?(v>0?'+':'')+v.toFixed(2)+(label==='相对'?' 个百分点':'%'):'—'}</b></span>)}</div><small>{move.from} 至 {move.to} · 收盘价</small></>:<small>暂无完整的 {days} 个交易日数据</small>}</div>
}
export function Details({item}:{item:Story}){
 return <div className="news-detail">
 {[...(item.insights??[]),...(item.interpretation?[item.interpretation]:[])].map(({result:r},i)=><div key={i} className="news-interpret">
  <b>AI {r.status||'解读'} · {r.tone}</b><p>{r.impact}</p>{r.comparison&&<p>{r.comparison}</p>}{r.verify&&<p>待核实 · {r.verify}</p>}</div>)}
 {item.financials&&<p>{item.financials.period_text}
  {typeof item.financials.eps_actual==='number'&&' · 每股收益 '+item.financials.eps_actual.toFixed(2)+' 元'}
  {typeof item.financials.revenue_actual==='number'&&' · 营收 '+(item.financials.revenue_actual/1e8).toFixed(2)+' 亿'}</p>}
 <Performance key={item.symbol+item.day+item.title} item={item}/>
 <div className="news-links">{item.links?.filter(l=>/^https?:\/\//i.test(l.url)).map((l,i)=><a key={i} href={l.url} target="_blank" rel="noreferrer" title={l.title}>{l.source||'原文'} ↗</a>)}</div>
 </div>
}

type Props={plans?:boolean;symbol:string;onLocate:(item:Story)=>void;close?:()=>void;refresh?:number};
export default function MarketNews({plans,symbol,onLocate,close,refresh}:Props){
 const [data,show]=useState<Snapshot>(),[status,setStatus]=useState<Status>(),[collect,collecting]=useState(false);
 const [filter,setFilter]=useState(plans?'all':'important'),[scope,group]=useState(''),[days,range]=useState(7);
 const [selected,select]=useState(''),[limit,more]=useState(35),[search,find]=useState(''),[drafts,include]=useState(false);
 const [error,report]=useState(''),[counter,reload]=useState(0),[working,setWorking]=useState(false);
 const [reviewed,mark]=useState(0);
 const loadedRevision=useRef<number>(-1);
 const busy=!!(status?.running||status?.batch||status?.queued);
 useEffect(()=>{
  const ctrl=new AbortController();
  async function read(path:string){
   const response=await fetch('/api/news/'+path,{cache:'no-store',signal:ctrl.signal});
   if(!response.ok)throw Error('无法读取新闻缓存');
   return response.json()
  }
  let polling=false;
  async function load(first=false){
   if(polling||document.hidden)return;
   polling=true;
   try{
    const [ai,h]=await Promise.all([read('analysis/status'),read('health')]);
    const snapshot=first||ai.revision!==loadedRevision.current?await read('snapshot'):undefined;
    if(ctrl.signal.aborted)return;
    setStatus(ai);collecting(['collect','trial'].includes(h.mode));
    if(snapshot){loadedRevision.current=snapshot.revision;show(snapshot)}
   }catch{if(!ctrl.signal.aborted)report('新闻读取失败，请刷新重试')}finally{polling=false}
  }
  void load(true);
  const timer=setInterval(()=>void load(),busy?4000:60000);
  const visible=()=>void load(false);
  document.addEventListener('visibilitychange',visible);
  return()=>{ctrl.abort();clearInterval(timer);document.removeEventListener('visibilitychange',visible)}
 },[counter,refresh,busy]);
 useEffect(()=>{more(35);select('')},[filter,scope,search,days,drafts]);
 useEffect(()=>{if(!close)return;const key=(e:KeyboardEvent)=>{if(e.key==='Escape')close()};window.addEventListener('keydown',key);return()=>window.removeEventListener('keydown',key)},[close]);
 async function command(cmd:string,item?:Story,api='analysis'){
  if(working||!data)return;
  setWorking(true);report('');
  try{
   const resp=await fetch('/api/news/'+api+(item?'?id='+item.id+'&revision='+data.revision:''),{method:'POST',
    headers:api==='collection'?{'X-Market-Collector':cmd}:{'X-Market-Analysis':cmd}});
   if(!resp.ok)throw Error();
   reload(n=>n+1)
  }catch{report('操作未完成，请刷新并检查新闻采集或 AI 连接')}finally{setWorking(false)}
 }
 const active=data?.desk?.plans?.filter(p=>p.status==='active'||drafts&&p.status==='draft')??[];
 const codes=new Set(active.map(p=>p.symbol));
 const checks=(e:Story)=>(data?.checks||[]).filter(p=>p.symbol===e.symbol&&(p.events.includes(e.id)||p.upcoming.includes(e.id)));
 const reviewKey=(e:Story)=>'nas-review-news:'+JSON.stringify([e.symbol,e.day,e.title,checks(e).map(p=>p.updated_at).sort()]);
 const read=(e:Story)=>{try{return !!localStorage.getItem(reviewKey(e))}catch{return false}};
 const now=data?.as_of?.slice(0,10)||'';
 const since=now?new Date(Date.parse(now)-(days-1)*86400000).toISOString().slice(0,10):'';
 const members=scope.startsWith('g')?new Set(data?.groups[Number(scope.slice(1))]?.symbols):null;
 const pool=(data?.events||[]).filter(e=>(!plans||codes.has(e.symbol)&&e.day>=since&&(e.day<=now||checks(e).length))
  &&(!scope||(members?members.has(e.symbol):e.symbol===scope))
  &&(!search||[e.symbol,e.name,e.title].join(' ').toLowerCase().includes(search.trim().toLowerCase())));
 const unreviewed=(e:Story)=>checks(e).length&&!read(e);
 const list=pool.filter(e=>filter==='all'||filter==='important'&&e.important||filter==='review'&&unreviewed(e)||filter==='risk'&&e.topic==='风险'||filter===e.kind);
 const options=plans?[['all','全部'],['review','待复核 '+pool.filter(unreviewed).length],['important','重要'],['EARNINGS','财报']]:[['important','重要'],['all','全部'],['NOTICE','公告'],['EARNINGS','财报'],['risk','风险']];
 return <section className={'market-news '+(plans?'plan-news':'news-drawer')} aria-label={plans?'计划快讯':'新闻中心'}>
  <div className="news-title"><strong>{plans?'计划快讯':'新闻中心'}</strong><small>{plans?'执行中 '+active.filter(p=>p.status==='active').length+' 个计划':'A 股 · 自选行情'}</small>
   <button aria-label="刷新新闻" onClick={()=>{report('');reload(n=>n+1)}}><RefreshCw size={15}/></button>
   {close&&<button aria-label="关闭新闻中心" onClick={close}><X size={17}/></button>}</div>
  <div className="news-tools">
   <select aria-label="新闻范围" value={scope} onChange={e=>group(e.target.value)}>
    <option value="">{plans?'全部计划标的':'全部自选'}</option>
    {plans?[...codes].map(c=><option key={c} value={c}>{data?.names[c]||c}</option>):<>
    {!symbol.startsWith('US.')&&<option value={symbol}>当前 · {data?.names[symbol]||symbol}</option>}
    {data?.groups.map((g,i)=><option key={i} value={'g'+i}>{g.name}</option>)}</>}
   </select>
   {plans?<select aria-label="计划新闻时间" value={days} onChange={e=>range(+e.target.value)}>{[1,3,7,14,30].map(d=><option key={d} value={d}>近 {d} 天</option>)}</select>:<input type="search" aria-label="搜索新闻" placeholder="名称、代码或新闻" value={search} onChange={e=>find(e.target.value)}/>}
  </div>
  <div className="news-filters">{options.map(([k,v])=><button aria-pressed={filter===k} key={k} onClick={()=>setFilter(k)}>{v}</button>)}</div>
  <details className="news-options"><summary>{plans?'AI 计划复核'+(busy?'中…':status?.auto?' · 自动':' · 手动'):collect?'新闻自动采集已开启':'缓存新闻'}　{data?.as_of.slice(5,16).replace('T',' ')}</summary>
   {plans?<><label><input type="checkbox" checked={drafts} onChange={e=>{include(e.target.checked);group('')}}/> 包含草稿</label>
    <button disabled={!status||busy||working} onClick={()=>command('batch')}>复核近 7 天</button>
    <button disabled={!status||working} onClick={()=>command(status?.auto||busy?'pause':'start')}>{status?.auto||busy?'停止后续复核':'开启自动复核'}</button>
    <small>按计划更新后的重要消息和临近财报复核，交易由你决定。</small></>:<>
    <button disabled={working||!data} onClick={()=>command(collect?'pause':'start',undefined,'collection')}>{collect?'暂停采集':'开启自动采集'}</button>
    <small>刷新读取 NAS 已有新闻，开启采集后按原定时任务更新。</small></>}
  </details>
  {error&&<p role="alert">{error}</p>}
  {status?.error&&<small>AI 分析暂未完成，请检查 AI 助手连接</small>}
  <div className="news-rows" data-revision={reviewed} key={[filter,scope,days,search].join('/')}>
   {!data&&!error?'正在读取…':data&&!list.length?'当前范围暂无新闻':''}
   {list.slice(0,limit).map(e=>{
    const id=e.symbol+e.day+e.title,open=id===selected,check=plans&&checks(e).length>0;
    const ai=e.insights?.[0]?.result||e.interpretation?.result;
    return <article key={id}>
     <button className="news-headline" aria-expanded={open} onClick={()=>select(open?'':id)}>
      <span><b>{e.name||e.symbol}</b><small>{e.symbol}</small><time>{e.day.slice(5).replace('-','/')}</time></span>
      <strong>{e.title}</strong>
      <span><em>{e.kind==='EARNINGS'?'财报':e.topic||'资讯'}</em>
       {ai&&<em>{plans&&ai.status||ai.tone}</em>}{check&&<em>{read(e)?'已复核':'待复核'}</em>}
       <small>{e.links?.[0]?.source}</small><ChevronDown size={14}/></span>
     </button>
     {open&&<>
      {plans&&<div className="news-context">{active.filter(p=>p.symbol===e.symbol).map((p,i)=>{
       const day=new Date(Date.parse(p.updated_at)+8*3600000).toISOString().slice(0,10);
       return <small key={i}>{p.status==='draft'?'草稿':'执行中'} · {p.period} {p.side==='BUY'?'买入':'卖出'} · {day.slice(5)} 更新 · {e.day===day?'同日，次序待确认':e.day>now?'即将披露':e.day>day?'计划后发布':'计划前发布'}</small>
      })}</div>}
      <Details item={e}/><div className="news-tools">
       <button onClick={()=>onLocate(e)}><ChartCandlestick size={14}/> 图上定位</button>
       <button disabled={working||busy} onClick={()=>command(check?'event':'news',e)}>{busy?'分析中…':check?'复核本条':'AI 解读'}</button>
       {check&&<button onClick={()=>{try{const key=reviewKey(e);if(read(e))localStorage.removeItem(key);else localStorage.setItem(key,'1');mark(n=>n+1)}catch{report('无法保存复核进度')}}}>{read(e)?'撤销复核':'标记已复核'}</button>}
     </div></>}
    </article>
   })}
   {limit<list.length&&<button onClick={()=>more(limit+35)}>加载更多 · 共 {list.length} 条</button>}
  </div>
 </section>
}

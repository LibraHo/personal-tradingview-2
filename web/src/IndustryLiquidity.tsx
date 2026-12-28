import {useEffect,useState} from 'react';
import {rankWindow,type Metric,type Snapshot} from './industryRanks';
import './industryRanks.css';
import Rotation from './Rotation';

const headings:Record<Metric,string>={turnover:'成交额',share:'行业占比',change:'成交额变化',relative:'较前5次均额',flow:'主力净流入'};
function format(n:number|null|undefined,key:Metric){
  if(n==null||!Number.isFinite(n))return '—';
  if(key==='share'||key==='change')return (100*n).toFixed(2)+'%';
  if(key==='relative')return n.toFixed(2)+'×';
  return (key==='flow'&&n>0?'+':'')+(n/1e8).toFixed(2);
}
type Report={phase?:string;attempted?:number;retry_after?:number;error?:string;days:Snapshot[];busy?:boolean;loaded?:number;total?:number;time?:string;updated?:number};
type Props={market:'CN'|'US';refresh:number;flow:boolean};
export default function IndustryLiquidity({market,refresh,flow}:Props){
 const [report,setReport]=useState<Report>();
 const [preview,setPreview]=useState<Snapshot>();
 const [upcoming,setUpcoming]=useState<string[]>([]);
 const [count,setCount]=useState(20);
 const [daily,setDaily]=useState(market==='CN'&&!flow);
 const [request,setRequest]=useState(0);
 const [query,setQuery]=useState('');
 const [metric,setMetric]=useState<Metric>(flow?'flow':'turnover');
 const [date,setDate]=useState('');
 const [compact,setCompact]=useState(true);
 const [order,setOrder]=useState<'rank'|'last'|'rise'|'sum'|'streak'>('rank');
 const [error,setError]=useState('');
 useEffect(()=>{
   let start=flow&&request>0;
   const controller=new AbortController();
   const signal=controller.signal;
   let timer:number|undefined;
   async function read(page:string){
     const response=await fetch('/api/radar/heatmap?kind=liquidity&market='+market+'&page='+page,{signal,cache:'no-store'});
     if(!response.ok)throw Error((await response.json()).detail);
     return response.json();
   }
   setError('');if(!flow)setReport(undefined);setPreview(undefined);
   async function load(){
     try{
       const data:Report=await read(flow?(start?'flows':'flows-status'):daily?'bars':'');
       start=false;
       if(signal.aborted)return;
       if(!Array.isArray(data?.days))throw Error('行业历史格式有误');
       setReport(data);
       setDate(d=>data.days.some(row=>row.day===d)?d:'');
       if(data.busy)timer=window.setTimeout(load,3500);
       else if(flow&&data.retry_after)timer=window.setTimeout(load,1000*(data.retry_after+1));
     }catch(e){if(!signal.aborted)setError(flow?'外部行业资金源不可用，请检查数据源设置。':'暂时无法读取行业历史，请稍后刷新。')}
   }
   void load();
   if(!flow&&!daily){
     read('schedule').then(data=>{if(!signal.aborted)setUpcoming(data.upcoming??[])}).catch(()=>{});
     read('latest').then(data=>{if(!signal.aborted)setPreview(data.day?data:undefined)})
       .catch(()=>{if(!signal.aborted)setError('最新快照暂不可用，可查看已归档的交易日。')});
   }
   return ()=>{controller.abort();window.clearTimeout(timer)};
 },[market,refresh,flow,request,daily]);
 const archive=report?.days??[];
 const days=preview&&(!archive.length||preview.day>archive[0].day)?[preview,...archive]:archive;
 const current=days.find(d=>d.day===date)??days[0];
 const latest=current===preview&&!!preview;
 const trend=current&&rankWindow(days,current,count,metric);
 const rows=trend?.rows.filter(r=>(r.name+r.symbol).toLowerCase().includes(query.trim().toLowerCase()))??[];
 if(order==='last')rows.sort((a,b)=>(a.cells.at(-1)?.value??Infinity)-(b.cells.at(-1)?.value??Infinity));
 if(order==='sum')rows.sort((a,b)=>(b.sum??-Infinity)-(a.sum??-Infinity));
 if(order==='streak')rows.sort((a,b)=>b.streak-a.streak);
 if(order==='rise')rows.sort((a,b)=>(b.delta??-Infinity)-(a.delta??-Infinity));
 const max=trend?.columns.map(c=>Math.max(1,...Array.from(c.values(),v=>Math.abs(v.value))))??[];
 const cn=market==='CN';
 const unit=metric==='turnover'||flow?(cn?'亿元':'亿美元'):'';
 const coverage=trend?.columns.at(-1)?.size??0;
 return <section className="liquidity-report">
   <div className="radar-toolbar">
     <h3>{flow?'主力净流入 · 资金方向':'成交额排名 · 交易活跃度'}</h3>
     {!flow&&cn&&<select aria-label="成交额来源" value={daily?'bars':'snapshot'} onChange={e=>{setDaily(e.target.value==='bars');setDate('');setMetric('turnover')}}>
       <option value="bars">OpenD 日线历史</option><option value="snapshot">实时与收盘快照</option>
     </select>}
     <select aria-label="统计日期" value={current?.day??''} onChange={e=>{setDate(e.target.value);if(!e.target.value&&!flow)setMetric('turnover')}}>
       {!days.length&&<option value="">暂无记录</option>}
       {days.map(d=><option key={d.day}>{d.day}</option>)}
     </select>
     {!flow&&<select aria-label="排名指标" value={metric} onChange={e=>setMetric(e.target.value as Metric)}>
       {(['turnover','share','change','relative'] as const).map(k=><option key={k} value={k} disabled={latest&&(k==='change'||k==='relative')}>{headings[k]}</option>)}
     </select>}
     <input type="search" aria-label="查找行业" placeholder="查找行业" value={query} onChange={e=>setQuery(e.target.value)}/>
   </div>
   {daily&&<p className="radar-meta">按最近归档的行业名单回看完整日线，独立于热力图快照。北京 15:15 起采集，每 30 分钟检查本地缓存。盘中请切换至实时与收盘快照。</p>}
   {!flow&&!daily&&<div className="capture-calendar"><strong>收盘采集</strong><span>{cn?'北京':'纽约'}时间 {report?.time??(cn?'15:15':'16:15')}</span>
     {upcoming.map(d=><time key={d} dateTime={d}>{d.slice(5).replace('-','/')}</time>)}</div>}
   {error&&<p role="alert">{error}</p>}
   {!report&&!error&&<p role="status">正在读取行业数据…</p>}
   {flow&&report&&<div className="flow-status" role="status">
     <div><strong>{report.busy?report.phase||'采集中':days.length?'已缓存 '+days.length+' / 20 个交易日':report.error?'未取得数据':'尚未采集'}</strong>
       <span>东方财富 · 大单与超大单净额 · {report.busy?'已尝试 '+(report.attempted??0)+' / '+(report.total||'…')+' 个行业，成功 '+(report.loaded??0):days.length?'当前覆盖 '+coverage+' 个行业':report.error?'暂无缓存':'先读取当日，再补历史，切换栏目后仍会继续'}</span></div>
     {report.busy?<progress aria-label="资金采集进度" max={report.total||1} value={report.total?report.attempted??0:undefined}/>:
       <button disabled={!!report.retry_after} onClick={()=>setRequest(n=>n+1)}>{report.retry_after?'稍后可更新':days.length?'更新资金':'读取近 20 日资金'}</button>}
     {report.error&&<span>{report.error}</span>}
   </div>}
   {!flow&&trend&&<div className="radar-breadth">{trend.breadth.slice(-1).map(b=><div key="breadth">
     <strong>{current.day} · 行业涨跌</strong>
     <span className="radar-up">上涨 {b.up}</span><span>平盘 {b.flat}</span><span className="radar-down">下跌 {b.down}</span>
     {coverage>b.up+b.flat+b.down&&<span>缺涨跌数据 {coverage-b.up-b.flat-b.down}</span>}
     {b.share!=null&&<strong>成交额前五占比 {b.share.toFixed(1)}%</strong>}
     </div>)}</div>}
   {current&&<p className="radar-meta">{current.source} · {coverage} 个行业 · 已归档 {archive.length} 日 · 采集于 {new Date(current.captured*1000).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai'})}（北京）{flow?' · 按来源交易日显示，仅统计有数据的行业。':''}</p>}
   {!flow&&report&&!days.length&&<p className="radar-meta">暂无收盘记录。首次归档后可按日期回看。</p>}
   {!flow&&trend&&<>
     <div className="rank-controls"><strong>观察区间</strong>{[10,20,35].map(n=><button key={n} aria-pressed={count===n} onClick={()=>setCount(n)}>{n===35?'近 35 日':'近 '+n+' 日'}</button>)}</div>
     <Rotation key={current.day+current.source+count} dates={trend.dates} query={query}/></>}
   {trend&&current&&<div className="rank-history">
     <div className="rank-controls">
       <strong>{headings[metric]}{unit&&'（'+unit+'）'} · {current.day}</strong>
       {flow&&[10,20].map(n=><button key={n} aria-pressed={count===n} onClick={()=>setCount(n)}>近 {n} 日</button>)}
       <select aria-label="行业排序" value={order} onChange={e=>setOrder(e.target.value as typeof order)}>
         <option value="rank">{flow?'净流入最多':'数值从高到低'}</option><option value="last">{flow?'净流出最多':'数值从低到高'}</option><option value="rise">排名上升最多</option>
         {flow&&<><option value="sum">累计净流入最多</option><option value="streak">连续流入最长</option></>}
       </select>
     </div>
     <p className="radar-meta">{flow?'红色为净流入，绿色为净流出。颜色越深，净额绝对值越大。':'红涨绿跌，颜色越深涨跌幅越大，灰色平盘。每格显示指标值、排名和行业涨跌幅。'}点击日期回看当日排行。升降对比首末列，共 {trend.dates.length} 列。缺失值用 — 表示。{latest?'最新快照尚未归档。':''}</p>
     {flow&&<label><input type="checkbox" checked={compact} onChange={e=>setCompact(e.target.checked)}/> 紧凑热力图</label>}
     <div className={flow&&compact?"rank-scroll compact-flow":"rank-scroll"} key={current.day+count} tabIndex={0} ref={el=>{if(el&&!el.dataset.ready){el.scrollLeft=el.scrollWidth;el.dataset.ready='1'}}}>
       <table aria-label="行业排名走势"><thead><tr><th>行业</th>{trend.dates.map((d,i)=><th key={d.day} title={d.day}><button onClick={()=>{setDate(d.day);setOrder('rank')}}>{d.day.slice(5).replace('-','/')}</button><small>{trend.columns[i].size} 个</small>{!flow&&<><div className="breadth-strip" title="上涨 / 平盘 / 下跌">
          <i style={{flex:trend.breadth[i].up}}/><i style={{flex:trend.breadth[i].flat}}/><i style={{flex:trend.breadth[i].down}}/></div>
          <small>↑{trend.breadth[i].up} ↓{trend.breadth[i].down}</small></>}</th>)}{flow&&<th>区间净额<small>连续方向</small></th>}<th>升降</th></tr></thead>
       <tbody>{rows.map(r=><tr key={r.symbol}><th scope="row">{r.name}</th>
         {r.cells.map((c,i)=>{
           if(!c)return <td key={i}>—</td>;
           const strength=Math.sqrt(Math.abs(c.value)/max[i]);
           const color=c.value>0?'220,76,70':'23,157,121';
           return <td key={i} style={{backgroundColor:flow?'rgba('+color+','+(.035+.48*strength)+')':c.backgroundColor}} title={r.name+' · '+trend.dates[i].day+' · 第 '+c.rank+' 名 · '+format(c.value,metric)+unit}>
             <b>{format(c.value,metric)}</b><small>#{c.rank}</small>{!flow&&<small>{c.rise==null?'—':(c.rise>0?'+':'')+c.rise.toFixed(2)+'%'}</small>}</td>
         })}
         {flow&&<td title={r.streak?(r.streak>0?'连续流入 ':'连续流出 ')+Math.abs(r.streak)+' 日':'—'}><b>{format(r.sum,'flow')}</b><small>{r.streak?(r.streak>0?'流入 ':'流出 ')+Math.abs(r.streak)+' 日':'—'}</small></td>}
         <td className={r.delta==null||!r.delta?'':r.delta>0?'radar-up':'radar-down'}>{r.delta==null?'—':r.delta>0?'↑ '+r.delta:r.delta<0?'↓ '+(-r.delta):'持平'}</td>
       </tr>)}</tbody></table>
       {!rows.length&&<p>未找到匹配的行业</p>}
     </div>
   </div>}
 </section>
}

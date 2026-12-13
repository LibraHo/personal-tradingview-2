import {useEffect,useState} from 'react';

import {rankWindow,type Metric,type Snapshot} from './industryRanks';
import './industryRanks.css';
const headings:Record<Metric,string>={turnover:'成交额（亿）',share:'行业占比',change:'较上次',relative:'较前5次均额'};
function format(value:number|null,key:Metric){
  if(value===null)return '—';
  if(key==='turnover')return (value/1e8).toFixed(2);
  if(key==='relative')return value.toFixed(2)+'×';
  return (100*value).toFixed(2)+'%';
}
export default function IndustryLiquidity({market,refresh}:{market:'CN'|'US';refresh:number}){
  const [history,setHistory]=useState<{days:Snapshot[];time:string}>();
  const [preview,setPreview]=useState<Omit<Snapshot,'day'>|null>();
  const [upcoming,setUpcoming]=useState<string[]>();
  const [count,setCount]=useState(10);
  const [query,setQuery]=useState('');
  const [metric,setMetric]=useState<Metric>('turnover');
  const [date,setDate]=useState('');
  const [sort,setSort]=useState<Metric>('turnover');
  const [error,setError]=useState('');
  useEffect(()=>{
    const request=new AbortController();
    const base='/api/radar/heatmap?kind=liquidity&market='+market;
    async function read<T,>(page:string):Promise<T>{
      const response=await fetch(base+'&page='+page,{cache:'no-store',signal:request.signal});
      if(!response.ok)throw Error();
      return response.json();
    }
    setError('');setHistory(undefined);setUpcoming(undefined);setPreview(undefined);
    read<{days:Snapshot[];time:string}>('').then(data=>{
      if(!request.signal.aborted){
        setHistory(data);
        setDate(old=>data.days.some(d=>d.day===old)?old:'');
      }
    }).catch(()=>{if(!request.signal.aborted)setError('暂时无法读取历史统计。')});
    read<{upcoming:string[]}>('schedule').then(data=>{
      if(!request.signal.aborted)setUpcoming(data.upcoming);
    }).catch(()=>{if(!request.signal.aborted)setUpcoming([])});
    read<Omit<Snapshot,'day'>>('latest').then(data=>{
      if(!request.signal.aborted)setPreview(data);
    }).catch(()=>{if(!request.signal.aborted)setPreview(null)});
    return ()=>request.abort();
  },[market,refresh]);
  const days=history?.days??[];
  const selected=days.find(s=>s.day===date)??days[0];
  const current=date?selected:preview??selected;
  const rows=[...(current?.rows??[])].sort((a,b)=>(b[sort]??-Infinity)-(a[sort]??-Infinity));
  const trend=selected&&rankWindow(days,selected,count,metric);
  const matches=(row:{name:string;symbol:string})=>(row.name+row.symbol).toLowerCase().includes(query.trim().toLowerCase());
  const visible=trend?.rows.filter(matches);
  const maxShare=Math.max(...rows.map(r=>r.share||0))||1;
  const total=rows.reduce((sum,r)=>sum+(r.turnover??0),0);
  const cn=market==='CN';
  const metrics=(Object.keys(headings) as Metric[]).filter(k=>current!==preview||k==='turnover'||k==='share');
  return <section className="liquidity-report">
    <div className="radar-toolbar">
      <h3>行业流动性</h3>
      <select aria-label="统计日期" value={date} onChange={e=>{setDate(e.target.value);setSort('turnover')}}>
        <option value="">最新快照</option>
        {days.map(s=><option key={s.day}>{s.day}</option>)}
      </select>
      <input type="search" placeholder="查找行业" aria-label="查找行业" value={query} onChange={e=>setQuery(e.target.value)}/>
    </div>
    <div className="capture-calendar">
      <strong>收盘采集</strong>
      <span>{cn?'北京':'纽约'}时间 {history?.time??(cn?'15:15':'16:15')}</span>
      {upcoming===undefined?'正在读取交易日历…':upcoming.length?upcoming.map(day=><time key={day} dateTime={day} title={day}>{day.slice(5).replace('-','/')}</time>):'交易日历暂不可用'}
    </div>
    {error&&<p role="alert">{error}</p>}
    {!date&&preview===undefined&&<p role="status">正在读取最新成交额…</p>}
    {!date&&preview===null&&<p role="alert">最新快照暂不可用。{selected?'已显示最近收盘记录。':'请稍后刷新。'}</p>}
    {current&&<>
      <div className="liquidity-summary">
        <div><span>行业成交额合计（亿{cn?'元':'美元'}）</span><strong>{format(total,'turnover')}</strong></div>
        <div><span>有效行业</span><strong>{rows.filter(r=>r.turnover!=null).length} / {rows.length}</strong></div>
        <div><span>成交额最高</span><strong>{rows.find(r=>r.share===maxShare)?.name??'—'}</strong></div>
      </div>
      <p className="radar-meta">{current===preview?'最新快照 · 未归档':selected?.day+' 收盘'} · {current.source} · {new Date(current.captured*1000).toLocaleString('zh-CN',{timeZone:cn?'Asia/Shanghai':'America/New_York'})} 读取 · 占比按有效行业成交额计算</p>
    </>}
    {history&&!selected&&<p className="radar-meta">首次收盘采集后显示每日排名，连续两次采集后可比较升降。</p>}
    {trend&&selected&&<section className="rank-history">
        <div className="rank-controls"><strong>行业排名走势</strong>
          <select aria-label="排名指标" value={metric} onChange={e=>setMetric(e.target.value as Metric)}>
            {(Object.keys(headings) as Metric[]).map(k=><option key={k} value={k}>{headings[k]}</option>)}
          </select>
          {[5,10,20,30].map(n=><button key={n} aria-pressed={count===n} onClick={()=>setCount(n)}>近 {n} 次</button>)}

        </div>
        <p>截至 {selected.day}，共 {trend.dates.length} 次同源记录。数字越小排名越高，升降对比首末两次。悬停查看数值。</p>
        <div className="rank-scroll" key={selected.day+count} ref={el=>{if(el)el.scrollLeft=el.scrollWidth}}>
          <table><thead><tr><th>行业</th>{trend.dates.map(d=><th key={d.day} title={d.day}>{d.day.slice(5).replace('-','/')}</th>)}<th>升降</th></tr></thead>
          <tbody>{visible?.map(r=><tr key={r.symbol}>
            <th>{r.name}</th>
            {r.cells.map((c,i)=><td key={i} title={r.name+' '+trend.dates[i].day+' '+headings[metric]+' '+format(c?.value??null,metric)}
              style={{background:c?'rgba(32,159,177,'+(.06+.68*(1-(c.rank-1)/Math.max(1,trend.columns[i].size-1))**2)+')':undefined}}>
              {c?.rank??'—'}</td>)}
            <td style={{color:r.delta?r.delta>0?'#16ab94':'#e57a58':undefined}}>{r.delta===null?'—':r.delta>0?'↑ '+r.delta:r.delta<0?'↓ '+(-r.delta):'持平'}</td>
          </tr>)}</tbody></table>
          {!visible?.length&&<p>未找到匹配的行业</p>}
        </div>
      </section>}
    {current&&<>
      <h4>行业明细</h4>
      <div style={{overflowX:'auto'}}><table style={{width:'100%',textAlign:'right',whiteSpace:'nowrap'}}>
        <thead><tr><th style={{textAlign:'left'}}>行业</th>{metrics.map(k=>
          <th key={k}><button onClick={()=>setSort(k)}>{headings[k]}{sort===k?' ↓':''}</button></th>)}</tr></thead>
        <tbody>{rows.filter(matches).map(row=><tr key={row.symbol}><td style={{textAlign:'left',paddingBlock:9}}>{row.name}</td>
          {metrics.map(k=><td key={k} style={{paddingInline:8,
            background:k==='share'?'linear-gradient(to right, #428ed638 '+100*(row.share||0)/maxShare+'%, transparent 0)':undefined}}>
            {format(row[k],k)}</td>)}</tr>)}</tbody>
      </table></div>
      {!rows.some(matches)&&<p>未找到匹配的行业</p>}
      <p className="radar-meta">保留最近 30 次供查阅。仅比较同一数据源，缺失或样本不足显示 —。</p>
    </>}
  </section>
}

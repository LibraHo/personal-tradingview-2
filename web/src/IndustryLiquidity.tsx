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
  const [count,setCount]=useState(10);
  const [query,setQuery]=useState('');
  const [metric,setMetric]=useState<Metric>('turnover');
  const [date,setDate]=useState('');
  const [sort,setSort]=useState<Metric>('turnover');
  const [error,setError]=useState('');
  useEffect(()=>{
    const request=new AbortController();
    setError('');setHistory(undefined);setDate('');setQuery('');
    fetch('/api/radar/heatmap?kind=liquidity&market='+market,{cache:'no-store',signal:request.signal})
      .then(async res=>{if(!res.ok)throw Error('读取统计失败');return res.json()})
      .then(data=>{if(!request.signal.aborted)setHistory(data)})
      .catch(()=>{if(!request.signal.aborted)setError('暂时无法读取行业统计，请刷新重试。')});
    return ()=>request.abort();
  },[market,refresh]);
  if(error)return <p role="alert">{error}</p>;
  if(!history)return <p>正在读取行业统计…</p>;
  const selected=history.days.find(s=>s.day===date)??history.days[0];
  const rows=[...(selected?.rows||[])].sort((a,b)=>(b[sort]??-Infinity)-(a[sort]??-Infinity));
  const trend=selected&&rankWindow(history.days,selected,count,metric);
  const visible=trend?.rows.filter(r=>(r.name+r.symbol).toLowerCase().includes(query.trim().toLowerCase()));
  const maxShare=Math.max(...rows.map(r=>r.share||0))||1;
  return <section>
    <p className="radar-meta">每个交易日{market==='CN'?'北京':'纽约'}时间 {history.time} 采集 · {market==='CN'?'人民币':'美元'} · 占比按有成交额的行业合计计算</p>
    {!selected?<p>暂无记录，等待收盘后采集。</p>:<>
      <div className="radar-toolbar"><select aria-label="统计日期" value={date} onChange={e=>setDate(e.target.value)}>
        <option value="">最新 · {history.days[0].day}</option>
        {history.days.slice(1).map(s=><option key={s.day}>{s.day}</option>)}
      </select><span>{new Date(selected.captured*1000).toLocaleString('zh-CN',{timeZone:market==='CN'?'Asia/Shanghai':'America/New_York'})} · {selected.source} · 有效行业 {rows.filter(r=>r.turnover!==null).length} / {rows.length}</span></div>
      {trend&&<section className="rank-history">
        <div className="rank-controls"><strong>行业排名走势</strong>
          <select aria-label="排名指标" value={metric} onChange={e=>setMetric(e.target.value as Metric)}>
            {(Object.keys(headings) as Metric[]).map(k=><option key={k} value={k}>{headings[k]}</option>)}
          </select>
          {[5,10,20,30].map(n=><button key={n} aria-pressed={count===n} onClick={()=>setCount(n)}>近 {n} 次</button>)}
          <input type="search" placeholder="查找行业" aria-label="查找行业" value={query} onChange={e=>setQuery(e.target.value)}/>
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
      <h4>当日明细</h4>
      <div style={{overflowX:'auto'}}><table style={{width:'100%',textAlign:'right',whiteSpace:'nowrap'}}>
        <thead><tr><th style={{textAlign:'left'}}>行业</th>{(Object.keys(headings) as Metric[]).map(k=>
          <th key={k}><button onClick={()=>setSort(k)}>{headings[k]}{sort===k?' ↓':''}</button></th>)}</tr></thead>
        <tbody>{rows.map(row=><tr key={row.symbol}><td style={{textAlign:'left',paddingBlock:9}}>{row.name}</td>
          {(Object.keys(headings) as Metric[]).map(k=><td key={k} style={{paddingInline:8,
            background:k==='share'?'linear-gradient(to right, #428ed638 '+100*(row.share||0)/maxShare+'%, transparent 0)':undefined}}>
            {format(row[k],k)}</td>)}</tr>)}</tbody>
      </table></div>
      <p className="radar-meta">保留最近 30 次供查阅。仅比较同一数据源，缺失或样本不足显示 —。</p>
    </>}
  </section>
}

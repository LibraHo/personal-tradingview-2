import {useEffect,useMemo,useState} from 'react';
import type {createScanner} from './scanPanelModel';

export type ScanGroup={id:string;name:string;symbols:string[]};
type Board={symbol:string;name:string;instrument?:string};
type Props={panel:ReturnType<typeof createScanner>;market:'US'|'CN';groups:ScanGroup[];scope:string;setScope:(s:string)=>void;chosen:string[];setChosen:(s:string[])=>void;explicit:string;setExplicit:(s:string)=>void};
export default function ScanScopePicker({panel,market,groups,scope,setScope,chosen,setChosen,explicit,setExplicit}:Props){
 const [kind,setKind]=useState('industry'),[query,setQuery]=useState(''),[page,setPage]=useState(0);
 const [boards,setBoards]=useState<Board[]>([]),[known,setKnown]=useState<Record<string,string>>({}),[loading,setLoading]=useState(false),[error,setError]=useState(''),[meta,setMeta]=useState('');
 const view=useMemo(()=>panel.scopeView(scope,market,kind,groups,chosen,explicit),[panel,scope,market,kind,groups,chosen,explicit]);
 const {path,picked}=view;
 useEffect(()=>{
  if(!path)return;
  const ticket=panel.next('catalog'),c=new AbortController();
  const current=()=>!c.signal.aborted&&panel.current('catalog',ticket);
  setBoards([]);setLoading(true);setError('');setMeta('');setPage(0);
  fetch(path,{signal:c.signal}).then(async r=>{const v=await r.json();if(!r.ok)throw Error(v.detail||'板块目录读取失败');return v}).then(v=>{
   if(!current())return;
   setBoards(v.rows);setKnown(n=>({...n,...Object.fromEntries(v.rows.map((r:Board)=>[r.symbol,r.name]))}));
   setMeta(`${v.source||v.provider||'板块目录'}${v.updated?' · 更新 '+new Date(v.updated*1000).toLocaleString():''}`);
   if(v.stale)setError('当前为缓存目录：'+(v.error||'数据源暂不可用'));
  }).catch(e=>{if(current())setError(e.message)}).finally(()=>{if(current())setLoading(false)});
  return()=>c.abort();
 },[panel,path]);
 const filtered=useMemo(()=>panel.boardPage(boards,query,page,picked),[panel,boards,query,page,picked]);
 function edit(op:Parameters<typeof panel.scopeEdit>[0],data:Record<string,unknown>={}){
  const delta=panel.scopeEdit(op,data);
  if(delta.scope!==undefined)setScope(delta.scope);
  if(delta.kind!==undefined)setKind(delta.kind);
  if(delta.explicit!==undefined)setExplicit(delta.explicit);
  if(delta.chosen!==undefined)setChosen(delta.chosen);
 }
 const chooseSource=(next:string)=>edit('source',{scope,kind,next});
 const toggleBoard=(id:string,checked:boolean)=>edit('board',{selected:picked,id,checked});
 return <section className="scan-source" aria-label="扫描名单选择">
  <div className="scan-source-heading"><h3>从哪里找</h3><span>{market==='CN'?'沪深 A 股':'美股'} · 直接读取你的列表</span></div>
  <div className="scan-source-tabs" role="group" aria-label="扫描来源">
   <button type="button" aria-pressed={view.watchlist} onClick={()=>chooseSource('all')}>我的关注列表</button>
   <button type="button" aria-pressed={scope==='members'} onClick={()=>chooseSource('members')}>板块成分股</button>
   <button type="button" aria-pressed={scope==='sectors'} onClick={()=>chooseSource('sectors')}>板块指数 / ETF</button>
   <button type="button" aria-pressed={scope==='favorites'} onClick={()=>chooseSource('favorites')}>关注的板块</button>
   <button type="button" aria-pressed={scope==='symbols'} onClick={()=>chooseSource('symbols')}>指定标的</button>
  </div>
  {view.watchlist&&<>
   <div className="scan-source-tools"><span>{scope==='all'?'全部分组，重复标的只扫一次':`已选 ${chosen.length} 个分组`}</span><button type="button" onClick={()=>edit('all')}>全选</button><button type="button" onClick={()=>edit('none')}>清空</button></div>
   <div className="scan-group-grid">{groups.map((g,i)=><label className={view.groups[i].selected?'selected':''} key={g.id}><input type="checkbox" checked={view.groups[i].selected} onChange={e=>edit('group',{selected:view.active,id:g.id,checked:e.target.checked})}/><span>{g.name}</span><small>{view.groups[i].count}</small></label>)}</div>
   {!groups.length&&<p>这个市场还没有关注分组，请先在自选列表添加。</p>}
  </>}
  {path&&<>
   <div className="scan-board-filters"><select aria-label="板块分类" value={view.kind} onChange={e=>{setKind(e.target.value);setPage(0)}}><option value="industry">行业</option><option value="concept">概念 / 题材</option><option value="other">其他板块</option>{view.etf&&<option value="etf">11 行业 ETF</option>}</select><input aria-label="扫描板块搜索" placeholder="搜索板块名称或代码" value={query} onChange={e=>{setQuery(e.target.value);setPage(0)}}/></div>
   {picked.length>0&&<div className="scan-picked">{picked.map(symbol=><button type="button" key={symbol} onClick={()=>toggleBoard(symbol,false)}>{known[symbol]||symbol} ×</button>)}<button type="button" onClick={()=>edit('clear')}>清空</button></div>}
   {loading?<p role="status">正在读取{market==='CN'?'A 股':'美股'}板块目录…</p>:<>
    <div className="scan-board-grid">{filtered.rows.map(({board:b,selected})=><label key={b.symbol} className={selected?'selected':''}><input type="checkbox" checked={selected} onChange={e=>toggleBoard(b.symbol,e.target.checked)}/><span>{b.name}<small>{b.symbol} · {b.instrument||'板块指数'}</small></span></label>)}</div>
    {!filtered.total&&!error&&<p>没有找到符合搜索条件的板块。</p>}
    <div className="scan-source-tools"><span>{filtered.total} 个板块 · 已选 {picked.length} 个</span><button type="button" disabled={filtered.prev===null} onClick={()=>setPage(filtered.prev!)}>上一页</button><span>{filtered.page+1} / {filtered.pages}</span><button type="button" disabled={filtered.next===null} onClick={()=>setPage(filtered.next!)}>下一页</button></div>
   </>}
   {error&&<p role="alert">{error}</p>}<small className="scan-source-meta">{meta}{scope==='members'?' · 扫描所选板块的全部成分股，自动去重':' · 扫描板块指数或 ETF 本身'}</small>
  </>}
  {scope==='favorites'&&<p>读取当前市场“关注板块”分组中的标的，具体名单显示在下方。</p>}
  {scope==='symbols'&&<label className="scan-explicit">股票或指数代码<input aria-label="标的代码" placeholder={market==='US'?'US.AAPL, US.MSFT':'SH.600519, SZ.000001'} value={explicit} onChange={e=>setExplicit(e.target.value)}/></label>}
 </section>;
}

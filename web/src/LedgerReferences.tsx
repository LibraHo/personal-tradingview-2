import {useEffect,useMemo,useState} from 'react';
import {reviewRequest,reviewModel,type ReviewMarket,type Citation} from './reviewClient';
import './ledger-references.css';

export type RecordKind=Citation['kind'];
type Page={fills:{at?:string}[];plans:unknown[];next_offset:number|null};
type Picker={open:boolean;path:string;query:string;kind:RecordKind;offset:number};
type Choices={items:{id:string;description:string;reference:string}[];empty:string;next:number|null};

export function openCitation(market:ReviewMarket,kind:RecordKind,id:string) {
  window.dispatchEvent(new CustomEvent('nas-ledger-open',{detail:{market,kind,id}}));
}
export function CitationLinks({market,items}:{market:ReviewMarket;items:Citation[]}) {
  if(!items.length)return null;
  return <div className="review-mention-index" aria-label="引用的交易档案">{items.map(item=>
    <button type="button" key={item.kind+item.id} onClick={()=>openCitation(market,item.kind,item.id)}>{item.label}</button>)}</div>;
}

export function CitationPicker({market,onInsert}:{market:ReviewMarket;onInsert:(text:string)=>void}) {
  const [state,setState]=useState(()=>reviewModel<Picker>('picker',{market}));
  const [search,setSearch]=useState(''),[retry,setRetry]=useState(0);
  const [result,setResult]=useState<{path:string;page?:Page;error?:string}|null>(null);
  const {open,kind,path,offset}=state;
  function send(event:string,fields:Record<string,unknown>={}){
    setState(previous=>reviewModel<Picker>('picker',{market,state:previous,event,...fields}));
  }
  useEffect(()=>{
    if(!open)return;
    const ctl=new AbortController();
    setResult(null);
    reviewRequest<Page>(path,{signal:ctl.signal}).then(page=>{if(!ctl.signal.aborted)setResult({path,page})})
      .catch(e=>{if(!ctl.signal.aborted)setResult({path,error:e.message})});
    return ()=>ctl.abort();
  },[open,path,retry]);
  const {error,page}=result?.path===path?result:{};
  const choices=useMemo(()=>{
    if(!page)return null;
    const dates=kind==='fill'?page.fills.map(item=>item.at?new Date(item.at).toLocaleString('zh-CN',{timeZone:market==='CN'?'Asia/Shanghai':'America/New_York',hour12:false}):''):[];
    return reviewModel<Choices>('choices',{kind,page,dates});
  },[page,kind,market]);
  return <div className="ledger-citation-picker">
    <button type="button" aria-expanded={open} onClick={()=>send('toggle')}>{open?'收起引用选择':'引用计划或成交'}</button>
    {open&&<section>
      <div className="review-mention-index">
        <select aria-label="引用类型" value={kind} onChange={e=>send('kind',{kind:e.target.value})}><option value="fill">成交记录</option><option value="plan">交易计划</option></select>
        <input aria-label="按完整标的代码筛选引用" value={search} placeholder={market==='CN'?'SH.600519':'US.AAPL'} onChange={e=>setSearch(e.target.value)}/>
        <button type="button" onClick={()=>send('filter',{search})}>筛选</button>
      </div>
      {error?<p role="alert">{error} <button type="button" onClick={()=>setRetry(n=>n+1)}>重试</button></p>:!choices?<p>正在读取档案…</p>:<>
        <div className="ledger-citation-list">{choices.items.map(item=><button key={item.id} type="button" onClick={()=>{
          onInsert(item.reference);send('toggle');
        }}>{item.description}</button>)}</div>
        {!choices.items.length&&<p>{choices.empty}</p>}
        {(offset>0||choices.next!=null)&&<div className="review-mention-index">
          <button type="button" disabled={!offset} onClick={()=>send('previous')}>上一页</button>
          <button type="button" disabled={choices.next==null} onClick={()=>send('next',{next:choices.next})}>下一页</button>
        </div>}
      </>}
    </section>}
  </div>;
}

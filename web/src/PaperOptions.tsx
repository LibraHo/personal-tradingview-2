import {useEffect,useMemo,useRef,useState} from 'react';
import {workspaceView} from './workspaceModel';
import {marketToday,shiftDay} from './reviewClient';
import {readFillDay} from './fillChartHistory';
import {watchSymbol} from './watchlistModel';

const decimal=new Intl.NumberFormat('zh-CN',{maximumFractionDigits:2,useGrouping:false});
type Market='US'|'CN';
type Item={code:string;side:'CALL'|'PUT';strike:number};
type Level={strike:number;calls:string[];puts:string[];nearest:boolean};
type Chain={expirations?:string[];contracts?:Item[]};
type Props={day:string;onDay:(day:string)=>void;market:Market;symbol:string;selected:string[];triple:boolean;pick:(owner:string,code:string,side:'CALL'|'PUT',other?:string)=>void;live:boolean};

async function request(symbol:string,expiry:string,signal:AbortSignal):Promise<Chain>{
 const query=new URLSearchParams({symbol,expiry,chain:'true'});
 const r=await fetch('/api/option-profile?'+query,{signal,cache:'no-store'});
 const result=await r.json();
 if(!r.ok)throw Error(typeof result.detail==='string'?result.detail:'期权查询失败');
 return result;
}

export default function PaperOptions({day,onDay,market,symbol,selected,triple,pick,live}:Props){
 const [text,edit]=useState(symbol),[underlying,setUnderlying]=useState(symbol);
 const [dates,setDates]=useState<string[]>([]),[expiry,choose]=useState('');
 const [contracts,setContracts]=useState<Item[]>([]),[search,filter]=useState('');
 const [message,report]=useState(''),[price,quote]=useState<number>();
 const [revision,retry]=useState(0);
 const [expanded,expand]=useState(true);
 const yesterday=shiftDay(marketToday(market),-1);
 const [past,archive]=useState(false),[expiredDate,setExpiredDate]=useState(yesterday);
 const [strike,setStrike]=useState(''),[lookup,probe]=useState<AbortController>();
 const historical=past&&!live&&market==='US';
 const checkDay=day&&day<=expiredDate?day:expiredDate;
 useEffect(()=>()=>lookup?.abort(),[lookup]);
 useEffect(()=>{if(historical)clearResults()},[checkDay,historical]);
 const list=useRef<HTMLDivElement>(null);
 const suggestions=market==='US'?['US.SPY','US.QQQ','US.AAPL','US.NVDA','US.TSLA']:['SH.510050','SH.510300','SZ.159919','SH.510500'];
 function clearResults(){
  lookup?.abort();probe(undefined);setContracts([]);filter('');report('');
 }
 async function verify(){
  const owner=watchSymbol(text,market);
  if(!owner)return report('请填写有效标的代码');
  clearResults();setUnderlying(owner);
  const query=workspaceView<{items:Item[];error?:string}>('paper',{candidates:true,owner,expiry:expiredDate,strike});
  if(query.error)return report(query.error);
  const ctl=new AbortController();probe(ctl);report('核验 Call 和 Put 的历史 K 线…');
  const found:Item[]=[];
  const notes:string[]=[];
  for(const item of query.items){
   if(ctl.signal.aborted)return;
   try{
    const bars=await readFillDay(item.code,checkDay,'1m','regular',ctl.signal);
    const plan=workspaceView<{indices:number[];error?:string}>('paper',{plan:true,market,option:true,multiplier:1,symbol:item.code,bars:bars??[]});
    if(!plan.error&&plan.indices?.length){
     found.push(item);notes.push(item.side+' '+plan.indices.length+' 根');
    }else notes.push(item.side+' 缺少历史行情');
   }catch(e){notes.push(item.side+' '+(e as Error).message)}
  }
  if(!ctl.signal.aborted){setContracts(found);report(checkDay+' · '+notes.join(' · '));probe(undefined)}
 }
 function find(raw:string){
  clearResults();
  const code=watchSymbol(raw,market);
  if(!code){report('请填写有效标的代码');return}
  edit(code);setUnderlying(code);choose('');setDates([]);setContracts([]);filter('');retry(v=>v+1);
 }
 useEffect(()=>{
  if(!expanded||historical)return;
  const ctl=new AbortController(),signal=ctl.signal;
  report('读取到期日…');setDates([]);choose('');setContracts([]);quote(undefined);
  request(underlying,'',signal).then(result=>{
   if(signal.aborted)return;
   const dates=result.expirations??[];
   setDates(dates);choose(dates[0]??'');report(dates.length?'':'未找到可用到期日，可换标的或手动输入合约代码');
  }).catch(e=>{if(!signal.aborted)report(e.message)});
  if(live)fetch('/api/quotes?symbols='+encodeURIComponent(underlying),{signal}).then(r=>r.ok?r.json():null).then(data=>{
   if(!signal.aborted&&data&&!data.stale)quote(data.quotes?.find((q:{symbol:string})=>q.symbol===underlying)?.price);
  }).catch(()=>{});
  return ()=>ctl.abort();
 },[underlying,revision,expanded,live,historical]);
 useEffect(()=>{
  if(!expanded||!expiry||historical)return;
  const ctl=new AbortController(),signal=ctl.signal;
  setContracts([]);report('读取合约…');
  request(underlying,expiry,signal).then(result=>{
   if(signal.aborted)return;
   const items=result.contracts??[];
   setContracts(items);report(items.length?'':'该到期日暂无合约，可换日期或手动输入代码');
  }).catch(e=>{if(!signal.aborted)report(e.message)});
  return ()=>ctl.abort();
 },[underlying,expiry,expanded,historical]);
 const {rows}=useMemo(()=>workspaceView<{rows:Level[]}>('paper',{chain:true,contracts,search,market,reference:live?price:null}),[contracts,search,market,price,live]);
 useEffect(()=>{
  const box=list.current;
  if(!box)return;
  const mark=box.querySelector<HTMLElement>('[data-nearest=true]');
  box.scrollTop=mark?mark.offsetTop-box.clientHeight/2:0;
 },[rows]);
 function select(code:string,side:'CALL'|'PUT',other?:string){
  if(historical)onDay(checkDay);
  pick(underlying,code,side,other);
  if(!triple||other)expand(false);
 }
 function buttons(codes:string[],side:string,strike:number){
  return codes.length?codes.map(code=><button key={code} aria-label={side+' '+decimal.format(strike)+' '+code} aria-pressed={selected.includes(code)}
   onClick={()=>{select(code,side==='看涨'?'CALL':'PUT')}}>{code}</button>):'—';
 }
 return <div className="paper-options">
  <div className="plan-actions"><button aria-expanded={expanded} onClick={()=>{if(historical)clearResults();expand(!expanded)}}>{expanded?'收起合约列表':'选择其他合约'}</button>
   <strong>{underlying} {historical?expiredDate:expiry}</strong>{live&&price!=null&&<small>标的价 {decimal.format(price)}</small>}
   <small>{triple?'点中间行权价同时选入 Call 和 Put，也可分别点选两侧合约。':'选择合约后在上方载入。'}{live&&'已到期合约请切换到历史回放。'}</small>
  </div>
  {expanded&&<>
   {!live&&market==='US'&&<div className="plan-actions">
    <button aria-pressed={!past} onClick={()=>{clearResults();archive(false);retry(v=>v+1)}}>当前期权链</button>
    <button aria-pressed={past} onClick={()=>{clearResults();archive(true)}}>历史到期日</button>
   </div>}
   <div className="paper-setup">
    <label>标的 <input aria-label="期权标的" value={text} onChange={e=>{edit(e.target.value);if(historical)clearResults()}} onKeyDown={e=>{if(e.key==='Enter'){e.preventDefault();find(text)}}}/></label>
    {!historical&&<button onClick={()=>find(text)}>查询</button>}
    {suggestions.map(s=><button key={s} aria-pressed={underlying===s} onClick={()=>find(s)}>{s.replace('US.','')}</button>)}
   </div>
   {historical?<div className="paper-setup">
    <label>历史到期日 <input aria-label="历史到期日" type="date" max={yesterday} value={expiredDate} onChange={e=>{clearResults();setExpiredDate(e.target.value)}}/></label>
    <button onClick={()=>{clearResults();setExpiredDate(yesterday)}}>昨天</button>
    <label>行权价 <input aria-label="历史行权价" inputMode="decimal" value={strike} onChange={e=>{clearResults();setStrike(e.target.value)}}/></label>
    <button disabled={!!lookup||!expiredDate||expiredDate>yesterday||!strike} onClick={verify}>查历史合约</button>
    <small>按美东日期查询标准美股期权，核验 {checkDay} 的 1 分钟行情。非交易日请换日期。</small>
    <small role="status">{message}</small>
   </div>:<div className="paper-setup">
    <label>到期日 <select aria-label="期权到期日" disabled={!dates.length} value={expiry} onChange={e=>{setContracts([]);filter('');choose(e.target.value)}}>
     {dates.map(day=><option key={day}>{day}</option>)}
    </select></label>
    <input type="search" aria-label="筛选行权价或合约" placeholder="行权价 / 合约代码" value={search} onChange={e=>filter(e.target.value)}/>
    <small role="status">{message||(rows.length?rows.length+' 档行权价':'没有匹配的行权价')}</small>
   </div>}
   {!!rows.length&&<div className="paper-chain" ref={list}>
    <div><strong>看涨 Call</strong><strong>行权价</strong><strong>看跌 Put</strong></div>
    {rows.map(row=><div key={row.strike} data-nearest={row.nearest}>
     <span>{buttons(row.calls,'看涨',row.strike)}</span>{triple&&row.calls.length===1&&row.puts.length===1?<button title="同时选入看涨和看跌" aria-label={'同时选择 '+decimal.format(row.strike)+' Call 和 Put'} onClick={()=>{select(row.calls[0],'CALL',row.puts[0])}}>{decimal.format(row.strike)}</button>:<b>{decimal.format(row.strike)}</b>}<span>{buttons(row.puts,'看跌',row.strike)}</span>
    </div>)}
   </div>}
  </>}
 </div>
}

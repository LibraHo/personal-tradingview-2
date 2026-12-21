import {useEffect,useMemo,useRef,useState} from 'react';
import {workspaceView} from './workspaceModel';
import {watchSymbol} from './watchlistModel';

const decimal=new Intl.NumberFormat('zh-CN',{maximumFractionDigits:2,useGrouping:false});
type Market='US'|'CN';
type Item={code:string;side:'CALL'|'PUT';strike:number};
type Level={strike:number;calls:string[];puts:string[];nearest:boolean};
type Chain={expirations?:string[];contracts?:Item[]};
type Props={market:Market;symbol:string;selected:string;pick:(code:string)=>void;live:boolean};

async function request(symbol:string,expiry:string,signal:AbortSignal):Promise<Chain>{
 const query=new URLSearchParams({symbol,expiry,chain:'true'});
 const r=await fetch('/api/option-profile?'+query,{signal,cache:'no-store'});
 const result=await r.json();
 if(!r.ok)throw Error(typeof result.detail==='string'?result.detail:'期权查询失败');
 return result;
}

export default function PaperOptions({market,symbol,selected,pick,live}:Props){
 const [text,edit]=useState(symbol),[underlying,setUnderlying]=useState(symbol);
 const [dates,setDates]=useState<string[]>([]),[expiry,choose]=useState('');
 const [contracts,setContracts]=useState<Item[]>([]),[search,filter]=useState('');
 const [message,report]=useState(''),[price,quote]=useState<number>();
 const [revision,retry]=useState(0);
 const [expanded,expand]=useState(true);
 const list=useRef<HTMLDivElement>(null);
 const suggestions=market==='US'?['US.SPY','US.QQQ','US.AAPL','US.NVDA','US.TSLA']:['SH.510050','SH.510300','SZ.159919','SH.510500'];
 function find(raw:string){
  const code=watchSymbol(raw,market);
  if(!code){report('请填写有效标的代码');return}
  edit(code);setUnderlying(code);choose('');setDates([]);setContracts([]);filter('');retry(v=>v+1);
 }
 useEffect(()=>{
  if(!expanded)return;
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
 },[underlying,revision,expanded,live]);
 useEffect(()=>{
  if(!expanded||!expiry)return;
  const ctl=new AbortController(),signal=ctl.signal;
  setContracts([]);report('读取合约…');
  request(underlying,expiry,signal).then(result=>{
   if(signal.aborted)return;
   const items=result.contracts??[];
   setContracts(items);report(items.length?'':'该到期日暂无合约，可换日期或手动输入代码');
  }).catch(e=>{if(!signal.aborted)report(e.message)});
  return ()=>ctl.abort();
 },[underlying,expiry,expanded]);
 const {rows}=useMemo(()=>workspaceView<{rows:Level[]}>('paper',{chain:true,contracts,search,market,reference:live?price:null}),[contracts,search,market,price,live]);
 useEffect(()=>{
  const box=list.current;
  if(!box)return;
  const mark=box.querySelector<HTMLElement>('[data-nearest=true]');
  box.scrollTop=mark?mark.offsetTop-box.clientHeight/2:0;
 },[rows]);
 function buttons(codes:string[],side:string,strike:number){
  return codes.length?codes.map(code=><button key={code} aria-label={side+' '+decimal.format(strike)+' '+code} aria-pressed={selected===code}
   onClick={()=>{pick(code);expand(false)}}>{code}</button>):'—';
 }
 return <div className="paper-options">
  <div className="plan-actions"><button aria-expanded={expanded} onClick={()=>expand(!expanded)}>{expanded?'收起合约列表':'选择其他合约'}</button>
   <strong>{underlying} {expiry}</strong>{live&&price!=null&&<small>标的价 {decimal.format(price)}</small>}
   <small>选择合约后在上方载入。历史已到期合约可手动输入。</small>
  </div>
  {expanded&&<>
   <div className="paper-setup">
    <label>标的 <input aria-label="期权标的" value={text} onChange={e=>edit(e.target.value)} onKeyDown={e=>{if(e.key==='Enter'){e.preventDefault();find(text)}}}/></label>
    <button onClick={()=>find(text)}>查询</button>
    {suggestions.map(s=><button key={s} aria-pressed={underlying===s} onClick={()=>find(s)}>{s.replace('US.','')}</button>)}
   </div>
   <div className="paper-setup">
    <label>到期日 <select aria-label="期权到期日" disabled={!dates.length} value={expiry} onChange={e=>{setContracts([]);filter('');choose(e.target.value)}}>
     {dates.map(day=><option key={day}>{day}</option>)}
    </select></label>
    <input type="search" aria-label="筛选行权价或合约" placeholder="行权价 / 合约代码" value={search} onChange={e=>filter(e.target.value)}/>
    <small role="status">{message||(rows.length?rows.length+' 档行权价':'没有匹配的行权价')}</small>
   </div>
   {!!rows.length&&<div className="paper-chain" ref={list}>
    <div><strong>看涨 Call</strong><strong>行权价</strong><strong>看跌 Put</strong></div>
    {rows.map(row=><div key={row.strike} data-nearest={row.nearest}>
     <span>{buttons(row.calls,'看涨',row.strike)}</span><b>{decimal.format(row.strike)}</b><span>{buttons(row.puts,'看跌',row.strike)}</span>
    </div>)}
   </div>}
  </>}
 </div>
}

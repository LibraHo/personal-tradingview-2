import {useEffect,useMemo,useState,type ReactNode} from 'react';
import {workspaceView} from './workspaceModel';
import {watchSymbol} from './watchlistModel';
import {quoteRequests,subscribeQuotes} from './workspaceQuotes';
import type {StockQuote} from './watchQuoteRows';
import PaperStudies,{type PaperPlots} from './PaperStudies';
import type {Bar,Indicator} from './indicators';
import {readFillDay} from './fillChartHistory';
import {marketToday} from './reviewClient';
import PaperOptions from './PaperOptions';
import {catalog,periodLabel,isLongPeriod,type Period} from './indicatorControls';
import './trade-desk.css';

type Market='CN'|'US';
type Mode='live'|'replay'|'quiz';
type Account={id:string;name:string;initial:number};
type Props={market:Market;symbol:string;defaults:Indicator[];names:string[];chart:(symbol:string,bars:Bar[]|undefined,id:string,period:Period,index:number,active:boolean,activate:()=>void,plots:PaperPlots,quote?:StockQuote)=>ReactNode};
type Instrument={symbol:string;option:boolean;multiplier:number};
type Companion=Instrument&{owner:string;side?:'C'|'P';rows:Bar[];frames:[number,boolean][]};
type Run=Instrument&{companions:Companion[];period:Period;id:string;mode:Mode;rows:Bar[];start:number;end:number};
type Plan={error?:string;indices:number[];start:number;end:number};
type Book={
 cash:number;equity:number|null;profit:number|null;realized:number;price:number|null;
 stocks:string[];contracts:string[];
 positions:{option:boolean;symbol:string;qty:number;average:number;mark:number|null;pnl:number|null;multiplier:number}[];
 recent:{symbol:string;qty:number;price:number;buy:boolean;time:number;multiplier:number}[];
 ledger:string|null;error?:string;
};
const uid=()=>crypto.getRandomValues(new Uint32Array(3)).join('-');
function read(key:string,fallback:string){
 try{return localStorage.getItem(key)??fallback}catch{return null}
}
function accounts(key:string):Account[]{
 try{
  const saved=JSON.parse(read(key,'[]')??'[]');
  if(Array.isArray(saved)&&saved.length)return saved;
 }catch{/* Keep the default account accessible. */}
 return [{id:'default',name:'默认账户',initial:100000}];
}
function live(symbol:string):Run{
 return {id:'live',companions:[],period:'1m',symbol,option:false,multiplier:1,mode:'live',rows:[],start:0,end:0};
}

export default function PaperDesk(props:Props){
 const {market,symbol}=props;
 const key='nas-market:paper:accounts:'+market;
 const [list,setList]=useState(()=>accounts(key)),[selected,setSelected]=useState(0);
 const account=list[selected];
 const [creating,create]=useState(false);
 const [name,rename]=useState(''),[capital,amount]=useState('100000');
 const [input,edit]=useState(symbol),[option,contract]=useState(false);
 const [multiplier,multiply]=useState(market==='US'?'100':'10000');
 const [layout,setLayout]=useState(1);
 const [first,setFirst]=useState(''),[put,setPut]=useState('');
 const [period,setPeriod]=useState<Period>('1m');
 const [mode,choose]=useState<Mode>('live'),[day,date]=useState('');
 const [run,open]=useState(()=>live(symbol)),[error,issue]=useState('');
 const [request,load]=useState<AbortController>();
 const currency=market==='US'?'USD':'CNY';
 useEffect(()=>()=>request?.abort(),[request]);
 function add(){
  const next={name:name.trim(),id:uid(),initial:Number(capital)};
  if(!next.name||list.some(a=>a.name===next.name))return issue('请使用新的账户名称');
  const valid=workspaceView<Plan>('paper',{plan:true,market,account:true,initial:next.initial});
  if(valid.error)return issue(valid.error);
  const updated=[...list,next];
  try{localStorage.setItem(key,JSON.stringify(updated))}catch{return issue('账户保存失败')}
  setList(updated);setSelected(list.length);rename('');create(false);issue('');
 }
 const ticker=option?input.trim().toUpperCase():watchSymbol(input,market);
 const companions:Companion[]=(layout===1?[]:layout===2?[first]:[first,put]).map((code,i)=>({
  owner:ticker??'',symbol:code.trim().toUpperCase(),option:true,multiplier:Number(multiplier),
  side:layout===3?(i===0?'C':'P'):undefined,rows:[],frames:[]
 }));
 function restore(){
  issue('');edit(run.symbol);contract(run.option);multiply(String(run.companions[0]?.multiplier??(run.option?run.multiplier:market==='US'?100:10000)));
  setLayout(run.companions.length+1);setFirst(run.companions[0]?.symbol??'');setPut(run.companions[1]?.symbol??'');
  setPeriod(run.period);choose(run.mode);
 }
 async function start(){
  if(!ticker)return issue('请输入当前市场的证券代码');
  const instrument={period,symbol:ticker,option,multiplier:option?Number(multiplier):1};
  const base={plan:true,market,...instrument};
  for(const item of [instrument,...companions]){
   if(!item.symbol)return issue('请先选择所需的期权合约');
   const valid=workspaceView<Plan>('paper',{plan:true,market,...item});
   if(valid.error)return issue(item.symbol+' · '+valid.error);
  }
  if(layout===3&&companions[0].symbol===companions[1].symbol)return issue('请分别选择 Call 和 Put');
  if((option||layout>1)&&mode!=='live'&&!day)return issue('期权历史回放需要指定交易日期');
  issue('');
  if(mode==='live'){open({...live(ticker),...instrument,companions});return}
  const ctl=new AbortController();load(ctl);
  try{
   const days=isLongPeriod(period)||mode==='quiz'&&period!=='1m'?30:1;
   let bars:Bar[];
   if(day&&(layout>1||option||!isLongPeriod(period))){
    bars=await readFillDay(ticker,day,period,'regular',ctl.signal,days);
   }else{
    const r=await fetch('/api/bars?period='+period+'&mode=regular&adjustment=none&limit=5000&symbol='+encodeURIComponent(ticker),{signal:ctl.signal});
    const data=await r.json();
    if(!r.ok)throw Error(data.detail||'历史 K 线查询失败');
    bars=day&&Array.isArray(data.bars)?data.bars.filter((b:Bar)=>b.trade_date<=day):data.bars;
   }
   if(!Array.isArray(bars))throw Error('没有可用的历史 K 线');
   const plan=workspaceView<Plan>('paper',{...base,bars,quiz:mode==='quiz',seed:crypto.getRandomValues(new Uint32Array(1))[0]});
   if(plan.error)throw Error(plan.error);
   const rows=plan.indices.slice(0,plan.end).map(i=>bars[i]);
   const clock=rows.map(row=>row.time);
   for(const leg of companions){
    const data=await readFillDay(leg.symbol,day,period,'regular',ctl.signal,days);
    const aligned=workspaceView<{indices:number[];frames:[number,boolean][];error?:string}>('paper',{
     plan:true,market,...leg,bars:data??[],clock,
    });
    if(aligned.error)throw Error(leg.symbol+' · '+aligned.error);
    leg.rows=aligned.indices.slice(0,aligned.frames.at(-1)![0]).map(i=>data[i]);
    leg.frames=aligned.frames;
   }
   if(!ctl.signal.aborted)open({...instrument,companions,id:uid(),mode,rows,start:plan.start,end:plan.end});
  }catch(e){if(!ctl.signal.aborted)issue((e as Error).message)}
  finally{if(!ctl.signal.aborted)load(undefined)}
 }
 const pending=period!==run.period||mode!==run.mode||option!==run.option||ticker!==run.symbol||
  (option&&Number(multiplier)!==run.multiplier)||companions.length!==run.companions.length||
  companions.some((leg,i)=>leg.symbol!==run.companions[i].symbol||leg.multiplier!==run.companions[i].multiplier);
 return <section data-practice={run.mode} className="trade-desk paper-page" aria-label="模拟交易">
  <div className="desk-title desk-top"><h2>模拟交易 <small>{market==='US'?'美股':'A 股'} · {currency}</small></h2>
   <select aria-label="模拟账户" value={selected} onChange={e=>setSelected(+e.target.value)}>{list.map((a,i)=><option key={a.id} value={i}>{a.name} · {a.initial.toLocaleString()} {currency}</option>)}</select>
   <details open={creating} onToggle={e=>create(e.currentTarget.open)}><summary>新建账户</summary><div className="plan-actions">
    <input aria-label="账户名称" placeholder="账户名称" maxLength={24} value={name} onChange={e=>rename(e.target.value)}/>
    <label>初始资金 <input type="number" value={capital} onChange={e=>amount(e.target.value)}/></label><button onClick={add}>创建</button>
   </div></details>
   <small>每张图可单独选择主图和副图指标</small>
  </div>
  <fieldset disabled={!!request} className="paper-setup">
   <select aria-label="练习模式" value={mode} onChange={e=>choose(e.target.value as Mode)}>
    <option value="live">实时模拟</option><option value="replay">历史回放</option><option value="quiz">随机测验</option>
   </select>
   <select aria-label="模拟图表布局" value={layout} onChange={e=>{
    const count=Number(e.target.value);
    if(count>1&&option){setFirst(input);edit(symbol);contract(false)}
    setLayout(count);issue('');
   }}>
    <option value={1}>单图</option><option value={2}>双图 · 正股 + 期权</option><option value={3}>三图 · 正股 + Call + Put</option>
   </select>
   {layout===1&&<select aria-label="证券类型" value={option?'option':'stock'} onChange={e=>{contract(e.target.value==='option');edit(e.target.value==='option'?'':symbol)}}>
    <option value="stock">正股 / ETF</option><option value="option">期权</option>
   </select>}
   <label>周期 <select aria-label="模拟周期" value={period} onChange={e=>setPeriod(e.target.value as Period)}>
    {catalog.periods.map(p=><option key={p} value={p}>{periodLabel(p)}</option>)}
   </select></label>
   <input aria-label="模拟证券代码" placeholder={option?(market==='US'?'US.AAPL270115C200000':'SH.10000001'):'证券代码'} value={input} onChange={e=>edit(e.target.value)}/>
   {layout>1&&<label>{layout===2?'期权':'Call'} <input aria-label="第一份期权合约" placeholder="选择或输入合约" value={first} onChange={e=>setFirst(e.target.value)}/></label>}
   {layout===3&&<label>Put <input aria-label="Put 合约" placeholder="选择或输入合约" value={put} onChange={e=>setPut(e.target.value)}/></label>}
   {(option||layout>1)&&<label>合约乘数 <input type="number" value={multiplier} onChange={e=>multiply(e.target.value)}/></label>}
   {mode!=='live'&&<label>{isLongPeriod(period)||mode==='quiz'&&period!=='1m'?'截止日':'交易日'} <input type="date" max={marketToday(market)} value={day} onChange={e=>date(e.target.value)}/></label>}
   <button className="primary" onClick={start}>{request?'查询中…':mode==='live'?'载入行情':mode==='quiz'?'随机出题':'开始回放'}</button>
   {(option||layout>1)&&<PaperOptions day={day} onDay={date} market={market} symbol={layout>1?ticker||symbol:symbol} live={mode==='live'}
    selected={layout===1?[input]:layout===2?[first]:[first,put]} triple={layout===3}
    pick={(owner,code,side,other)=>{
     issue('');
     if(layout===1){edit(code);return}
     edit(owner);
     if(layout===2){setFirst(code);return}
     if(side==='CALL'){setFirst(code);setPut(other??(owner===ticker?put:''))}
     else{setPut(code);setFirst(other??(owner===ticker?first:''))}
    }}/>}
  </fieldset>
  <small>{option||layout>1?'请按合约规格核对乘数。仅使用合约自身的 K 线，缺失时无法交易。':mode!=='live'?'日期留空使用最近最多 5,000 根 K 线。':''} 实时账户保存在本浏览器。回放和测验使用独立练习资金，切换账户、离开或重新开始会结束本局。</small>
  {error?<p role="alert">{error} <button onClick={restore}>返回当前练习</button></p>:
   pending&&<p role="status">下方仍为 {run.symbol} · {periodLabel(run.period)}，请先载入新设置。</p>}
  <Session key={account.id+run.id+run.period+run.symbol+run.multiplier+run.companions.map(c=>c.symbol+':'+c.multiplier).join(',')} {...props} account={account} run={run} loading={pending||!!request||!!error}/>
 </section>
}

function Session({market,run,account,chart,loading,defaults,names}:Props&{account:Account;run:Run;loading:boolean}){
 const {symbol,mode,option,multiplier,period}=run;
 const history=mode!=='live',quiz=mode==='quiz';
 const key='nas-market:paper:'+market.toLowerCase()+':v1'+(account.id==='default'?'':':'+account.id);
 const [ledger,setLedger]=useState(()=>history?'[]':read(key,'[]'));
 const [active,activate]=useState(0),[shares,setShares]=useState(market==='CN'?'100':'1');
 const [lots,setLots]=useState('1'),[message,report]=useState('');
 const [cursor,seek]=useState(run.start),[speed,rate]=useState('60'),[playing,play]=useState(false);
 const [prediction,predict]=useState<number>();
 const [quotes,setQuotes]=useState<Record<string,StockQuote>>({});
 const [feeds,update]=useState<Record<string,{at:number;bars?:Bar[];warning:string}>>({});
 const legs=useMemo(()=>[run,...run.companions],[run]);
 const target=legs[active],multi=legs.length>1;
 const visible=useMemo(()=>legs.map((leg,i)=>{
  if(!history)return feeds[leg.symbol]?.bars;
  const count=i===0?cursor:run.companions[i-1].frames[cursor-1][0];
  return leg.rows.slice(0,count);
 }),[history,run,cursor,feeds,legs]);
 const last=visible[0]?.at(-1),done=cursor===run.end,locked=quiz&&prediction===undefined;
 const fresh=(code:string)=>history||Date.now()-(feeds[code]?.at??0)<45000;
 const prices:Record<string,{symbol:string;price:number|null}>=history?Object.fromEntries(legs.map((leg,i)=>{
  const exact=i===0||run.companions[i-1].frames[cursor-1][1];
  return [leg.symbol,{symbol:leg.symbol,price:exact?visible[i]?.at(-1)?.close??null:null}];
 })):quotes;
 const params={market,initial:account.initial,ledger,symbol:target.symbol,multiplier:target.multiplier,fresh:true,quotes:prices};
 const book=workspaceView<Book>('paper',params);
 const stocks=[...new Set([...(option?[]:[symbol]),...(book.stocks??[])])].join(',');
 const contracts=[...new Set([...legs.filter(leg=>leg.option).map(leg=>leg.symbol),...(book.contracts??[])])].join(',');
 const fmt=useMemo(()=>new Intl.NumberFormat('en-US',{style:'currency',currency:market==='CN'?'CNY':'USD',maximumFractionDigits:2}),[market]);
 const money=(v:number|null)=>v==null?'—':fmt.format(v);
 const stamp=(ms:number)=>new Date(ms).toLocaleString('zh-CN',{timeZone:market==='CN'?'Asia/Shanghai':'America/New_York',hour12:false});
 const delay=60000/Number(speed);
 const validSpeed=Number(speed)>=0.1&&Number(speed)<=600;
 useEffect(()=>{
  if(!history||!playing||done||locked||!validSpeed||loading)return;
  const timer=setTimeout(()=>seek(i=>Math.min(i+1,run.end)),delay);
  return ()=>clearTimeout(timer);
 },[cursor,playing,delay,done,locked,history,validSpeed,run.end,loading]);
 useEffect(()=>{
  if(history)return;
  const sync=(e:StorageEvent)=>{if(e.key===key||e.key===null)setLedger(read(key,'[]'))};
  window.addEventListener('storage',sync);
  return ()=>window.removeEventListener('storage',sync);
 },[history,key]);
 useEffect(()=>{
  if(history)return;
  const ctl=new AbortController();
  const timers=new Map<string,number>();
  const publish=(code:string,q?:StockQuote,bars?:Bar[],err='缺少报价')=>{
   if(ctl.signal.aborted)return;
   window.clearTimeout(timers.get(code));
   setQuotes(old=>{
    const next={...old};
    if(q)next[code]=q;else delete next[code];
    return next;
   });
   update(old=>({...old,[code]:{at:q?Date.now():0,bars,warning:q?'':err}}))
   if(q)timers.set(code,window.setTimeout(()=>publish(code,undefined,undefined,'快照更新超时'),45000));
  };
  const stockCodes=stocks.split(',').filter(Boolean);
  const stop=stocks?subscribeQuotes(quoteRequests(market,stocks),result=>{
   for(const code of stockCodes)publish(code,result.stale?undefined:result.quotes[code],undefined,result.stale?'快照已过期，暂停模拟成交':'缺少报价');
  },err=>stockCodes.forEach(code=>publish(code,undefined,undefined,err))):undefined;
  let next:number;
  async function refresh(){
   for(const code of contracts.split(',').filter(Boolean)){
    if(ctl.signal.aborted)return;
    try{
     const bars=await readFillDay(code,marketToday(market),period,'regular',ctl.signal,isLongPeriod(period)?30:1);
     const plan=workspaceView<Plan>('paper',{plan:true,market,symbol:code,option:true,multiplier:code===symbol?multiplier:1,bars:bars??[]});
     if(plan.error)throw Error(plan.error);
     const sorted=plan.indices.map(i=>bars[i]),bar=sorted.at(-1)!;
     publish(code,{symbol:code,price:bar.close,update_time:stamp(bar.time*1000)} as StockQuote,sorted);
    }catch(e){publish(code,undefined,undefined,(e as Error).message)}
   }
   if(!ctl.signal.aborted)next=window.setTimeout(refresh,20000);
  }
  if(contracts)void refresh();
  return ()=>{stop?.();ctl.abort();clearTimeout(next);timers.forEach(id=>clearTimeout(id))};
 },[stocks,contracts,market,history,symbol,multiplier,period]);
 const blocked=loading||locked||(done&&quiz);
 const tradable=(leg:Instrument)=>!blocked&&fresh(leg.symbol)&&prices[leg.symbol]?.price!=null;
 function trade(buy:boolean,leg:Instrument=target){
  if(!tradable(leg))return report('当前没有可成交的行情');
  if(!history&&read(key,'[]')!==ledger){setLedger(read(key,'[]'));report('账户已变动，请核对后重试');return}
  const qty=leg.option?lots:shares;
  const next=workspaceView<Book>('paper',{...params,symbol:leg.symbol,multiplier:leg.multiplier,buy,qty,time:history?last!.time*1000:Date.now()});
  if(!next.ledger)return report(next.error??'未成交');
  if(!history)try{localStorage.setItem(key,next.ledger)}catch{return report('本机无法保存，未成交')}
  setLedger(next.ledger);
  report(`已模拟${buy?'买入':'卖出'} ${leg.symbol} · ${qty} ${leg.option?'张':'股'} × ${money(next.price)}`);
 }
 if(book.error)return <p role="alert">{book.error}</p>;
 const startPrice=run.rows[run.start-1]?.close;
 const change=quiz&&done?last!.close-startPrice:0;
 const label=(i:number)=>i===0?(run.option?'期权':'正股'):legs.length===2?'期权':i===1?'Call':'Put';
 const status=(code:string)=>history?(prices[code]?.price==null?'本根缺报价':''):(feeds[code]?.warning||quotes[code]?.update_time||'等待行情');
 return <section className="desk-section paper-account">
  {multi&&<div className="paper-quick" role="group" aria-label="期权快捷买入">
   <label>模拟买入 <input aria-label="快捷期权张数" type="number" min="1" step="1" value={lots} onChange={e=>setLots(e.target.value)}/> 张</label>
   {run.companions.map((leg,i)=><button key={leg.symbol} aria-label={'买 '+label(i+1)} disabled={!tradable(leg)} onClick={()=>trade(true,leg)}>
    <strong>买 {label(i+1)}　{money(prices[leg.symbol]?.price??null)}</strong>
    <small>{leg.symbol} · ×{leg.multiplier}</small>
   </button>)}
  </div>}
  <div className="desk-title"><strong>{multi?'当前交易 · ':''}{target.symbol} · {money(book.price)} {target.option&&' × '+target.multiplier}</strong>
   <small>{periodLabel(period)} · {history?(quiz?'随机测验':'历史回放')+' · '+stamp(last!.time*1000):'实时模拟'} {status(target.symbol)}</small>
   {multi&&target.option?<b>{lots} 张</b>:<label><input aria-label="模拟数量" inputMode="numeric" value={target.option?lots:shares} onChange={e=>(target.option?setLots:setShares)(e.target.value)}/> {target.option?'张':'股'}</label>}
   <button className="primary" disabled={!tradable(target)} onClick={()=>trade(true)}>模拟买入</button>
   <button disabled={!tradable(target)} onClick={()=>trade(false)}>模拟卖出</button>
  </div>
  {quiz&&<div className="paper-setup"><strong>{multi?run.symbol+' · ':''}第 10 根 {periodLabel(period)} K 线收盘价相对 {money(startPrice)} 会如何变化？</strong>
   {['下跌','持平','上涨'].map((name,i)=><button key={name} aria-pressed={prediction===i-1} disabled={!locked} onClick={()=>predict(i-1)}>{name}</button>)}
   {done&&<strong role="status">{prediction===Math.sign(change)?'答对了':'未猜中'} · 实际变化 {(change/startPrice*100).toFixed(2)}% · 本局盈亏 {money(book.profit)}</strong>}
  </div>}
  {history&&<div className="paper-setup">
   <button disabled={locked||done||!validSpeed||loading} onClick={()=>play(!playing)}>{done?'回放结束':playing?'暂停':'播放'}</button>
   <button disabled={locked||done||loading} onClick={()=>{play(false);seek(i=>Math.min(i+1,run.end))}}>{period==='1m'?'下一分钟':'下一根 K 线'}</button>
   <label>{period==='1m'?'倍速':'每分钟根数'} <input aria-label="回放倍速" type="number" min="0.1" max="600" step="any" value={speed} onChange={e=>rate(e.target.value)}/></label>
   <small>{validSpeed?Number((delay/1000).toFixed(2))+' 秒 / 根':'输入 0.1 至 600'} · {cursor-run.start} / {run.end-run.start}</small>
   <progress value={cursor-run.start} max={run.end-run.start||1}/>
  </div>}
  {message&&<p role="status">{message}</p>}
  <div className="paper-stats">{Object.entries({'总资产':book.equity,'可用资金':book.cash,'累计盈亏':book.profit,'已实现盈亏':book.realized}).map(([label,v])=><div key={label}><small>{label}</small><b>{money(v)}</b></div>)}</div>
  {multi&&<small>点击图表切换交易标的。快捷买入只交易按钮上的合约。{history?'以正股时间为准，缺报价的合约暂停成交。':''}</small>}
  <div className="paper-charts" data-count={legs.length}>
   {legs.map((leg,i)=><div key={leg.symbol} className="paper-pane">
    {multi&&<button className="paper-select" aria-pressed={active===i} onClick={()=>activate(i)}>
     <strong>{label(i)} · {leg.symbol}</strong><span>{money(prices[leg.symbol]?.price??null)}</span><small>{status(leg.symbol)}</small>
    </button>}
    <PaperStudies key={label(i)} scope={market+':'+label(i)} defaults={defaults} names={names} symbol={leg.symbol} period={period}>
    {plots=>visible[i]?.length||(!history&&!leg.option)
     ?chart(leg.symbol,visible[i],run.id,period,i,active===i,()=>activate(i),plots,quotes[leg.symbol])
     :<p role="status">{status(leg.symbol)||'等待合约 K 线'}</p>}
    </PaperStudies>
   </div>)}
  </div>
  <small>{multi&&!history?'正股按快照、期权按各自最新 K 线收盘价模拟成交。':history||option?'按当前可见 K 线收盘价成交，仅启用基于已显示行情的本地指标。':'按常规时段行情快照成交。'} 仅模拟买入及卖出已有持仓，允许休市练习。未模拟交易所限制、费用、滑点、行权和到期结算。缺报价时不显示总资产。</small>
  <div className="paper-columns">
   <div><h3>持仓</h3>{!book.positions.length&&<small>暂无持仓</small>}
   {book.positions.map(p=><article key={p.symbol}>{p.symbol}　{p.qty} {!p.option?'股':'张 × '+p.multiplier} · 均价 {money(p.average)} · 现价 {money(p.mark)} · 浮盈亏 {money(p.pnl)}</article>)}</div>
   <div><h3>最近成交 <small>最多 50 笔</small></h3>{!book.recent.length&&<small>暂无成交</small>}
   {book.recent.map((f,i)=><article key={i}><small>{stamp(f.time)}</small>　{f.buy?'买入':'卖出'} {f.symbol}　{f.qty} {f.multiplier===1?'股':'张 × '+f.multiplier} × {money(f.price)}</article>)}</div>
  </div>
 </section>
}

import {useEffect,useMemo,useState,type ReactNode} from 'react';
import {workspaceView} from './workspaceModel';
import {watchSymbol} from './watchlistModel';
import {quoteRequests,subscribeQuotes} from './workspaceQuotes';
import type {StockQuote} from './watchQuoteRows';
import type {Bar} from './indicators';
import {readFillDay} from './fillChartHistory';
import {marketToday} from './reviewClient';
import PaperOptions from './PaperOptions';
import {catalog,periodLabel,isLongPeriod,type Period} from './indicatorControls';
import './trade-desk.css';

type Market='CN'|'US';
type Mode='live'|'replay'|'quiz';
type Account={id:string;name:string;initial:number};
type Props={market:Market;symbol:string;settings:()=>void;chart:(symbol:string,bars:Bar[]|undefined,id:string,period:Period,quote?:StockQuote)=>ReactNode};
type Instrument={symbol:string;option:boolean;multiplier:number};
type Run=Instrument&{period:Period;id:string;mode:Mode;rows:Bar[];start:number;end:number};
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
 return {id:'live',period:'1m',symbol,option:false,multiplier:1,mode:'live',rows:[],start:0,end:0};
}

export default function PaperDesk(props:Props){
 const {market,symbol,settings}=props;
 const key='nas-market:paper:accounts:'+market;
 const [list,setList]=useState(()=>accounts(key)),[selected,setSelected]=useState(0);
 const account=list[selected];
 const [creating,create]=useState(false);
 const [name,rename]=useState(''),[capital,amount]=useState('100000');
 const [input,edit]=useState(symbol),[option,contract]=useState(false);
 const [multiplier,multiply]=useState(market==='US'?'100':'10000');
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
 async function start(){
  const ticker=option?input.trim().toUpperCase():watchSymbol(input,market);
  if(!ticker)return issue('请输入当前市场的证券代码');
  const instrument={period,symbol:ticker,option,multiplier:option?Number(multiplier):1};
  const base={plan:true,market,...instrument};
  const valid=workspaceView<Plan>('paper',base);
  if(valid.error)return issue(valid.error);
  if(option&&mode!=='live'&&!day)return issue('期权历史回放需要指定交易日期');
  issue('');
  if(mode==='live'){open({...live(ticker),...instrument});return}
  const ctl=new AbortController();load(ctl);
  try{
   let bars:Bar[];
   if(day&&(option||!isLongPeriod(period))){
    const days=isLongPeriod(period)||mode==='quiz'&&period!=='1m'?30:1;
    bars=await readFillDay(ticker,day,period,'regular',ctl.signal,days);
   }
   else{
    const r=await fetch('/api/bars?period='+period+'&mode=regular&adjustment=none&limit=5000&symbol='+encodeURIComponent(ticker),{signal:ctl.signal});
    const data=await r.json();
    if(!r.ok)throw Error(data.detail||'历史 K 线查询失败');
    bars=day&&Array.isArray(data.bars)?data.bars.filter((b:Bar)=>b.trade_date<=day):data.bars;
   }
   if(!Array.isArray(bars))throw Error('没有可用的历史 K 线');
   const plan=workspaceView<Plan>('paper',{...base,bars,quiz:mode==='quiz',seed:crypto.getRandomValues(new Uint32Array(1))[0]});
   if(plan.error)throw Error(plan.error);
   const rows=plan.indices.slice(0,plan.end).map(i=>bars[i]);
   if(!ctl.signal.aborted)open({...instrument,id:uid(),mode,rows,start:plan.start,end:plan.end});
  }catch(e){if(!ctl.signal.aborted)issue((e as Error).message)}
  finally{if(!ctl.signal.aborted)load(undefined)}
 }
 const pending=period!==run.period||mode!==run.mode||option!==run.option||
  (option?input.trim().toUpperCase():watchSymbol(input,market))!==run.symbol||
  (option&&Number(multiplier)!==run.multiplier);
 return <section data-practice={run.mode} className="trade-desk paper-page" aria-label="模拟交易">
  <div className="desk-title desk-top"><h2>模拟交易 <small>{market==='US'?'美股':'A 股'} · {currency}</small></h2>
   <select aria-label="模拟账户" value={selected} onChange={e=>setSelected(+e.target.value)}>{list.map((a,i)=><option key={a.id} value={i}>{a.name} · {a.initial.toLocaleString()} {currency}</option>)}</select>
   <details open={creating} onToggle={e=>create(e.currentTarget.open)}><summary>新建账户</summary><div className="plan-actions">
    <input aria-label="账户名称" placeholder="账户名称" maxLength={24} value={name} onChange={e=>rename(e.target.value)}/>
    <label>初始资金 <input type="number" value={capital} onChange={e=>amount(e.target.value)}/></label><button onClick={add}>创建</button>
   </div></details>
   <button onClick={settings}>指标管理</button>
  </div>
  <fieldset disabled={!!request} className="paper-setup">
   <select aria-label="练习模式" value={mode} onChange={e=>choose(e.target.value as Mode)}>
    <option value="live">实时模拟</option><option value="replay">历史回放</option><option value="quiz">随机测验</option>
   </select>
   <select aria-label="证券类型" value={option?'option':'stock'} onChange={e=>{contract(e.target.value==='option');edit(e.target.value==='option'?'':symbol)}}>
    <option value="stock">正股 / ETF</option><option value="option">期权</option>
   </select>
   <label>周期 <select aria-label="模拟周期" value={period} onChange={e=>setPeriod(e.target.value as Period)}>
    {catalog.periods.map(p=><option key={p} value={p}>{periodLabel(p)}</option>)}
   </select></label>
   <input aria-label="模拟证券代码" placeholder={option?(market==='US'?'US.AAPL270115C200000':'SH.10000001'):'证券代码'} value={input} onChange={e=>edit(e.target.value)}/>
   {option&&<label>合约乘数 <input type="number" value={multiplier} onChange={e=>multiply(e.target.value)}/></label>}
   {mode!=='live'&&<label>{isLongPeriod(period)||mode==='quiz'&&period!=='1m'?'截止日':'交易日'} <input type="date" max={marketToday(market)} value={day} onChange={e=>date(e.target.value)}/></label>}
   <button className="primary" onClick={start}>{request?'查询中…':mode==='live'?'载入行情':mode==='quiz'?'随机出题':'开始回放'}</button>
   {option&&<PaperOptions market={market} symbol={symbol} live={mode==='live'} selected={input} pick={code=>{edit(code);issue('')}}/>}
  </fieldset>
  <small>{option?'请按合约规格核对乘数。仅使用合约自身的 K 线，缺失时无法交易。':mode!=='live'?'日期留空使用最近最多 5,000 根 K 线。':''} 实时账户保存在本浏览器。回放和测验使用独立练习资金，切换账户、离开或重新开始会结束本局。</small>
  {error?<p role="alert">{error} <button onClick={()=>{issue('');edit(run.symbol);contract(run.option);multiply(String(run.multiplier));setPeriod(run.period);choose(run.mode)}}>返回当前练习</button></p>:
   pending&&<p role="status">下方仍为 {run.symbol} · {periodLabel(run.period)}，请先载入新设置。</p>}
  <Session key={account.id+run.id+run.period+run.symbol+run.multiplier} {...props} account={account} run={run} loading={pending||!!request||!!error}/>
 </section>
}

function Session({market,run,account,chart,loading}:Props&{account:Account;run:Run;loading:boolean}){
 const {symbol,mode,option,multiplier,period}=run;
 const history=mode!=='live',quiz=mode==='quiz';
 const key='nas-market:paper:'+market.toLowerCase()+':v1'+(account.id==='default'?'':':'+account.id);
 const [ledger,setLedger]=useState(()=>history?'[]':read(key,'[]'));
 const [qty,size]=useState(market==='CN'&&!option?'100':'1'),[message,report]=useState('');
 const [cursor,seek]=useState(run.start),[speed,rate]=useState('60'),[playing,play]=useState(false);
 const [prediction,predict]=useState<number>();
 const [quotes,setQuotes]=useState<Record<string,StockQuote>>({});
 const [snapshot,update]=useState<{at:number;bars?:Bar[]}>({at:0});
 const [warning,warn]=useState('');
 const visible=useMemo(()=>history?run.rows.slice(0,cursor):snapshot.bars,[history,run,cursor,snapshot.bars]);
 const last=visible?.at(-1),done=cursor===run.end,locked=quiz&&prediction===undefined;
 const fresh=()=>history||Date.now()-snapshot.at<45000;
 const params={market,initial:account.initial,ledger,symbol,multiplier,fresh:fresh(),
  quotes:history?{[symbol]:{symbol,price:last?.close}}:quotes};
 const book=workspaceView<Book>('paper',params);
 const stocks=[...new Set([...(option?[]:[symbol]),...(book.stocks??[])])].join(',');
 const contracts=[...new Set([...(option?[symbol]:[]),...(book.contracts??[])])].join(',');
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
   if(code===symbol){warn(q?'':err);update({at:q?Date.now():0,bars})}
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
 function trade(buy:boolean){
  if(!history&&read(key,'[]')!==ledger){setLedger(read(key,'[]'));report('账户已变动，请核对后重试');return}
  const next=workspaceView<Book>('paper',{...params,fresh:fresh(),buy,qty,time:history?last!.time*1000:Date.now()});
  if(!next.ledger)return report(next.error??'未成交');
  if(!history)try{localStorage.setItem(key,next.ledger)}catch{return report('本机无法保存，未成交')}
  setLedger(next.ledger);
  report(`已模拟${buy?'买入':'卖出'} ${symbol} · ${qty} ${option?'张':'股'} × ${money(next.price)}`);
 }
 if(book.error)return <p role="alert">{book.error}</p>;
 const disabled=loading||locked||book.price==null||done&&quiz;
 const startPrice=run.rows[run.start-1]?.close;
 const change=quiz&&done?last!.close-startPrice:0;
 return <section className="desk-section paper-account">
  <div className="desk-title"><strong>{symbol} · {money(book.price)} {option&&' × '+multiplier}</strong>
   <small>{periodLabel(period)} · {history?(quiz?'随机测验':'历史回放')+' · '+stamp(last!.time*1000):'实时模拟 · '+(warning||quotes[symbol]?.update_time||'等待行情')}</small>
   <input aria-label="模拟数量" inputMode="numeric" value={qty} onChange={e=>size(e.target.value)}/> {option?'张':'股'}
   <button className="primary" disabled={disabled} onClick={()=>trade(true)}>模拟买入</button>
   <button disabled={disabled} onClick={()=>trade(false)}>模拟卖出</button>
  </div>
  {quiz&&<div className="paper-setup"><strong>第 10 根 {periodLabel(period)} K 线收盘价相对 {money(startPrice)} 会如何变化？</strong>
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
  {(visible||!option)?chart(symbol,visible,run.id,period,quotes[symbol]):<p>等待合约 K 线</p>}
  <small>{history||option?'按当前可见 K 线收盘价成交，仅启用基于已显示行情的本地指标。':'按常规时段行情快照成交。'} 仅模拟买入及卖出已有持仓，允许休市练习。未模拟交易所限制、费用、滑点、行权和到期结算。缺报价时不显示总资产。</small>
  <div className="paper-columns">
   <div><h3>持仓</h3>{!book.positions.length&&<small>暂无持仓</small>}
   {book.positions.map(p=><article key={p.symbol}>{p.symbol}　{p.qty} {!p.option?'股':'张 × '+p.multiplier} · 均价 {money(p.average)} · 现价 {money(p.mark)} · 浮盈亏 {money(p.pnl)}</article>)}</div>
   <div><h3>最近成交 <small>最多 50 笔</small></h3>{!book.recent.length&&<small>暂无成交</small>}
   {book.recent.map((f,i)=><article key={i}><small>{stamp(f.time)}</small>　{f.buy?'买入':'卖出'} {f.symbol}　{f.qty} {f.multiplier===1?'股':'张 × '+f.multiplier} × {money(f.price)}</article>)}</div>
  </div>
 </section>
}

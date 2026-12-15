import {useEffect,useRef,useState} from 'react';
import {useDraft} from './DailyReview';
import {marketToday,reviewModel,reviewRequest,journalRequest,type ReviewMarket,type ReviewDashboard,type DailyDraft,type DailyEntry} from './reviewClient';
import type {Plan,BookPage} from './tradeBookClient';
import './trade-desk.css';

type Hit={monitor_id:string;event_id:string;symbol:string;name:string;period:string;detected_at:number;confirmed:boolean;match:boolean;valid:boolean;delivery_kind:string};
const template=`【仓位和精力】底仓 ___ 股，做 T ___ 股。明天能否跟踪 5 分钟？___。不能跟盘就不主动做 T，原定防守照常。

【低开与破位】09:45 复查已收 5 分钟 K 线。守住 ___ 元，不因死叉卖出。未守住，处理 ___ 股。收回后再跌破的条件 ___，动作 ___。

【接回与放弃】30 分钟仍为金叉、5 分钟重新金叉并收回 ___ 元时复查。最高接回 ___ 元，防守 ___ 元，第一压力 ___ 元，最多 ___ 股。超过上限或扣费后不足 ___ R（例 1.5R）就放弃。`;
function Strategy({data,symbol}:{data:ReviewDashboard;symbol:string}){
 const initial=reviewModel<DailyDraft>('initial',{kind:'daily',entry:data.entry});
 const draft=useDraft('nas-review:daily:'+data.market+':'+data.day,initial);
 const [busy,setBusy]=useState(false),[message,report]=useState('');
 const change=(plan:string)=>{draft.change({...draft.value,plan});report('')};
 async function save(){
  setBusy(true);
  try{
   const result=await journalRequest<DailyEntry>('daily',data.market,data.day,draft.value);
   draft.saved(draft.value,result.revision);report('已保存到每日复盘');
  }catch(e){report((e as Error).message)}finally{setBusy(false)}
 }
 const text=draft.value.plan,addition=(text?'\n\n':'')+symbol+'\n'+template;
 return <section><header><strong>次日策略</strong><button disabled={busy||text.length+addition.length>5000} onClick={()=>change(text+addition)}>＋ 追加模板</button></header>
 <small>按复盘日期归档，与每日复盘共用整份草稿</small>
 <textarea aria-label="次日策略" value={text} disabled={busy} placeholder="写下明天要核对的条件、行动和放弃条件" onChange={e=>change(e.target.value)} maxLength={5000}/>
 <header><small role="status">{draft.storageIssue||message||(draft.dirty?'本机草稿 · 未同步':'已同步')}</small>
 <button disabled={busy||!draft.dirty} onClick={save}>{busy?'保存中…':'保存复盘'}</button></header></section>
}
export default function TradeDesk({market,symbol,close,chart,ledger}:{market:ReviewMarket;symbol:string;close:()=>void;chart:(symbol:string,period:string)=>void;ledger:()=>void}){
 const ref=useRef<HTMLDialogElement>(null);
 const [day,date]=useState(()=>marketToday(market)),[data,review]=useState<ReviewDashboard>();
 const [names,setNames]=useState<Record<string,string>>({});
 const [events,hits]=useState<Hit[]>(),[plans,track]=useState<Plan[]>(),[errors,issue]=useState<Record<string,string>>({});
 const [refresh,reload]=useState(0);
 useEffect(()=>{ref.current?.showModal()},[]);
 useEffect(()=>{
  const controller=new AbortController(),signal=controller.signal;
  review(undefined);
  const request=reviewModel<{path:string}>('refresh',{market,day,background:false,pending:false,aborted:false,hidden:false,editing:false});
  issue(old=>({...old,day:''}));
  reviewRequest<ReviewDashboard>(request.path,{signal}).then(d=>{if(!signal.aborted)review(d)}).catch(e=>{if(!signal.aborted)issue(old=>({...old,day:e.message}))});
  return ()=>controller.abort();
 },[day,market,refresh]);
 useEffect(()=>{
  const controller=new AbortController(),signal=controller.signal;
  const fail=(k:string,msg='')=>{if(!signal.aborted)issue(old=>({...old,[k]:msg}))};
  async function load(){
   try{
    const r=await fetch('/api/scanner/events?limit=50&market='+market,{signal,cache:'no-store'});
    if(!r.ok)throw Error('监控记录读取失败 '+r.status);
    const d=await r.json();
    if(!signal.aborted)hits(d.items.filter((v:Hit)=>v.match&&v.valid!==false).sort((a:Hit,b:Hit)=>b.detected_at-a.detected_at).slice(0,15));
    fail('events');
   }catch(e){fail('events',(e as Error).message)}
  }
  void load();
  fetch('/api/scanner/monitors?market='+market,{signal,cache:'no-store'}).then(r=>r.ok?r.json():null).then(d=>{
   if(!signal.aborted&&d?.items)setNames(Object.fromEntries(d.items.map((m:{id:string;name:string})=>[m.id,m.name])));
  }).catch(()=>{});

  const timer=setInterval(()=>{if(!document.hidden)void load()},30000);
  reviewRequest<BookPage>('ledger/book?market='+market,{signal}).then(book=>{
   if(!signal.aborted)track(book.plans.sort((a,b)=>Number(b.status==='active')-Number(a.status==='active')||b.updated_at.localeCompare(a.updated_at)));fail('plans');
  }).catch(e=>fail('plans',e.message));
  return ()=>{clearInterval(timer);controller.abort()};
 },[market,refresh]);
 const fmt=new Intl.DateTimeFormat('zh-CN',{timeZone:market==='US'?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});
 return <dialog ref={ref} className="trade-desk" aria-label="交易台" onCancel={close}>
  <header><strong>交易台 · {market==='US'?'美股':'A 股'}</strong><button onClick={()=>reload(n=>n+1)}>刷新</button><button onClick={close}>关闭</button></header>
  <div className="desk-grid">
   <section><header><strong>最近触发</strong><small>{market==='US'?'美东时间':'北京时间'}</small></header>
   {errors.events||(!events?'读取中…':!events.length?'暂无触发':'')}
   {events?.map(h=><button className="desk-row" key={h.event_id} onClick={()=>chart(h.symbol,h.period)}><strong>{h.name||h.symbol} · {h.period}</strong><span>{names[h.monitor_id]||'监控触发'}</span><small>{h.symbol} · {fmt.format(h.detected_at*1000)} · {h.confirmed?'已确认':'待确认'}{h.delivery_kind==='delayed'?' · 延迟':''}</small></button>)}</section>
   <div><label>复盘日期 <input type="date" value={day} onChange={e=>{if(e.target.value)date(e.target.value)}}/></label>
   {data?<Strategy key={day} data={data} symbol={symbol}/>:errors.day||'读取中…'}</div>
   <section><header><strong>计划跟踪</strong><button onClick={ledger}>交易档案</button></header>
   {errors.plans||(!plans?'读取中…':!plans.length?'暂无计划':'')}
   {plans?.map(p=><button className="desk-row" key={p.id} onClick={()=>chart(p.symbol,p.period)}><strong>{p.symbol} · {p.side==='BUY'?'买入':'卖出'} · {({active:'执行中',draft:'草稿',closed:'已结束',skipped:'已跳过'})[p.status]}</strong>
    <span>{p.trigger}</span><small>{p.period} · {p.size} · 止损 {p.stop??'未设'}</small></button>)}</section>
  </div>
 </dialog>
}

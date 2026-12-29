import {useEffect,useState} from 'react';
import {useDraft} from './DailyReview';
import {marketToday,reviewModel,reviewRequest,journalRequest,type ReviewMarket,type ReviewDashboard,type DailyDraft,type DailyEntry} from './reviewClient';
import type {RecordTarget} from './tradeBookClient';
import {events,EventRow,type Hit} from './MonitorInbox';
import MarketNews,{type FocusStory} from './MarketNews';
import PlanTracking from './PlanTracking';
import StrategyForm from './StrategyForm';
import './trade-desk.css';

function Strategy({data,symbol,selectDay}:{data:ReviewDashboard;symbol:string;selectDay:(day:string)=>void}){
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
 const [editing,edit]=useState(false);
 const text=draft.value.plan,separator=text.trim()?'\n\n':'';
 return <section className="desk-section desk-strategy">
  <div className="desk-title"><strong>策略</strong><input aria-label="策略日期" type="date" value={data.day} disabled={busy||editing} onChange={e=>{if(e.target.value)selectDay(e.target.value)}}/>{!editing&&<button disabled={busy} onClick={()=>edit(true)}>＋ 选择模板</button>}</div>
  {editing?<StrategyForm symbol={symbol} remaining={5000-text.length-separator.length} cancel={()=>edit(false)} append={s=>{change(text+separator+s);edit(false)}}/>:<>
   <textarea aria-label="策略" value={text} disabled={busy} placeholder="从模板开始，或直接写下观察条件、行动和放弃条件。" onChange={e=>change(e.target.value)} maxLength={5000}/>
   <div className="desk-title"><small role="status">{draft.storageIssue||message||(draft.dirty?'本机草稿 · 未同步':'对应每日复盘中的「策略与改进」')}</small>
   <button className="primary" disabled={busy||!draft.dirty} onClick={save}>{busy?'保存中…':'保存整份复盘'}</button></div>
   <small>保存会提交所选市场和日期的整份复盘草稿 · {text.length} / 5000</small>
  </>}
 </section>
}
export default function TradeDesk({market,symbol,monitors,chart,ledger,onLocate,initialNews}:{onLocate:(item:FocusStory)=>void;initialNews:boolean;market:ReviewMarket;symbol:string;monitors:()=>void;chart:(symbol:string,period:string)=>void;ledger:(target?:RecordTarget)=>void}){
 const [day,date]=useState(()=>marketToday(market)),[data,review]=useState<ReviewDashboard>();
 const [names,setNames]=useState<Record<string,string>>({});
 const [rows,hits]=useState<Hit[]>(),[errors,issue]=useState<Record<string,string>>({});
 const [planNews,openNews]=useState(initialNews);
 const [refresh,reload]=useState(0),[tab,select]=useState(0);
 useEffect(()=>{
  const controller=new AbortController(),signal=controller.signal;
  review(undefined);
  const request=reviewModel<{path:string}>('refresh',{market,day,background:false,pending:false,aborted:false,hidden:false,editing:false});
  issue(old=>({...old,day:''}));
  reviewRequest<ReviewDashboard>(request.path,{signal}).then(d=>{if(!signal.aborted)review(d)}).catch(e=>{if(!signal.aborted)issue(old=>({...old,day:e.message}))});
  return ()=>controller.abort();
 },[day,market]);
 useEffect(()=>{
  const ctl=new AbortController(),signal=ctl.signal;
  let pending=false;
  async function load(){
   if(pending||document.hidden)return;
   pending=true;
   try{
    const page=await events(0,0,market,signal,30);
    if(!signal.aborted){hits(page.items);issue(old=>({...old,events:''}))}
   }catch(e){if(!signal.aborted)issue(old=>({...old,events:(e as Error).message}))}
   finally{pending=false}
  }
  void load();
  fetch('/api/scanner/monitors?market='+market,{signal,cache:'no-store'}).then(r=>r.ok?r.json():null).then(d=>{
   if(!signal.aborted&&d?.items)setNames(Object.fromEntries(d.items.map((m:{id:string;name:string})=>[m.id,m.name])));
  }).catch(()=>{});
  const timer=setInterval(load,15000);
  document.addEventListener('visibilitychange',load);
  return ()=>{clearInterval(timer);ctl.abort();document.removeEventListener('visibilitychange',load)};
 },[market,refresh]);
 return <section className="trade-desk" aria-label="交易台">
  <div className="desk-title desk-top"><h2>交易台 <small>{market==='US'?'美股':'A 股'}</small></h2>
   <div>{market==='CN'&&<button aria-pressed={planNews} onClick={()=>{openNews(v=>!v);select(0)}}>计划快讯</button>} <button onClick={()=>reload(n=>n+1)}>刷新动态</button></div>
  </div>
  <div className="desk-tabs">{[planNews?'计划快讯':'最近触发','策略','计划跟踪'].map((t,i)=><button key={t} aria-pressed={tab===i} onClick={()=>select(i)}>{t}</button>)}</div>
  <div className="desk-grid" data-tab={tab}>
   {planNews&&market==='CN'?<section className="desk-section"><MarketNews plans symbol={symbol} refresh={refresh} onLocate={onLocate} close={()=>openNews(false)}/></section>:<section className="desk-section"><div className="desk-title"><strong>最近触发</strong><button onClick={monitors}>行情监控 ↗</button></div>
   {errors.events||(!rows?'读取中…':!rows.length?'暂无触发':'')}
   <div className="desk-scroll">{rows?.map(h=><EventRow key={h.cursor} hit={h} name={names[h.monitor_id]} open={()=>h.news_title?onLocate({symbol:h.symbol,day:h.news_day||'',title:h.news_title}):chart(h.symbol,h.period)}/>)}</div></section>}
   {data&&data.day===day&&data.market===market?<Strategy key={market+day} data={data} symbol={symbol} selectDay={date}/>:<section className="desk-section"><div className="desk-title"><strong>策略</strong><input aria-label="策略日期" type="date" value={day} onChange={e=>{if(e.target.value)date(e.target.value)}}/></div>{errors.day||'读取中…'}</section>}
   <PlanTracking market={market} refresh={refresh} ledger={ledger} chart={chart}/>
  </div>
 </section>
}

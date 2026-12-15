import {useState,useEffect} from 'react';
import {PlanFillManager} from './TradeBook';
import {bookModel,ledgerRequest,mergeBookRows,type Plan,type BookPage,type RecordTarget} from './tradeBookClient';
import type {ReviewMarket} from './reviewClient';

export default function PlanTracking({market,refresh,ledger,chart}:{market:ReviewMarket;refresh:number;ledger:(target?:RecordTarget)=>void;chart:(s:string,p:string)=>void}){
 const [rows,track]=useState<Plan[]>([]),[error,fail]=useState(''),[busy,wait]=useState(true);
 const [filter,search]=useState(''),[selected,select]=useState(''),[version,reload]=useState(0);
 const [plan,detail]=useState<Plan>(),[issue,report]=useState('');
 useEffect(()=>{
  const ctl=new AbortController();
  async function load(){
   let offset:number|null=0,plans:Plan[]=[];
   wait(true);fail('');
   do{
    const path:string=bookModel('query',{offset,symbol:'',asset:'all'});
    const page:BookPage=await ledgerRequest(market,path,'GET',undefined,ctl.signal);
    plans=mergeBookRows(plans,page.plans);
    if(page.next_offset!=null&&page.next_offset<=offset)throw Error('计划分页异常');
    offset=page.plans.length<100?null:page.next_offset;
   }while(offset!=null);
   if(!ctl.signal.aborted)track(plans.sort((a,b)=>Number(b.status==='active')-Number(a.status==='active')||b.updated_at.localeCompare(a.updated_at)));
  }
  void load().catch(e=>{if(!ctl.signal.aborted)fail(e.message)}).finally(()=>{if(!ctl.signal.aborted)wait(false)});
  return ()=>ctl.abort();
 },[market,refresh]);
 useEffect(()=>{
  detail(undefined);report('');
  if(!selected)return;
  const ctl=new AbortController();
  const path=bookModel<string>('detail',{kind:'plan',id:selected});
  ledgerRequest<Plan>(market,path,'GET',undefined,ctl.signal).then(p=>{if(!ctl.signal.aborted)detail(p)}).catch(e=>{if(!ctl.signal.aborted)report(e.message)});
  return ()=>ctl.abort();
 },[selected,market,version,refresh]);
 const [pending,showPending]=useState(false);
 const due=rows.filter(p=>p.status==='closed'&&!p.reflection);
 const list=(pending?due:rows).filter(p=>(p.symbol+' '+p.trigger).toLowerCase().includes(filter.toLowerCase().trim()));
 return <section className="desk-section desk-track"><div className="desk-title"><strong>计划跟踪</strong><button onClick={()=>ledger()}>交易档案 ↗</button></div>
  <input type="search" placeholder="搜索代码或计划条件" aria-label="搜索交易计划" value={filter} onChange={e=>search(e.target.value)}/>
  {(pending||due.length>0)&&<button type="button" aria-pressed={pending} onClick={()=>showPending(!pending)}>{pending?'查看全部计划':'待复盘 · '+due.length}</button>}
  {error||(!list.length&&(busy?'读取计划中…':filter?'没有匹配的计划':'暂无计划'))}
  <div className="desk-scroll">{list.map(p=><article key={p.id}>
   <button type="button" className="plan-summary" title="查看计划详情" onClick={()=>ledger({kind:"plan",id:p.id,symbol:p.symbol})}>
    <span className="plan-heading"><strong>{p.symbol} · {p.side==='BUY'?'买入':'卖出'}</strong><small>{({active:'执行中',draft:'草稿',closed:p.reflection?'已复盘':'待复盘',skipped:'已跳过'})[p.status]} ›</small></span>
    <span className="plan-trigger">{p.trigger}</span><small>{p.period} · {p.size} · 止损 {p.stop??'未设'}</small>
   </button>
   <div className="plan-actions"><button aria-expanded={selected===p.id} onClick={()=>select(selected===p.id?'':p.id)}>{selected===p.id?'收起关联':'关联成交'}</button>
   <button onClick={()=>chart(p.symbol,p.period)}>查看行情</button></div>
   {selected===p.id&&(issue||(!plan||plan.id!==p.id?'读取成交中…':<PlanFillManager key={p.id} market={market} plan={plan} openRecord={ledger} onChange={()=>reload(n=>n+1)}/>))}
  </article>)}</div>
 </section>
}

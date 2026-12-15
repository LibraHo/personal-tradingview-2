import {useEffect,useRef,useState} from 'react';
import {createPortal} from 'react-dom';
import {Bell,ArrowUpRight,X} from 'lucide-react';
import './monitor-inbox.css';

export type Hit={cursor:number;event_id:string;monitor_id:string;monitor_name?:string;symbol:string;name:string;market:string;period:string;detected_at:number;confirmed:boolean;delivery_kind:string};
type Page={items:Hit[];has_more:boolean;next_cursor:number};
export async function events(before:number,after:number,market:string,signal:AbortSignal,limit=40){
 const q=new URLSearchParams({limit:String(limit),before:String(before),after:String(after)});
 if(market)q.set('market',market);
 const r=await fetch('/api/scanner/events?'+q,{signal,cache:'no-store'});
 if(!r.ok)throw Error('触发记录读取失败 '+r.status);
 const page:Page=await r.json();
 if(!Array.isArray(page.items)||page.items.some((e,i)=>!Number.isSafeInteger(e.cursor)||e.cursor<=after||(before&&e.cursor>=before)||(i&&page.items[i-1].cursor<=e.cursor)))throw Error('触发记录顺序异常，请刷新');
 return page;
}
const key='nas-market:monitor-inbox:';
function stored(field:string){
 try{return Number(localStorage.getItem(key+field))||0}catch{return 0}
}
export function EventRow({hit:h,open,name}:{hit:Hit;open:()=>void;name?:string}){
 const time=new Date(h.detected_at*1000).toLocaleString('zh-CN',{timeZone:h.market==='US'?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});
 return <button className="event-row" onClick={open}>
  <strong>{h.name||h.symbol} · {h.period}</strong><time>{time} {h.market==='US'?'美东':'北京'}</time>
  <span>{h.monitor_name||name||h.symbol}</span><small>{h.confirmed?'已确认':'预警'}{h.delivery_kind==='delayed'?' · 延迟':''}</small>
 </button>
}
export default function MonitorInbox({chart,monitors}:{chart:(h:Hit)=>void;monitors:()=>void}){
 const [open,toggle]=useState(false),[list,setList]=useState<Hit[]>([]),[more,setMore]=useState(false);
 const [clear,setClear]=useState(()=>stored('clear')),[read,setRead]=useState(()=>stored('read'));
 const [error,fail]=useState(''),[limit,count]=useState(40),[busy,wait]=useState(false),[warning,warn]=useState('');
 const seen=useRef<number|null>(null);
 const [notice,announce]=useState('');
 useEffect(()=>{if(notice){const timer=setTimeout(()=>announce(''),5200);return ()=>clearTimeout(timer)}},[notice]);
 const button=useRef<HTMLButtonElement>(null),menu=useRef<HTMLDivElement>(null);
 const latest=list[0]?.cursor||0,unread=list.filter(h=>h.cursor>read).length;
 function mark(field:'clear'|'read'){
  const n=Math.max(stored(field),latest);
  try{localStorage.setItem(key+field,String(n))}catch{warn('浏览器未允许保存，刷新后状态会重置')}
  if(field==='read')setRead(n);
  else{setClear(n);setList([]);count(40);setMore(false)}
 }
 useEffect(()=>{
  const sync=()=>{setRead(stored('read'));setClear(stored('clear'))};
  window.addEventListener('storage',sync);
  return ()=>window.removeEventListener('storage',sync);
 },[]);
 useEffect(()=>{
  const ctl=new AbortController();
  let pending=false;
  async function load(){
   if(pending||document.hidden)return;
   pending=true;wait(true);
   try{
    let rows:Hit[]=[],next=0,hasMore=false;
    do{
     const page=await events(next,clear,'',ctl.signal,Math.min(100,limit-rows.length));
     rows=rows.concat(page.items);hasMore=page.has_more;
     next=page.next_cursor;
     if(!page.items.length)break;
    }while(hasMore&&rows.length<limit);
    if(!ctl.signal.aborted){
     const top=rows[0]?.cursor??clear;
     if(!open&&seen.current!==null&&top>seen.current&&rows.length){const n=rows.filter(h=>h.cursor>seen.current!).length;announce('新增 '+n+(hasMore&&n===rows.length?'+':'')+' 条监控触发')}
     seen.current=Math.max(top,seen.current??0);setList(rows);setMore(hasMore);fail('')
    }
   }catch(e){if(!ctl.signal.aborted)fail((e as Error).message)}
   finally{pending=false;if(!ctl.signal.aborted)wait(false)}
  }
  void load();
  const timer=setInterval(load,15000);
  document.addEventListener('visibilitychange',load);
  return ()=>{ctl.abort();clearInterval(timer);document.removeEventListener('visibilitychange',load)};
 },[clear,limit,open]);
 useEffect(()=>{
  if(!open)return;
  const outside=(e:PointerEvent)=>{if(!menu.current?.contains(e.target as Node)&&!button.current?.contains(e.target as Node))toggle(false)};
  const escape=(e:KeyboardEvent)=>{if(e.key==='Escape'){toggle(false);button.current?.focus()}};
  document.addEventListener('pointerdown',outside);document.addEventListener('keydown',escape);
  return ()=>{document.removeEventListener('pointerdown',outside);document.removeEventListener('keydown',escape)};
 },[open]);
 return <><button ref={button} className="icon-button inbox-button" aria-expanded={open} aria-label={'监控通知，'+unread+' 条未读'} title="监控通知" onClick={()=>{announce("");toggle(!open);if(open)count(40)}}>
  <Bell size={17}/>{unread>0&&<b>{unread}{more&&unread===list.length?'+':''}</b>}
 </button>
 {!open&&notice&&createPortal(<button className="inbox-toast" role="status" onClick={()=>{announce('');toggle(true)}}>{notice} · 查看</button>,document.body)}
 {open&&createPortal(<div className="monitor-inbox" ref={menu} role="dialog" aria-label="监控通知">
  <div className="desk-title"><strong>监控通知</strong><button onClick={()=>{toggle(false);monitors()}}>行情监控 <ArrowUpRight size={14}/></button><button aria-label="关闭通知" onClick={()=>toggle(false)}><X size={16}/></button></div>
  <div className="inbox-actions"><small>A 股与美股</small><button disabled={!unread} onClick={()=>mark('read')}>全部已读</button><button disabled={!latest} onClick={()=>{if(confirm('清除本浏览器截至当前的全部监控通知？监控历史和外部推送不受影响。'))mark('clear')}}>清除通知</button></div>
  {warning&&<p role="alert">{warning}</p>}{error&&<p role="alert">{error}</p>}
  <div className="inbox-scroll">{list.map(h=><div className={h.cursor>read?'unread':''} key={h.cursor}><EventRow hit={h} open={()=>{toggle(false);chart(h)}}/></div>)}
   {!list.length&&!error&&<p>{busy?'读取中…':'暂无新通知'}</p>}
   {more&&<button disabled={busy} onClick={()=>count(n=>n+40)}>加载更早通知</button>}
  </div>
 </div>,document.body)}</>
}

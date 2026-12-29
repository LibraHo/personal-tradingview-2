import {useEffect,useRef,useState} from 'react';
import {createPortal} from 'react-dom';
import {Bell,ArrowUpRight,X} from 'lucide-react';
import './monitor-inbox.css';

export type Hit={news_day?:string;news_title?:string;news_label?:string;cursor:number;event_id:string;monitor_id:string;monitor_name?:string;symbol:string;name:string;market:string;period:string;detected_at:number;confirmed:boolean;delivery_kind:string};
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
async function inbox(signal?:AbortSignal,field?:'clear'|'read',cursor?:number){
 const r=await fetch('/api/scanner/inbox'+(field?'?field='+field+'&cursor='+cursor:''),{
  method:field?'POST':'GET',signal,cache:'no-store',...(field?{headers:{'Content-Type':'application/json'},body:'{}'}:{})
 });
 if(!r.ok)throw Error('同步失败');
 const data=await r.json();
 if(!Number.isSafeInteger(data.clear)||!Number.isSafeInteger(data.read)||data.clear<0||data.read<data.clear)throw Error('进度无效');
 return data as {clear:number;read:number};
}
export function EventRow({hit:h,open,name}:{hit:Hit;open:()=>void;name?:string}){
 const time=new Date(h.detected_at*1000).toLocaleString('zh-CN',{timeZone:h.market==='US'?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});
 const label=h.name||h.symbol,period=h.news_title?'新闻':h.period;
 const reason=h.news_title||h.monitor_name||name||h.symbol;
 const zone=h.market==='US'?'美东':'北京';
 const status=h.news_label||(h.confirmed?'已确认':'预警');
 return <button className="event-row" onClick={open}>
  <span className="event-heading"><strong title={label+' · '+h.symbol}>{label}</strong><span className="event-period">{period}</span></span>
  <time dateTime={new Date(h.detected_at*1000).toISOString()}>{time} {zone}</time>
  <span className="event-reason">{reason}</span>
  <span className="event-status"><span className={h.confirmed?'':'event-warning'}>{status}</span>{h.delivery_kind==='delayed'&&<span className="event-warning">延迟</span>}</span>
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
 const [markets,setMarkets]=useState(()=>{try{return localStorage.getItem(key+'markets')??'CN,US'}catch{return 'CN,US'}});
 const [progress,localProgress]=useState(0);
 const single=markets==='CN'||markets==='US';
 const cutoff=single?Math.max(clear,stored(markets+':clear')):clear;
 const visible=list.filter(h=>markets.includes(h.market)&&h.cursor>stored(h.market+':clear')&&h.cursor>clear);
 const isUnread=(h:Hit)=>h.cursor>Math.max(read,stored(h.market+':read'));
 const latest=visible[0]?.cursor||0,unread=visible.filter(isUnread).length;
 function changeMarket(m:string){
  const next=['CN','US'].filter(k=>k===m?!markets.includes(k):markets.includes(k)).join(',');
  setMarkets(next);count(40);announce('');seen.current=null;setList([]);setMore(false);
  try{localStorage.setItem(key+'markets',next)}catch{}
 }
 const floor=useRef(clear);
 const [remote,setRemote]=useState<number>();
 const [saving,save]=useState(false);
 function apply(progress:{clear:number;read:number}){
  const cutoff=Math.max(floor.current,stored('clear'),progress.clear);
  const viewed=Math.max(cutoff,stored('read'),progress.read);
  try{localStorage.setItem(key+'clear',String(cutoff));localStorage.setItem(key+'read',String(viewed))}catch{}
  if(cutoff>floor.current){
   floor.current=cutoff;setClear(cutoff);setList(old=>old.filter(h=>h.cursor>cutoff));setMore(false);count(40);announce('');
  }
  setRead(old=>Math.max(old,viewed));
 }
 async function mark(field:'clear'|'read',cursor=latest){
  if(!cursor||saving)return;
  if(single){
   try{
    localStorage.setItem(key+markets+':read',String(Math.max(stored(markets+':read'),cursor)));
    if(field==='clear')localStorage.setItem(key+markets+':clear',String(cursor));
    localProgress(n=>n+1);
   }catch{warn('此浏览器无法保存通知进度')}
   return;
  }
  save(true);
  try{const state=await inbox(undefined,field,cursor);apply(state);setRemote(state.clear);warn('')}
  catch{warn('未能同步到 NAS，请重试。原通知仍保留。')}
  finally{save(false)}
 }
 useEffect(()=>{
  const sync=(e:StorageEvent)=>{if(e.key?.startsWith(key))apply({read:stored('read'),clear:stored('clear')})};
  window.addEventListener('storage',sync);
  return ()=>window.removeEventListener('storage',sync);
 },[]);
 useEffect(()=>{
  if(!markets){wait(false);fail('');return}
  const ctl=new AbortController();
  let pending=false;
  async function load(){
   if(pending||document.hidden||ctl.signal.aborted)return;
   pending=true;wait(true);
   try{
    let synced=true;
    try{
     const state=await inbox(ctl.signal);
     if(ctl.signal.aborted)return;
     apply(state);setRemote(state.clear);
    }catch{synced=false}
    if(ctl.signal.aborted)return;
    let rows:Hit[]=[],next=0,hasMore=false;
    do{
     const page=await events(next,Math.max(cutoff,floor.current),single?markets:'',ctl.signal,Math.min(100,limit-rows.length));
     rows=rows.concat(page.items.filter(h=>h.cursor>stored(h.market+':clear')));hasMore=page.has_more;
     if(page.has_more&&(!page.next_cursor||next&&page.next_cursor>=next))throw Error('通知分页异常');
     next=page.next_cursor;
     if(ctl.signal.aborted)return;
     if(!page.items.length)break;
    }while(hasMore&&rows.length<limit);
    if(!ctl.signal.aborted){
     rows=rows.filter(h=>h.cursor>floor.current&&h.cursor>stored(h.market+':clear')&&markets.includes(h.market));
     const top=rows[0]?.cursor??floor.current;
     if(!open&&seen.current!==null&&top>seen.current&&rows.length){const n=rows.filter(h=>h.cursor>seen.current!).length;announce('新增 '+n+(hasMore&&n===rows.length?'+':'')+' 条监控触发')}
     seen.current=Math.max(top,seen.current??0);setList(rows);setMore(hasMore);fail(synced?'':'暂时无法同步已读和清除进度')
    }
   }catch(e){if(!ctl.signal.aborted)fail((e as Error).message)}
   finally{pending=false;if(!ctl.signal.aborted)wait(false)}
  }
  void load();
  const timer=setInterval(load,15000);
  document.addEventListener('visibilitychange',load);
  return ()=>{ctl.abort();clearInterval(timer);document.removeEventListener('visibilitychange',load)};
 },[clear,limit,open,markets,progress]);
 useEffect(()=>{
  if(!open)return;
  const outside=(e:PointerEvent)=>{if(!menu.current?.contains(e.target as Node)&&!button.current?.contains(e.target as Node))toggle(false)};
  const escape=(e:KeyboardEvent)=>{if(e.key==='Escape'){toggle(false);button.current?.focus()}};
  document.addEventListener('pointerdown',outside);document.addEventListener('keydown',escape);
  return ()=>{document.removeEventListener('pointerdown',outside);document.removeEventListener('keydown',escape)};
 },[open]);
 return <><button ref={button} className="icon-button inbox-button" aria-expanded={open} aria-label={'监控通知，'+unread+' 条未读'} title="监控通知" onClick={()=>{announce("");toggle(!open);if(open)count(40)}}>
  <Bell size={17}/>{unread>0&&<b>{unread}{more&&unread===visible.length?'+':''}</b>}
 </button>
 {!open&&notice&&createPortal(<button className="inbox-toast" role="status" onClick={()=>{announce('');toggle(true)}}>{notice} · 查看</button>,document.body)}
 {open&&createPortal(<div className="monitor-inbox" ref={menu} role="dialog" aria-label="监控通知">
  <div className="desk-title">
   <strong>监控通知</strong>
   <div className="inbox-markets" role="group" aria-label="接收站内通知的市场">
    {['CN','US'].map(m=><label key={m}>
     <input type="checkbox" checked={markets.includes(m)} disabled={saving} onChange={()=>changeMarket(m)}/>
     {m==='CN'?'A 股':'美股'}
    </label>)}
   </div>
   <button className="inbox-link" aria-label="行情监控" title="行情监控" onClick={()=>{toggle(false);monitors()}}><span>行情监控</span><ArrowUpRight size={14}/></button>
   <button aria-label="关闭通知" onClick={()=>toggle(false)}><X size={16}/></button>
  </div>
  <div className="inbox-actions"><small>{!markets?'站内通知已关闭':<>{unread?unread+(more&&unread===visible.length?'+':'')+' 条未读':'无未读'}{single&&' · 仅本机'}</>}</small><button disabled={!unread||saving} onClick={()=>mark('read')}>全部已读</button><button disabled={!latest||saving} onClick={()=>{if(confirm(single?'只在本机清除当前市场的通知，其他市场不受影响。':'清除共享工作区截至当前的通知？局域网和外网将同步清除。监控历史和外部推送不受影响。'))mark('clear')}}>清除通知</button></div>
  {!single&&markets&&remote!=null&&clear>remote&&<button disabled={saving} onClick={()=>{if(confirm('将此浏览器过去已清除的通知同步清除到整个工作区？'))void mark('clear',clear)}}>同步本机旧清除记录</button>}
  {warning&&<p role="alert">{warning}</p>}{error&&<p role="alert">{error}</p>}
  <div className="inbox-scroll">{visible.map(h=><div className={isUnread(h)?'unread':''} key={h.cursor}><EventRow hit={h} open={()=>{toggle(false);chart(h)}}/></div>)}
   {!visible.length&&!error&&<p>{!markets?'勾选上方市场即可恢复显示。后台监控和外部推送将继续运行。':busy?'读取中…':'暂无新通知'}</p>}
   {more&&<button disabled={busy} onClick={()=>count(n=>n+40)}>加载更早通知</button>}
  </div>
 </div>,document.body)}</>
}

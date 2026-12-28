import {useEffect,useState} from 'react';
import {ArrowUpRight} from 'lucide-react';
import {scannerApi} from './scannerClient';
import {formatScanTime} from './ScanJobHistory';

type Signal={cursor:number;symbol:string;name:string;news_title:string;news_label:string;news_day:string;detected_at:number;news_level:number;news_upgrade:boolean};
export function storyHref(h:{symbol:string;news_day?:string;news_title?:string}){
 return '/news/chart?'+new URLSearchParams({symbol:h.symbol,day:h.news_day||'',title:h.news_title||''});
}

export function NewsConditions(){
 const [source,setSource]=useState('正在读取新闻状态…');
 useEffect(()=>{
  const ctrl=new AbortController();
  const read=async(path:string)=>{
   const r=await fetch('/api/news/'+path,{signal:ctrl.signal,cache:'no-store'});
   if(!r.ok)throw Error();
   return r.json();
  };
  Promise.all([read('health'),read('analysis/status')]).then(([h,a])=>{
   setSource((['collect','trial'].includes(h.mode)?'自动采集已开启':'仅使用缓存，等待新闻更新')+' · 自动复核'+(a.auto?'已开启':'已关闭'));
  }).catch(()=>{if(!ctrl.signal.aborted)setSource('暂时无法读取新闻状态')});
  return ()=>ctrl.abort();
 },[]);
 return <div className="mt-news-conditions">
  <h3>重要新闻与计划风险</h3>
  <p><strong>自选与计划标的</strong>　最近 7 天新增的重要新闻和公告。</p>
  <p><strong>生效中的交易计划</strong>　计划更新后的重要事件、未来 3 天财报，以及 AI 复核发现的重大风险。</p>
  <p>跟随新闻缓存更新。相同事件合并提醒，风险升级时再通知。创建和恢复时跳过已有消息。</p>
  <div><span>{source}</span><a href="/news" target="_blank" rel="noreferrer">新闻中心 <ArrowUpRight size={14}/></a></div>
 </div>
}

export function NewsHistory({id}:{id:string}){
 const [rows,setRows]=useState<Signal[]>([]),[more,setMore]=useState(false),[before,setBefore]=useState(0),[error,fail]=useState(''),[loading,setLoading]=useState(true);
 useEffect(()=>{
  const ctrl=new AbortController();
  setLoading(true);
  scannerApi('events?monitor_id='+encodeURIComponent(id)+'&before='+before+'&limit=20','GET',undefined,ctrl.signal)
  .then(page=>{if(!ctrl.signal.aborted){setRows(old=>before?[...old,...page.items]:page.items);setMore(page.has_more)}})
  .catch(e=>{if(!ctrl.signal.aborted)fail(e.message)})
  .finally(()=>{if(!ctrl.signal.aborted)setLoading(false)});
  return ()=>ctrl.abort();
 },[id,before]);
 return <div className="mt-dialog-body mt-news-events">
  {rows.map(h=><a key={h.cursor} href={storyHref(h)} target="_blank" rel="noreferrer">
   <small>{h.name||h.symbol} · {formatScanTime(h.detected_at)} 北京时间</small>
   <strong className={h.news_level>=3?'mt-risk':''}>{h.news_upgrade?'风险升级 · ':''}{h.news_label}</strong>
   <span>{h.news_title} ↗</span>
  </a>)}
  {loading?<p>正在读取触发记录…</p>:error?<p role="alert">{error}</p>:more&&rows.length?<button onClick={()=>setBefore(rows[rows.length-1].cursor)}>更早记录</button>:!rows.length?<p>暂无触发记录。新消息会同时出现在顶部通知里。</p>:null}
 </div>
}

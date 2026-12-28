import {useEffect,useRef,useState} from 'react';
import {createPortal} from 'react-dom';
import {Bell, X} from 'lucide-react';
import {scannerApi} from './scannerClient';
import {usePushProfiles,PushProfilePicker} from './MonitorPushProfiles';
import {periodNames,type PlanPeriod} from './tradeBookClient';
import type {HorizontalDrawing,TrendDrawing} from './drawingTools';
import {estimatePlanCondition,newPlanCondition} from './tradePlanAnalysis';
import type {Bar} from './indicators';
import './stock-watch.css';

type Props={line:HorizontalDrawing|TrendDrawing;symbol:string;period:PlanPeriod;bars:Bar[];close:()=>void;restricted:boolean};
type Monitor={id:string;drawing_id?:string;enabled:boolean;push_channel_ids?:string[];
 plan:{scope:{symbols?:string[]};periods:string[];live:boolean;rules:{op:string;right:{name:string}}[]}};
export default function LineWatchDialog({line,symbol,period,bars,close,restricted}:Props){
 const ref=useRef<HTMLDialogElement>(null);
 const profiles=usePushProfiles();
 const [loading,load]=useState(true),[busy,save]=useState(false),[error,issue]=useState('');
 const [current,set]=useState<Monitor>(),[enabled,enable]=useState(false);
 const [push,send]=useState(false),[ids,pick]=useState<string[]>([]);
 const [direction,choose]=useState('cross_above'),[live,preview]=useState(false);
 const [request]=useState(()=>Array.from(crypto.getRandomValues(new Uint8Array(16)),v=>v.toString(16).padStart(2,'0')).join(''));
 const origin=line.id.match(/^@(.+):([^:@]+)@(.+)$/);
 const source=(origin?.[2]??period) as PlanPeriod,id=origin?.[3]??line.id;
 const trend='points' in line;
 const kind=trend?'趋势线':'水平线';
 const [a,b]=trend?[...line.points].sort((x,y)=>x.time-y.time):[];
 const params=trend?{time1:a.time,time2:b.time,price1:a.price,price2:b.price}:undefined;
 const right=trend?{name:'TREND',line:'main',params}:{name:'NUMBER',value:line.price};
 const waiting=trend&&bars.length>=2&&a.time>=bars[0].time&&a.time<b.time&&b.time>bars[bars.length-2].time&&b.time<=bars[bars.length-1].time;
 const price=trend?(source===period&&!restricted?estimatePlanCondition(bars,{...newPlanCondition('TREND',source),params:params!}).price:null):line.price;
 useEffect(()=>{
  const el=ref.current!,ctl=new AbortController();
  el.showModal();
  scannerApi('monitors','GET',undefined,ctl.signal).then(({items}:{items:Monitor[]})=>{
   if(ctl.signal.aborted)return;
   const m=items.find(x=>x.drawing_id===id&&x.plan.scope.symbols?.[0]===symbol&&x.plan.periods[0]===source&&x.plan.rules[0].right.name===right.name);
   if(m){
    set(m);enable(m.enabled);choose(m.plan.rules[0].op);preview(m.plan.live);
    pick(m.push_channel_ids??[]);send(!!m.push_channel_ids?.length);
   }
   load(false);
  }).catch(e=>{if(!ctl.signal.aborted)issue(e.message)});
  return ()=>{ctl.abort();el.close()};
 },[symbol,id,source,right.name]);
 async function submit(){
  if(busy||loading)return;
  save(true);issue('');
  const push_channel_ids=push?ids:[];
  try{
   if(current){
    if(enabled)await scannerApi('monitors/'+current.id,'PUT',{enabled:true,push_channel_ids});
    else await scannerApi('monitors/'+current.id,'DELETE');
   }else if(enabled){
    const name=kind+' · '+(direction==='cross_above'?'向上突破':'向下跌破');
    await scannerApi('stock-watches','POST',{drawing_id:id,request_id:request,symbol,push_channel_ids,
     event_mode:'each_bar',interval_seconds:30,validity:{mode:'always'},
     plan:{name,periods:[source],live,lookback:1,join:'all',rules:[{left:{name:'PRICE',line:'close'},op:direction,right}]}});
   }
   close();
  }catch(e){issue((e as Error).message);save(false)}
 }
 const blocked=!current&&enabled&&(restricted||source!==period||(price==null&&!waiting));
 return createPortal(<dialog className="drawing-dialog" ref={ref} aria-label="画线提醒" onCancel={e=>{e.preventDefault();if(!busy)close()}}>
  <header><Bell size={18}/><strong>画线提醒</strong><button aria-label="关闭" disabled={busy} onClick={close}><X size={17}/></button></header>
  <p>{symbol} · {periodNames[source]} · {kind} {price!=null&&Number(price.toFixed(6))}</p>
  <fieldset disabled={loading||busy}>
   <label><input type="checkbox" checked={enabled} onChange={e=>enable(e.target.checked)}/>启用突破提醒</label>
   {enabled&&<>
    {waiting&&<small>第二个锚点刚画好，可以先保存。等有两根可比较的 K 线后开始判断。</small>}
    <label>触发方向<select value={direction} disabled={!!current} onChange={e=>choose(e.target.value)}>
     <option value="cross_above">向上突破</option><option value="cross_below">向下跌破</option></select></label>
    <label>判断时间<select value={live?'live':'close'} disabled={!!current} onChange={e=>preview(e.target.value==='live')}>
     <option value="close">收盘确认</option><option value="live">盘中预览</option></select></label>
    <small>{!current?'常规时段每 30 秒检查一次。':'检查时间见「我的提醒」。'}前一根与当前 K 线分别比较，恰好碰线不触发。盘中信号可能回撤。{trend&&'按交易 K 线向右延伸。'}</small>
    <label><input type="checkbox" checked={push} onChange={e=>send(e.target.checked)}/>同时推送</label>
    {push&&<PushProfilePicker profiles={profiles} ids={ids} onChange={pick}/>}
    <small>在行情监控中查看记录。移动画线同步更新，隐藏后继续，删除时停止。{current&&'更换方向或判断时间请先关闭并保存，再重新启用。'}</small>
   </>}
   {!enabled&&<small>只保留画线。{current&&'保存后移除此提醒及推送，保留历史记录。'}</small>}
  </fieldset>
  {blocked&&<p role="alert">请切换至原周期的常规时段、默认复权图表，并确保两端锚点都在已加载的历史范围内。</p>}
  {error&&<p role="alert">{error}</p>}
  <footer><button onClick={close} disabled={busy}>取消</button><button className="primary" disabled={loading||busy||blocked||(enabled&&push&&(!ids.some(id=>profiles.items.some(p=>p.enabled&&p.id===id))||!!profiles.error||profiles.loading))} onClick={submit}>{busy?'保存中…':loading?'读取中…':enabled?'保存提醒':'只保留画线'}</button></footer>
 </dialog>,document.body);
}

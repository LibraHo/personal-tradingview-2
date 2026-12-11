import {useEffect,useRef,useState} from 'react';
import {LockKeyhole,RefreshCw,CheckCircle2,PlugZap} from 'lucide-react';
import {getChartCsrf,secureChart} from './secureChart';
import {openDPanelModel} from './opendPanelModel';
import './opend.css';

export default function OpenDPanel({tradingUrl,onReady}:{tradingUrl:string;onReady:()=>void}){
 const [dispatch]=useState(openDPanelModel);
 const [view,setView]=useState(()=>dispatch('mount',{secure:secureChart}).view);
 const [value,setValue]=useState('');
 const input=useRef<HTMLInputElement>(null),timer=useRef<number|undefined>(undefined),ready=useRef(onReady);
 ready.current=onReady;
 function event(name:string,data:Record<string,unknown>={}){
  const {view,effects}=dispatch(name,data);
  setView(view);
  if(effects.clear)setValue('');
  if(effects.stop)window.clearInterval(timer.current);
  if(effects.ready)ready.current();
  return effects;
 }
 async function read(manual=false){
  const {ticket}=event(manual?'refresh':'read');
  if(ticket===undefined)return;
  try{
   const response=await fetch('/api/trade/opend/status',{cache:'no-store'});
   if(!event('read_response',{ticket,code:response.status}).accept)return;
   const data=await response.json();
   if(!response.ok)throw Error(data.detail||'无法读取连接状态');
   if(event('status',{ticket,data}).captcha){
    const picture=await fetch('/api/trade/opend/captcha',{cache:'no-store'});
    if(event('picture_response',{ticket,code:picture.status}).accept&&picture.ok){
     event('picture',{ticket,data:await picture.json()});
    }
   }
  }catch(e){
   event('read_error',{ticket,message:e instanceof TypeError?'暂时无法读取 OpenD 状态，正在重试。':e instanceof Error?e.message:'连接检查失败'});
  }finally{event('read_done')}
 }
 useEffect(()=>{
  event('mount',{secure:secureChart});
  if(secureChart){
   timer.current=window.setInterval(()=>{if(!document.hidden)void read()},2000);
   void read();
  }
  return ()=>{dispatch('unmount');window.clearInterval(timer.current)};
 },[]);
 const {stage,field,busy,error,picture,notice}=view;
 useEffect(()=>{if(field)input.current?.focus()},[stage]);
 async function send(action:string){
  const {accept,revision}=event('send');
  if(!accept)return;
  try{
   const r=await fetch('/api/trade/opend/input',{method:'POST',headers:{'Content-Type':'application/json','X-CSRF-Token':getChartCsrf()},body:JSON.stringify({action,revision,value})});
   if(!event('send_response',{code:r.status}).accept)return;
   const data=await r.json();
   if(!r.ok)throw Error(data.detail||'登录操作未完成');
   event('sent',{action,data});
  }catch(e){event('send_error',{message:e instanceof Error?e.message:'请求失败，请刷新状态后重试'})}
  finally{if(event('send_done').refresh)void read()}
 }
 if(view.mode==='disabled')return <section className="opend-panel"><h3>OpenD 登录管理未启用</h3><p>当前交易网关使用其他券商配置。</p></section>;
 if(view.mode==='public'){const url=new URL(tradingUrl);url.pathname='/chart';url.search='?settings=connection';return <section className="opend-panel"><div className="opend-heading"><LockKeyhole/><div><h3>安全连接 OpenD</h3><p>请进入 HTTPS 看盘页，使用平台密码登录后管理 OpenD。</p></div></div><a className="opend-primary" href={url.toString()}>打开安全登录页面</a><p className="opend-muted">账号和密码只在加密页面输入。</p></section>}
 if(view.mode==='expired'){
  const url=new URL(location.href);
  url.searchParams.set('settings','connection');
  return <section className="opend-panel" aria-label="OpenD 连接与登录">
   <div className="opend-heading"><LockKeyhole/><div><h3>请重新登录 NAS Market</h3>
    <p>平台会话已过期。登录后会返回这里，继续读取 OpenD 状态。</p></div></div>
   <a className="opend-primary" href={url.href}>重新登录平台</a>
  </section>;
 }
 return <section className="opend-panel" aria-label="OpenD 连接与登录"><div className="opend-heading">{stage==='ready'?<CheckCircle2 className="opend-ok"/>:<PlugZap/>}<div><h3>OpenD 连接</h3><p>登录现有 moomoo OpenD，恢复行情服务。</p></div><button type="button" aria-label="刷新 OpenD 状态" onClick={()=>void read(true)} disabled={busy}><RefreshCw size={16}/></button></div>
  <div className={'opend-status '+(stage==='ready'?'is-ready':'')} role="status"><strong>{view.title}</strong>{view.version&&<span>v{view.version}</span>}</div>
  {view.message&&<p className="opend-warning">{view.message}</p>}{error&&<p role="alert" className="opend-warning">{error}</p>}{notice&&<p role="status" className="opend-muted">{notice}</p>}
  {field&&<form autoComplete="off" onSubmit={e=>{e.preventDefault();void send(stage)}}><label htmlFor="opend-login-input">{field.label}</label>{stage==='captcha'&&(picture?<img className="opend-captcha" src={picture} alt="OpenD 图形验证码"/>:<p className="opend-muted">图片尚未就绪，请点击获取图形验证码。</p>)}<input ref={input} id="opend-login-input" key={stage} aria-label={field.label} type={field.kind} inputMode={field.mode} autoComplete={field.autocomplete} spellCheck={false} maxLength={field.limit} value={value} onChange={e=>setValue(e.target.value)} placeholder={field.hint} disabled={busy}/><div className="opend-actions"><button className="opend-primary" type="submit" disabled={busy||!value.trim()||!getChartCsrf()}>{busy?'提交中…':field.button}</button>{stage==='sms'&&<button type="button" disabled={busy} onClick={()=>void send('request_sms')}>发送手机验证码</button>}{stage==='captcha'&&<button type="button" disabled={busy} onClick={()=>void send('request_captcha')}>获取图形验证码</button>}</div></form>}
  {stage==='ready'&&<p className="opend-success">登录完成。行情会在打开图表时按需连接；交易仍需单独解锁。</p>}
  {view.retry&&<details className="opend-retry"><summary>重新开始登录</summary><p>将重启 OpenD 登录进程。存在运行中的策略、待处理订单或待补挂止损时，系统会阻止重启。</p><button type="button" disabled={busy} onClick={()=>void send('restart')}>重启 OpenD 并重新登录</button></details>}
  <footer><LockKeyhole size={14}/><span>手动登录 · 平台不保存账号、密码或验证码。此处显示登录进程状态，实际行情连接以页顶状态为准。</span></footer>
 </section>;
}

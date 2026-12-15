import {useEffect,useRef,useState,type ReactNode} from 'react';
import {SettingsLogin} from './SettingsLogin';
import {inlineLogin,getChartCsrf,setSettingsSession} from './secureChart';
import {version} from '../package.json';
import {Activity,X} from 'lucide-react';
import {requiresLogin,sections as tabs,type SettingsTab} from './settingsNavigation';
export type {SettingsTab} from './settingsNavigation';
export default function SettingsPanel({tab,onTab,onClose,children,secure=false,loginUrl,onSession}:{onSession:(ok:boolean)=>void;secure?:boolean;loginUrl?:string;tab:SettingsTab;onTab:(tab:SettingsTab)=>void;onClose:()=>void;children:ReactNode}){
 const [login,setLogin]=useState(()=>inlineLogin&&!secure&&location.pathname==='/chart'&&new URLSearchParams(location.search).get('settings')===tab&&(requiresLogin(tab)||tab==='api'));
 const [error,setError]=useState('');
 async function logout(){
  try{
   const r=await fetch('/api/trade/logout',{method:'POST',headers:{'Content-Type':'application/json','X-CSRF-Token':getChartCsrf()},body:'{}'});
   if(!r.ok&&r.status!==401)throw Error();
   setSettingsSession('');onSession(false);setError('');
  }catch{setError('退出失败，请重试')}
 }
 function requestLogin(){
  if(!loginUrl)return;
  const url=new URL(loginUrl);
  if(inlineLogin){setLogin(true);return}
  if(url.protocol!=='https:'){setError('登录需要 HTTPS 安全连接');return}
  // Credentials stay in the NAS HTTPS origin. The HTTP chart cannot host the form.
  const width=Math.min(720,window.screen.availWidth);
  const height=Math.min(820,window.screen.availHeight);
  const left=Math.round(window.screenX+(window.outerWidth-width)/2);
  const top=Math.round(window.screenY+(window.outerHeight-height)/2);
  window.open(url.href,'_blank',`popup=yes,noopener,noreferrer,width=${width},height=${height},left=${left},top=${top}`);
 }
 const box=useRef<HTMLDivElement>(null);
 const content=useRef<HTMLDivElement>(null);
 useEffect(()=>{if(content.current)content.current.scrollTop=0},[tab]);
 useEffect(()=>{const before=document.activeElement as HTMLElement|null;box.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();return()=>before?.focus()},[]);
 return <div className="settings-backdrop">
 {login&&<SettingsLogin tab={tab} finish={ok=>{setLogin(false);if(ok)onSession(true)}}/>}
 <section onClickCapture={e=>{
  const link=(e.target as HTMLElement).closest<HTMLAnchorElement>('a[href]');
  if(!loginUrl||!link||link.origin!==new URL(loginUrl).origin||link.pathname!=='/chart'||!new URL(link.href).searchParams.has('settings'))return;
  e.preventDefault();e.stopPropagation();requestLogin();
 }} className="settings-panel" ref={box} role="dialog" aria-modal="true" aria-label="统一设置" onKeyDown={e=>{
  if(e.key==='Escape'){e.stopPropagation();onClose()}
  if(e.key==='Tab'){const nodes=Array.from(box.current?.querySelectorAll<HTMLElement>('button:not(:disabled),input:not(:disabled),select:not(:disabled),textarea:not(:disabled),summary,a[href]')||[]).filter(node=>node.getClientRects().length>0);const first=nodes[0],last=nodes.at(-1);if(e.shiftKey&&document.activeElement===first){e.preventDefault();last?.focus()}else if(!e.shiftKey&&document.activeElement===last){e.preventDefault();first?.focus()}}
 }}><header className="settings-heading"><div><div className="market-identity"><Activity size={18}/>NAS MARKET <span className="market-version">v{version}</span></div><h2>设置　<span>{tabs.find(t=>t.id===tab)?.label}</span></h2>
  <p className="settings-session">{secure?<>{inlineLogin?<button onClick={logout}>退出登录</button>:'安全看盘 · 已登录'}{error}</>:<>{loginUrl?<button type="button" onClick={requestLogin}>登录</button>:<span title="未配置外网 HTTPS 安全入口">普通看盘 · 未连接安全入口</span>}</>}</p>
  </div><button aria-label="关闭设置"  onClick={onClose}><X size={18}/></button></header><nav className="settings-sections" role="tablist" aria-label="设置分类">{tabs.map(t=><button key={t.id} role="tab" aria-selected={tab===t.id} onClick={()=>onTab(t.id)}>{t.label}{!secure&&requiresLogin(t.id)&&<small>需登录</small>}</button>)}</nav><div ref={content} className="settings-content" role="tabpanel" aria-label={tabs.find(t=>t.id===tab)?.label}>{children}</div></section></div>;
}

import {useEffect,useRef,type ReactNode} from 'react';
export type SettingsTab='appearance'|'indicators'|'cache'|'connection'|'agents'|'notifications'|'api';
const tabs:{id:SettingsTab;label:string}[]=[{id:'appearance',label:'K 线与配色'},{id:'indicators',label:'指标管理'},{id:'cache',label:'数据与缓存'},{id:'connection',label:'OpenD 连接'},{id:'agents',label:'AI 助手'},{id:'notifications',label:'消息推送'},{id:'api',label:'API 管理'}];
export default function SettingsPanel({tab,onTab,onClose,children,secure=false,loginUrl}:{secure?:boolean;loginUrl?:string;tab:SettingsTab;onTab:(tab:SettingsTab)=>void;onClose:()=>void;children:ReactNode}){
 const box=useRef<HTMLDivElement>(null);
 const content=useRef<HTMLDivElement>(null);
 useEffect(()=>{if(content.current)content.current.scrollTop=0},[tab]);
 useEffect(()=>{const before=document.activeElement as HTMLElement|null;box.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();return()=>before?.focus()},[]);
 return <div className="settings-backdrop"><section className="settings-panel" ref={box} role="dialog" aria-modal="true" aria-label="统一设置" onKeyDown={e=>{
  if(e.key==='Escape'){e.stopPropagation();onClose()}
  if(e.key==='Tab'){const nodes=Array.from(box.current?.querySelectorAll<HTMLElement>('button:not(:disabled),input:not(:disabled),select:not(:disabled),textarea:not(:disabled),summary,a[href]')||[]).filter(node=>node.getClientRects().length>0);const first=nodes[0],last=nodes.at(-1);if(e.shiftKey&&document.activeElement===first){e.preventDefault();last?.focus()}else if(!e.shiftKey&&document.activeElement===last){e.preventDefault();first?.focus()}}
 }}><header className="settings-heading"><div><h2>设置　<span>{tabs.find(t=>t.id===tab)?.label}</span></h2>
  <p className="settings-session">{secure?'安全看盘 · 已登录':<>普通看盘　{loginUrl&&<a href={loginUrl}>登录安全看盘</a>}</>}</p>
  </div><button aria-label="关闭设置"  onClick={onClose}>关闭</button></header><nav className="settings-sections" role="tablist" aria-label="设置分类">{tabs.map(t=><button key={t.id} role="tab" aria-selected={tab===t.id} onClick={()=>onTab(t.id)}>{t.label}{!secure&&['connection','agents','notifications','api'].includes(t.id)&&<small>需登录</small>}</button>)}</nav><div ref={content} className="settings-content" role="tabpanel" aria-label={tabs.find(t=>t.id===tab)?.label}>{children}</div></section></div>;
}

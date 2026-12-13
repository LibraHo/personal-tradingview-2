import {Activity,ArrowRight} from 'lucide-react';
import {useLayoutEffect,useRef} from 'react';
import {mountApiManagement} from './apiManagementHost';
import './api-management.css';

export default function ApiManagement({mode,onSwitch}:{mode:'settings'|'directory';onSwitch?:()=>void}){
  const section=useRef<HTMLDivElement>(null);
  useLayoutEffect(()=>mountApiManagement(section.current!,mode),[mode]);
  return <section className="api-management">
    <div className="api-view-header">
      {mode==='directory'?<div><div className="market-identity"><Activity size={18}/>NAS MARKET</div><h2>接口目录</h2></div>:<h3>地址与凭证</h3>}
      {mode==='directory'?<button type="button" onClick={onSwitch}>API 管理</button>:
        <a className="guide-library-link" href="/chart?view=api" target="_blank" rel="noopener">接口目录 <ArrowRight size={15}/></a>}
    </div>
    <div ref={section}/>
  </section>;
}

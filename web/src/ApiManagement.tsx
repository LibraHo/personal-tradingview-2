import {useLayoutEffect,useRef} from 'react';
import {mountApiManagement} from './apiManagementHost';
import './api-management.css';

export default function ApiManagement({mode,onSwitch}:{mode:'settings'|'directory';onSwitch:()=>void}){
  const section=useRef<HTMLDivElement>(null);
  useLayoutEffect(()=>mountApiManagement(section.current!,mode),[mode]);
  return <section className="api-management">
    <div className="api-view-header">
      <h2>{mode==='directory'?'全部接口目录':'API 管理'}</h2>
      <button type="button" onClick={onSwitch}>{mode==='directory'?'管理地址与凭证':'查看全部接口目录'} →</button>
    </div>
    <div ref={section}/>
  </section>;
}

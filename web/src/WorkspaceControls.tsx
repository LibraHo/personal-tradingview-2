import {useEffect,useRef} from 'react';
import {Link2} from 'lucide-react';

export type ChartLinks={symbol:boolean;time:boolean;cross:boolean};
export const defaultLinks:ChartLinks={symbol:false,time:true,cross:true};

export function LinkOptions({links,change}:{links:ChartLinks;change:(next:ChartLinks)=>void}){
 const root=useRef<HTMLDetailsElement>(null);
 useEffect(()=>{
  const dismiss=(e:PointerEvent)=>{
   if(root.current?.open&&!root.current.contains(e.target as Node))root.current.open=false;
  };
  document.addEventListener('pointerdown',dismiss);
  return ()=>document.removeEventListener('pointerdown',dismiss);
 },[]);
 return <details className="link-options" ref={root} onKeyDown={e=>{
  if(e.key==='Escape'&&root.current){root.current.open=false;root.current.querySelector('summary')?.focus()}
 }}>
  <summary aria-label="多图联动"><Link2 size={15}/>联动</summary>
  <div role="group" aria-label="联动设置">
   {([['symbol','自选与搜索切换标的'],['time','时间范围'],['cross','十字光标']] as const).map(([id,label])=>
    <label key={id}><input type="checkbox" checked={links[id]} onChange={e=>change({...links,[id]:e.target.checked})}/>{label}</label>)}
  </div>
 </details>;
}

export function Issue({message,hint}:{message:string;hint:string}){
 if(!/SyntaxError|unexpected token|invalid json|not valid JSON|failed to fetch|NetworkError|<!doctype|JSON\.parse/i.test(message))return <>{message}</>;
 return <div role="alert">{hint}<details className="issue-info"><summary>技术详情</summary>{message}</details></div>;
}

import {useEffect,useLayoutEffect,useRef,useState} from 'react';
import {createPortal} from 'react-dom';
import {useDepthSettings} from './depthSettings';

import {chartDepthLines,depthPanelHtml,type DepthLevel} from './depthPanelModel';
export type {DepthLevel} from './depthPanelModel';
type Preferences=ReturnType<typeof useDepthSettings>;
type MarketDepth={active:boolean;levels:DepthLevel[];bid_count:number;ask_count:number;read_at:number;source_time_bid?:string;source_time_ask?:string};

function DepthControls({symbol,settings,ready,saved,patch,html}:Preferences & {symbol:string;html:string}){
 const root=useRef<HTMLDivElement>(null),writer=useRef(patch);
 useLayoutEffect(()=>{writer.current=patch},[patch]);
 useLayoutEffect(()=>{
  const card=root.current!;
  card.innerHTML=depthPanelHtml();
  function update(event:Event){
   const el=event.target as HTMLInputElement;
   if((el.type==='number')!==(event.type==='input'))return;
   if(el.type==='checkbox')writer.current({[el.name]:el.checked});
   else if(el.type==='number')writer.current({[el.name]:Math.max(0,Number(el.value)||0)});
   else if(el.name==='count')writer.current({count:Number(el.value)});
  }
  card.addEventListener('input',update);card.addEventListener('change',update);
  return ()=>{card.removeEventListener('input',update);card.removeEventListener('change',update)};
 },[]);
 useLayoutEffect(()=>{
  const card=root.current!;
  card.querySelector('.indicator-language')!.textContent='主图 · '+symbol;
  card.querySelector('[role="status"]')!.textContent=saved;
  const labels={amount:'盘口最低金额',qty:'盘口最低股数',count:'盘口每边条数'};
  for(const el of card.querySelectorAll<HTMLInputElement|HTMLSelectElement>('input,select')){
   el.disabled=!ready;
   const name=el.name as keyof typeof settings;
   if(name==='enabled'||name==='cached')(el as HTMLInputElement).checked=settings[name];
   else {
    el.setAttribute('aria-label',symbol+' '+labels[name]);
    if(el.type!=='number'||el.value===''||Number(el.value)!==settings[name])el.value=String(settings[name]);
   }
  }
 },[symbol,saved,ready,settings]);
 useLayoutEffect(()=>{
  const section=root.current!.querySelector('section')!,controls=section.querySelector('.depth-controls')!;
  const range=document.createRange();range.setStartAfter(controls);range.setEnd(section,section.childNodes.length);
  range.deleteContents();section.insertAdjacentHTML('beforeend',html);
 },[html]);
 return <div className="indicator-card" ref={root}/>;
}

export default function DepthPanel({symbol,onLines,settingsHost}:{symbol:string;onLines?:(lines:DepthLevel[])=>void;settingsHost:HTMLDivElement|null}){
 const {settings,ready,saved,patch}=useDepthSettings(symbol);
 const [data,setData]=useState<MarketDepth|null>(null),[error,setError]=useState('');
 const [hidden,setHidden]=useState(document.hidden);
 useEffect(()=>{const change=()=>setHidden(document.hidden);document.addEventListener('visibilitychange',change);return()=>document.removeEventListener('visibilitychange',change)},[]);
 useEffect(()=>{
  setData(null);setError('');if(!ready||!settings.enabled||hidden)return;
  let stopped=false,timer:ReturnType<typeof setTimeout>,controller:AbortController;
  const read=async()=>{controller=new AbortController();const timeout=setTimeout(()=>controller.abort(),12000);
   try{const response=await fetch('/api/depth?symbol='+encodeURIComponent(symbol),{signal:controller.signal});const result=await response.json();if(!response.ok)throw Error(result.detail||'盘口读取失败');if(!stopped){setData(result);setError('')}}
   catch(e){if(!stopped){setData(null);setError(e instanceof Error?e.message:String(e))}}
   finally{clearTimeout(timeout);if(!stopped)timer=setTimeout(read,2000)}
  };void read();return()=>{stopped=true;clearTimeout(timer);controller?.abort()};
 },[symbol,settings.enabled,hidden,ready]);
 const chosen=chartDepthLines(settings,hidden,data);
 const signature=JSON.stringify(chosen);
 useEffect(()=>{onLines?.(JSON.parse(signature));return()=>onLines?.([])},[signature,onLines]);
 if(!settingsHost)return null;
 const quote=data&&{active:!!data.active,bids:String(data.bid_count),asks:String(data.ask_count),
  time:new Date(data.read_at*1000).toLocaleTimeString('zh-CN',{hour12:false}),source:String(data.source_time_bid||data.source_time_ask||'')};
 const html=depthPanelHtml({enabled:!!settings.enabled,hidden,error,quote,lines:chosen});
 return createPortal(<DepthControls {...{symbol,settings,ready,saved,patch,html}}/>,settingsHost);
}

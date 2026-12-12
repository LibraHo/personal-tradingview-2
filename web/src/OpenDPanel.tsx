import {useLayoutEffect,useRef} from 'react';
import {mountOpenDPanel} from './opendPanelHost';
import './opend.css';

export default function OpenDPanel({tradingUrl,onReady}:{tradingUrl:string;onReady:()=>void}){
 const root=useRef<HTMLElement>(null),panel=useRef<ReturnType<typeof mountOpenDPanel>|null>(null);
 const ready=useRef(onReady);ready.current=onReady;
 useLayoutEffect(()=>{
  const mounted=mountOpenDPanel(root.current!,tradingUrl,()=>ready.current());
  panel.current=mounted;
  return ()=>{mounted.dispose();panel.current=null};
 },[]);
 useLayoutEffect(()=>{panel.current?.setUrl(tradingUrl)},[tradingUrl]);
 return <section ref={root} className="opend-panel"/>;
}

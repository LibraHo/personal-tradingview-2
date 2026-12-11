import {useLayoutEffect,useRef} from 'react';
import {mountCachePanel} from './cachePanelHost';

export default function CachePanel({symbol,onClose,embedded=false}:{symbol?:string;onClose:()=>void;embedded?:boolean}){
  const root=useRef<HTMLDivElement>(null),panel=useRef<ReturnType<typeof mountCachePanel>|null>(null);
  const close=useRef(onClose);close.current=onClose;
  useLayoutEffect(()=>{
    const mounted=mountCachePanel(root.current!,embedded,()=>close.current());panel.current=mounted;
    return ()=>{mounted.dispose();panel.current=null};
  },[embedded]);
  useLayoutEffect(()=>panel.current?.load(symbol),[symbol,embedded]);
  return <div className={embedded?'cache-embedded':'cache-backdrop'} ref={root}/>;
}

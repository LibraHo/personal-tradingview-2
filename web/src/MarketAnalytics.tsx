import {useRef,useEffect} from 'react';
import {mountMarketAnalytics} from './analyticsHost';

export default function MarketAnalytics({market,onOpen}:{market:string;onOpen:(x:{symbol:string;name:string})=>void}){
  const root=useRef<HTMLElement>(null),open=useRef(onOpen);
  open.current=onOpen;
  useEffect(()=>mountMarketAnalytics(root.current!,market,item=>open.current(item)),[market]);
  return <section ref={root}/>;
}

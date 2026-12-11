import {useEffect,useRef} from 'react';
import {mountOrderFlow} from './orderFlowHost';
import {mountFlowOptions} from './flowOptionsHost';
import './market-flow.css';

async function read<T>(path:string, params:Record<string,string>, signal:AbortSignal):Promise<T>{
 const response = await fetch('/api/'+path+'?'+new URLSearchParams(params),{signal,cache:'no-store'});
 if (!response.ok) {
  const result = await response.json().catch(()=>null);
  throw Error(typeof result?.detail === 'string' ? result.detail : '行情读取失败');
 }
 return response.json();
}

function OptionsVolume({symbol}:{symbol:string}){
 const root=useRef<HTMLElement>(null);
 useEffect(()=>mountFlowOptions(root.current!,symbol,read),[symbol]);
 return <section className="flow-card" aria-label="期权成交量" ref={root}/>;
}

export default function MarketFlowPanel({symbol,onBack}:{symbol:string;onBack:()=>void}){
 const book=useRef<HTMLElement>(null),tab=useRef(false);
 useEffect(()=>mountOrderFlow(book.current!,symbol,read,tab),[symbol]);
 return <section className="market-flow" aria-labelledby="market-flow-title">
  <div className="flow-heading">
   <div><span>{symbol}</span><h2 id="market-flow-title">订单流与期权成交量</h2></div>
   <button onClick={onBack}>返回图表</button>
  </div>
  <div className="flow-columns">
   <section className="flow-card" aria-label="订单流" ref={book}/>
   <OptionsVolume key={symbol} symbol={symbol}/>
  </div>
 </section>;
}

import {useLayoutEffect,useRef,useState} from 'react';
import {fibonacciView,mountPlanFibonacci,replaceFibonacci,type Actions,type Chart,type Retracement} from './fibonacciHost';
import type {PlanPeriod} from './tradeBookClient';

export type {Retracement} from './fibonacciHost';

export function FibonacciLevels({value,symbol,period,actions}:{
 value:Retracement;symbol:string;period:PlanPeriod;actions?:Actions;
}){
 const root=useRef<HTMLDivElement>(null);
 const [view]=useState(fibonacciView);
 const previous=useRef<string|undefined>(undefined);
 useLayoutEffect(()=>{
  const html=view.levels(value,symbol,period,!!actions);
  if(previous.current!==html){replaceFibonacci(root.current!,html);previous.current=html}
 },[view,value,symbol,period,actions]);
 return <div style={{display:'contents'}} ref={root} onClick={e=>view.action(e.target,actions,false)}/>;
}

export function PlanFibonacci({symbol,period,mode,refresh,actions}:Chart & {actions:Actions}){
 const root=useRef<HTMLDetailsElement>(null),mounted=useRef<ReturnType<typeof mountPlanFibonacci>|null>(null);
 const callbacks=useRef(actions);
 callbacks.current=actions;
 useLayoutEffect(()=>{
  const host=mountPlanFibonacci(root.current!,()=>callbacks.current);
  mounted.current=host;
  return ()=>{host.close();mounted.current=null};
 },[]);
 useLayoutEffect(()=>{mounted.current?.chart({symbol,period,mode,refresh})},[symbol,period,mode,refresh]);
 return <details className="plan-candidate-group" ref={root}><summary>斐波那契回撤</summary></details>;
}

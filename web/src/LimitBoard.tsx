import {lazy,Suspense,useEffect,useRef,useState} from 'react';
import {createPortal} from 'react-dom';
import {mountLimitBoard} from './limitBoardHost';
import type {Stock} from './limitBoardStock';
import type {RadarItem} from './MarketRadar';
import './limit-board.css';

const PlanDialog=lazy(()=>import('./ChartPlanDialog'));

export default function LimitBoard({refresh,onOpen,onAvailability}:{refresh:number;onAvailability?:(enabled:boolean)=>void;onOpen:(item:RadarItem)=>void}){
  const root=useRef<HTMLElement>(null),host=useRef<ReturnType<typeof mountLimitBoard>|null>(null);
  const open=useRef(onOpen);
  open.current=onOpen;
  const [plan,setPlan]=useState<Stock|null>(null);
  useEffect(()=>{
    host.current=mountLimitBoard(root.current!,stock=>open.current(stock),setPlan,onAvailability);
    return ()=>{host.current?.dispose();host.current=null};
  },[]);
  useEffect(()=>{host.current?.refresh()},[refresh]);
  return <section className="limit-board" aria-label="沪深打板行情" ref={root}>
    {plan&&root.current&&createPortal(<Suspense fallback={<p role="status">正在打开打板计划…</p>}>
      <PlanDialog market="CN" symbol={plan.symbol} stockName={plan.name} period="1d" mode="regular"
        bars={[]} indicators={[]} limitUp onClose={()=>setPlan(null)}/>
    </Suspense>,root.current)}
  </section>;
}

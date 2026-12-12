import {gridAfter} from './chartFeed';
import {useEffect,useMemo,useState} from 'react';
import type {Bar} from './indicators';

const empty:number[]=[];

export function useChartTimeGrid(symbol:string,period:string,mode:string,last:Bar|undefined,refresh:number) {
 const [grid,setGrid]=useState<{query:string;times:number[];issue:string}|null>(null);
 const query=last?new URLSearchParams({symbol,period,mode,day:last.trade_date,label:last.bar_label||'start'}).toString():'';
 useEffect(()=>{
  if(!query)return;
  const controller=new AbortController();
  const load=async()=>{
   try{
    const response=await fetch('/api/chart/time-grid?'+query,{signal:controller.signal});
    if(!response.ok)throw new Error('交易日历暂不可用');
    const times=gridAfter((await response.json()).times,0);
    if(!times)throw new Error('交易日历时间无效');
    if(!controller.signal.aborted)setGrid({query,times,issue:''});
   }catch(error){
    if(!controller.signal.aborted)setGrid({query,times:empty,issue:error instanceof Error?error.message:'交易日历暂不可用'});
   }
  };
  void load();
  return ()=>controller.abort();
 },[query,refresh]);
 const times=useMemo(()=>grid?.query===query&&last?gridAfter(grid.times,last.time)??empty:empty,[grid,query,last?.time]);
 const issue=grid?.query===query?grid.issue||'超出当前交易日历范围':'交易日历加载中';
 return {times,issue};
}

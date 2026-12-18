import {useEffect,useRef,useState} from 'react';
import {submitAnalysis,waitAnalysis} from './marketAnalysisClient';
import {createBackgroundReport,type PendingReport} from './backgroundReport';
import type {AnalysisChart} from './MarketAnalysis';
import type {PlanPeriod} from './tradeBookClient';

export type Selection={methods:string[];six:boolean;chan_policy:string;supplemented?:boolean;chan_review?:boolean};
export type Report = Partial<Selection> & {
  review?:{status:'invalid'|'unavailable'|'insufficient'}|{
    status:'ok';count:number;matched:number;model:number[];engine:number[];
    differences:{index:number;time:number;source:'model'|'engine'}[];
    replay:{end:number;pivots:number[]}[];
  };
  drawings?:import('./AnalysisDrawings').Result[];
  ref_periods?:PlanPeriod[]; supplement?:PlanPeriod|'history'; expanded?:boolean;
  query_kind?:string; adjustment?:string;
  structure?:import('./StructurePanel').Evidence;
  gap_evidence?:{period:string;count:number;gaps:{time:number;direction:'up'|'down';original:[number,number];remaining:[number,number]|null}[]}[];
  analysis:string; indicators?:string[]; started:string; completed:string;
  coverage:{period:PlanPeriod;mode:AnalysisChart['mode'];count:number;last:number|null;stale:boolean;issue:string|null}[];
};
export type OpenReport = {chart:AnalysisChart; result?:Report; error?:string};
const pendingKey='market-chart-pending-report';

function stored():PendingReport|null {
  try {return JSON.parse(sessionStorage.getItem(pendingKey)||'null')}
  catch {return null}
}

export function useBackgroundReport(onFinished:(item:OpenReport)=>void) {
  const [{step,initial}]=useState(()=>createBackgroundReport(stored()));
  const [{pending,busy},setView]=useState(initial);
  const finished=useRef(onFinished);
  finished.current=onFinished;
  useEffect(()=>{
    if(!pending) return;
    const controller=new AbortController();
    async function monitor(task:PendingReport) {
      let result:Report|undefined, error:string|undefined;
      let outcome:'done'|'failed';
      try {
        result=await waitAnalysis<Report>(task.id,controller.signal,true);
        outcome='done';
      } catch(cause) {
        error=(cause as Error)?.message;
        outcome='failed';
      }
      const next=step(outcome,task,controller.signal.aborted,stored()?.id);
      if(next.effect==='ignore')return;
      if(next.clear)try {sessionStorage.removeItem(pendingKey)} catch {}
      setView(next);
      finished.current(next.effect==='done'?{chart:task.chart,result}:{chart:task.chart,error});
    }
    void monitor(pending);
    return ()=>controller.abort();
  },[pending,step]);
  async function start(chart:AnalysisChart,references:PlanPeriod[],indicators:string[],expanded=false,selection?:Selection) {
    const begin=step('start',stored());
    if(begin.effect==='ignore')return;
    setView(begin);
    if(begin.effect!=='submit')return;
    let id:string;
    try {
      id=await submitAnalysis({...chart,references,indicators,expanded,...selection},undefined,true);
    } catch(error) {
      const next=step('rejected');
      if(next.effect==='failed'){
        setView(next);
        finished.current({chart,error:(error as Error)?.message});
      }
      return;
    }
    const task={id,chart};
    const next=step('submitted',task);
    if(next.effect==='ignore')return;
    if(next.effect==='watch')try {sessionStorage.setItem(pendingKey,JSON.stringify(task))} catch {}
    setView(next);
    if(next.effect==='invalid')finished.current({chart,error:'未收到分析服务的有效响应，请重试。'});
  }
  return {start,busy};
}

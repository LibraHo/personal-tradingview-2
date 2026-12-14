import {useEffect, useLayoutEffect, useRef, useState} from 'react';
import {createPortal} from 'react-dom';
import {ChartNoAxesCombined, History, LoaderCircle, PencilRuler, Sparkles, X} from 'lucide-react';
import {analysisPath,checkSample} from './marketAnalysisClient';
import StructurePanel from './StructurePanel';
import AnalysisDrawings, {ArchivedDrawing,type Result,type AnalysisDrawingBatch} from './AnalysisDrawings';
import {analysisForm,type AnalysisOptions} from './analysisFormHost';
import {mountReportHistory} from './reportHistoryHost';
import type {OpenReport} from './useBackgroundReport';
import {periodNames, type PlanPeriod} from './tradeBookClient';
import './market-analysis.css';

type Mode = 'regular' | 'extended' | 'all';
export type AnalysisChart = {symbol:string; period:PlanPeriod; mode:Mode; adjustment?:'none'};
type Form = ReturnType<typeof analysisForm>;

function ReportChoices({form,busy,onPeriodChange}:{form:Form;busy:boolean;onPeriodChange:()=>void}){
  const root=useRef<HTMLDivElement>(null),hint=useRef<HTMLParagraphElement>(null);
  const markup=form.choices();
  useLayoutEffect(()=>{root.current!.innerHTML=markup},[markup]);
  useLayoutEffect(()=>{
    const fields=root.current!,note=hint.current!;
    form.sync(fields,note,busy);
    function change(event:Event){
      const input=event.target;
      if(!(input instanceof HTMLInputElement))return;
      form.toggle(input);
      form.sync(fields,note,busy);
      if(input.dataset.indicator==='0')onPeriodChange();
    }
    fields.addEventListener('change',change);
    return ()=>fields.removeEventListener('change',change);
  });
  return <>
    <div style={{display:'contents'}} ref={root}/>
    <p ref={hint}/>
  </>;
}

function ReportResult({html}:{html:string}){
  const ref=useRef<HTMLElement>(null);
  useLayoutEffect(()=>{
    const root=ref.current!;
    const open=root.querySelector('details')?.open??false;
    root.innerHTML=html;
    const details=root.querySelector('details');
    if(details)details.open=open;
  },[html]);
  return <section ref={ref} className="analysis-card" aria-label="分析结果"/>;
}

function ReportHistory({onOpen}:{onOpen:(item:OpenReport)=>void}) {
  const root=useRef<HTMLElement>(null),open=useRef(onOpen);
  open.current=onOpen;
  useEffect(()=>{if(root.current)return mountReportHistory(root.current,item=>open.current(item))},[]);
  return <section className="analysis-card" aria-label="分析归档" ref={root}/>;

}

const sessions = {regular:'常规时段', extended:'盘前、常规及盘后', all:'全时段'};

async function read<T>(response:Response):Promise<T> {
  if (response.status===401) throw Error('登录已过期，请刷新页面重新登录。');
  if (!response.ok) {
    const data = await response.json().catch(()=>({}));
    throw Error(typeof data.detail==='string' ? data.detail : '读取失败，请重试。');
  }
  return response.json();
}

export default function MarketAnalysis({chart,onMode,onClose,onSettings,onApply,busy,onStart,opened,onOpen}:{
  onMode:(mode:Mode)=>void; busy:boolean; onStart:(refs:PlanPeriod[],indicators:string[],expanded:boolean)=>void; opened:OpenReport|null; onOpen:(item:OpenReport)=>void;
  chart:AnalysisChart; onClose:()=>void; onSettings:()=>void; onApply:(batch:AnalysisDrawingBatch)=>void;
}) {
  const [snapshot,setSnapshot]=useState<{data:Result;chart:AnalysisChart}|null>(null);
  const [view,setView] = useState<'analysis'|'drawings'|'history'>('analysis');
  const dialog = useRef<HTMLDialogElement>(null);

  const [options,setOptions] = useState<AnalysisOptions|null>(null);
  const [form]=useState(analysisForm);
  const [checking,setChecking]=useState(false);
  const check=useRef<AbortController|null>(null);
  useEffect(()=>()=>check.current?.abort(),[chart]);
  async function start(){
    const [references,indicators]=form.selection();
    const controller=new AbortController();check.current=controller;setChecking(true);setError('');
    try{
      const data=await checkSample({...chart,references,indicators},controller.signal);
      if(data&&!controller.signal.aborted)onStart(data.references,indicators,data.expanded);
    }catch(e){if(!controller.signal.aborted)setError((e as Error).message)}
    finally{if(!controller.signal.aborted)setChecking(false)}
  }
  const [attempt,setAttempt] = useState(0);

  const [error,setError] = useState('');
  const result=opened?.result;
  useEffect(()=>{if(opened)setView('analysis')},[opened]);
  const us = (opened?.chart.symbol??chart.symbol).startsWith('US.');
  useEffect(()=>{
    const element=dialog.current;
    element?.showModal();
    return ()=>{element?.close()};
  },[]);
  useEffect(()=>{
    const controller=new AbortController();
    setError('');
    fetch(analysisPath+'?'+new URLSearchParams({symbol:chart.symbol,period:chart.period}),{signal:controller.signal})
      .then(read<AnalysisOptions>).then(data=>{if(!controller.signal.aborted){form.configure(data);setOptions(data)} })
      .catch(e=>{if(!controller.signal.aborted)setError(e.message)});
    return ()=>controller.abort();
  },[chart.symbol,chart.period,attempt]);
  return createPortal(<dialog className="market-analysis" ref={dialog} aria-labelledby="analysis-title"
    onCancel={e=>{e.preventDefault();onClose()}} onKeyDown={e=>e.stopPropagation()}>
    <header><span className="analysis-mark"><Sparkles size={19} aria-hidden="true"/></span><div><h2 id="analysis-title">AI 分析</h2><p className="chart-context"><span>{chart.symbol} · {periodNames[chart.period]}</span>{chart.symbol.startsWith('US.')&&chart.period.endsWith('m')&&view!=='history'?
      <select aria-label="分析时段" disabled={busy||checking} value={chart.mode} onChange={e=>{setError('');onMode(e.target.value as Mode)}}>
        <option value="regular">常规时段</option><option value="extended">扩展时段（含盘前盘后）</option><option value="all">全时段（含夜盘）</option>
      </select>:<span>{sessions[chart.mode]}</span>}</p></div>
      <button type="button" aria-label="关闭AI分析" onClick={onClose}><X size={18}/></button></header>

      <div className="analysis-mode" role="group" aria-label="AI 功能">
        <button type="button" aria-pressed={view==='analysis'} onClick={()=>setView('analysis')}><ChartNoAxesCombined size={15} aria-hidden="true"/>盘面解读</button>
        <button type="button" aria-pressed={view==='drawings'} onClick={()=>setView('drawings')}><PencilRuler size={15} aria-hidden="true"/>AI 画线</button>
        <button type="button" aria-pressed={view==='history'} onClick={()=>{setSnapshot(null);setView('history')}}><History size={15}/>归档</button>
      </div>
      <div className="analysis-body">
      {!options && !error && view!=='history' && <p role="status">正在读取 AI 配置…</p>}
      {view==='history'&&(snapshot?<><button onClick={()=>setSnapshot(null)}>返回归档</button><ArchivedDrawing {...snapshot}/></>:
        <ReportHistory onOpen={item=>{
          if(item.result&&'proposals' in item.result){setSnapshot({data:item.result as unknown as Result,chart:item.chart});return}
          setView('analysis');onOpen(item);
        }}/>) }
      {(options||error)&&<div hidden={view!=='drawings'}><AnalysisDrawings key={chart.symbol+chart.period+chart.mode+chart.adjustment} localOnly={!options?.enabled} chart={chart} onApply={onApply}/></div>}
      {options && (options.enabled ? <>
      {view==='analysis'&&<div className="analysis-card">
      <ReportChoices form={form} busy={busy||checking} onPeriodChange={()=>setError('')}/>
      <div className="analysis-actions">
        <button type="button" className="analysis-run" disabled={busy||checking} onClick={()=>void start()}>
          {busy?<LoaderCircle className="analysis-spinner" size={15} aria-hidden="true"/>:<Sparkles size={15} aria-hidden="true"/>}
          {checking?'正在检查数据…':busy?'正在分析…':result?'重新分析':'开始分析'}
        </button>
        {busy&&<button type="button" onClick={onClose}>返回看盘</button>}
      </div>
      {busy&&<p className="analysis-hint" role="status">分析进行中。可以在此等候，或返回看盘，完成后会自动打开报告。</p>}
      </div>}
    </> : view==='analysis'&&<p>启用 AI 助手后即可分析当前图表。 <button onClick={onSettings}>打开 AI 助手设置</button></p>)}
    {view==='analysis' && (error||opened?.error) && <p role="alert">{error||opened?.error} {!options && <button onClick={()=>setAttempt(a=>a+1)}>重试</button>}</p>}
    {view==='analysis' && result && <>{result.structure?.strokes&&<details><summary>本次解读的缠论依据</summary><StructurePanel data={result.structure} us={us}/></details>}<ReportResult html={form.report(result,us)}/></>}
    </div>
  </dialog>,document.body);
}

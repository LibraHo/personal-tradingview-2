import {useEffect, useLayoutEffect, useRef, useState} from 'react';
import {createPortal} from 'react-dom';
import {ChartNoAxesCombined, History, LoaderCircle, PencilRuler, Sparkles, X} from 'lucide-react';
import {analysisPath} from './marketAnalysisClient';
import StructurePanel, {type Evidence} from './StructurePanel';
import AnalysisDrawings, {readStrokes,type AnalysisDrawingBatch} from './AnalysisDrawings';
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

function StructurePreview({chart,us}:{chart:AnalysisChart;us:boolean}){
  const [data,setData]=useState<Evidence>();
  const [error,setError]=useState('');
  const [attempt,retry]=useState(0);
  useEffect(()=>{
    const controller=new AbortController();
    setError('');setData(undefined);
    readStrokes(chart,controller.signal).then(value=>{if(!controller.signal.aborted)setData(value.structure)})
      .catch(e=>{if(!controller.signal.aborted)setError(e.message)});
    return ()=>controller.abort();
  },[chart.symbol,chart.period,chart.mode,chart.adjustment,attempt]);
  return <section className="analysis-card">
    <div className="structure-intro"><strong>当前行情 · {periodNames[chart.period]}</strong>
      <button disabled={!data&&!error} onClick={()=>retry(n=>n+1)}>刷新结构</button></div>
    <p className="analysis-hint">与「AI 画线 → 缠论参考笔」使用同一算法和回看窗口。在画线页可将参考笔和区间边界添加到主图。</p>
    {error?<p role="alert">{error}</p>:data?<StructurePanel data={data} us={us}/>:<p role="status">正在计算缠论结构…</p>}
  </section>;
}

export default function MarketAnalysis({chart,onClose,onSettings,onApply,busy,onStart,opened,onOpen}:{
  busy:boolean; onStart:(refs:PlanPeriod[],indicators:string[])=>void; opened:OpenReport|null; onOpen:(item:OpenReport)=>void;
  chart:AnalysisChart; onClose:()=>void; onSettings:()=>void; onApply:(batch:AnalysisDrawingBatch)=>void;
}) {
  const [view,setView] = useState<'analysis'|'drawings'|'history'|'structure'>('analysis');
  const dialog = useRef<HTMLDialogElement>(null);

  const [options,setOptions] = useState<AnalysisOptions|null>(null);
  const [form]=useState(analysisForm);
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
    <header><span className="analysis-mark"><Sparkles size={19} aria-hidden="true"/></span><div><h2 id="analysis-title">AI分析</h2><p>{chart.symbol} · {periodNames[chart.period]} · {sessions[chart.mode]}</p></div>
      <button type="button" aria-label="关闭AI分析" onClick={onClose}><X size={18}/></button></header>

      <div className="analysis-mode" role="group" aria-label="AI 功能">
        <button type="button" aria-pressed={view==='analysis'} onClick={()=>setView('analysis')}><ChartNoAxesCombined size={15} aria-hidden="true"/>盘面解读</button>
        <button type="button" aria-pressed={view==='structure'} onClick={()=>setView('structure')}>缠论结构</button>
        <button type="button" aria-pressed={view==='drawings'} onClick={()=>setView('drawings')}><PencilRuler size={15} aria-hidden="true"/>AI 画线</button>
        <button type="button" aria-pressed={view==='history'} onClick={()=>setView('history')}><History size={15}/>归档</button>
      </div>
      <div className="analysis-body">
      {view==='structure'&&<StructurePreview chart={chart} us={us}/>}
      {!options && !error && view!=='history' && view!=='structure' && <p role="status">正在读取 AI 配置…</p>}
      {view==='history'&&<ReportHistory onOpen={item=>{setView('analysis');onOpen(item)}}/>}
      {(options||error)&&<div hidden={view!=='drawings'}><AnalysisDrawings key={chart.symbol+chart.period+chart.mode} localOnly={!options?.enabled} chart={chart} onApply={onApply}/></div>}
      {options && (options.enabled ? <>
      {view==='analysis'&&<div className="analysis-card">
      <button className="structure-shortcut" onClick={()=>setView('structure')}>查看缠论结构 · 震荡区间、中枢与买卖点 →</button>
      <ReportChoices form={form} busy={busy} onPeriodChange={()=>setError('')}/>
      <div className="analysis-actions">
        <button type="button" className="analysis-run" disabled={busy} onClick={()=>onStart(...form.selection())}>
          {busy?<LoaderCircle className="analysis-spinner" size={15} aria-hidden="true"/>:<Sparkles size={15} aria-hidden="true"/>}
          {busy?'正在分析…':result?'重新分析':'开始分析'}
        </button>
        {busy&&<button type="button" onClick={onClose}>返回看盘</button>}
      </div>
      {busy&&<p className="analysis-hint" role="status">分析进行中。可以在此等候，或返回看盘，完成后会自动打开报告。</p>}
      </div>}
    </> : view==='analysis'&&<p>启用 AI 助手后即可分析当前图表。 <button onClick={onSettings}>打开 AI 助手设置</button></p>)}
    {view==='analysis' && (error||opened?.error) && <p role="alert">{error||opened?.error} {!options && <button onClick={()=>setAttempt(a=>a+1)}>重试</button>}</p>}
    {view==='analysis' && result && <>{result.structure?.strokes?<StructurePanel data={result.structure} us={us}/>:<p>此报告没有保存缠论结构。可切换到「缠论结构」查看当前行情。</p>}<ReportResult html={form.report(result,us)}/></>}
    </div>
  </dialog>,document.body);
}

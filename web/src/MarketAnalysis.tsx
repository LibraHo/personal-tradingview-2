import {useEffect, useLayoutEffect, useRef, useState} from 'react';
import {createPortal} from 'react-dom';
import {ChartNoAxesCombined, History, LoaderCircle, Sparkles, X} from 'lucide-react';
import {analysisPath,checkSample} from './marketAnalysisClient';
import StructurePanel from './StructurePanel';
import AnalysisDrawings, {type Result,type AnalysisDrawingBatch} from './AnalysisDrawings';
import {analysisForm,type AnalysisOptions} from './analysisFormHost';
import {mountReportHistory} from './reportHistoryHost';
import type {OpenReport,Report,Selection} from './useBackgroundReport';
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

function Gaps({evidence,us}:{evidence:import('./useBackgroundReport').Report['gap_evidence'];us:boolean}){
 if(!evidence?.length)return null;
 const date=new Intl.DateTimeFormat('zh-CN',{timeZone:us?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});
 return <section className="analysis-card"><h3>跳空缺口 · 已收盘 K 线</h3>
  {evidence.map(({period,gaps,count})=><div key={period}>
   <strong>{period}</strong> · {count<2?'样本不足':!gaps.length?'未发现未补缺口或近期新缺口':'最近 '+gaps.length+' 个'}
   {gaps.length>0&&<details open={gaps.length<=3}><summary>未回补 {gaps.filter(g=>g.remaining).length} 处 · 查看区间</summary>
   {gaps.map(g=><p key={g.time}>{date.format(g.time*1000)}　{g.direction==='up'?'向上':'向下'} {g.original.join(' – ')}　{g.remaining?'未补 '+g.remaining.join(' – '):'已回补'}</p>)}</details>}
  </div>)}</section>;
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

type ArchiveActions={
  onApply:(batch:AnalysisDrawingBatch,chart:AnalysisChart)=>void;
  onChart:(chart:AnalysisChart)=>void;
};
const methods:Record<string,string>={strokes:'缠论',patterns:'形态识别',gaps:'跳空缺口',levels:'支撑压力',range:'震荡区间',fibonacci:'斐波那契',ai_trend:'AI 趋势线'};

function PivotReview({report,us}:{report:Report;us:boolean}){
 const check=report.review;
 if(!check)return null;
 if(check.status!=='ok'){
  const issue={invalid:'模型返回的端点格式无效',insufficient:'样本不足或行情过期',unavailable:'独立选点暂不可用'};
  return <p className="analysis-hint">缠论复核未完成 · {issue[check.status]}</p>;
 }
 const clock=new Intl.DateTimeFormat('zh-CN',{timeZone:us?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hourCycle:'h23'});
 const summary=check.differences.length?check.differences.length+' 处端点分歧':check.model.length?'端点一致':'双方均未成笔';
 return <details className="analysis-overlay">
  <summary>缠论复核 · {summary}</summary>
  <p>同一窗口 {check.count} 根已收盘 K 线 · AI 选点 {check.model.length} 个，规则选点 {check.engine.length} 个，重合 {check.matched} 个。</p>
  {check.differences.length>0&&<p>{us?'美东时间':'北京时间'} · {check.differences.map(d=>clock.format(d.time*1000)+(d.source==='model'?' 仅 AI':' 仅规则')).join(' / ')}</p>}
  {check.replay.map(r=><p key={r.end}>回放至第 {r.end+1} 根 · 当时可见 {r.pivots.length} 个端点</p>)}
 </details>;
}

function EvidenceDrawings({report,chart,onApply}:{report:Report;chart:AnalysisChart;onApply:ArchiveActions['onApply']}){
  return <>
    <p className="analysis-hint">{['量价',...(report.methods??[]).map(m=>methods[m])].join(' · ')}　
      {[chart.period,...(report.ref_periods??[])].map(p=>periodNames[p]).join(' / ')}</p>
    <PivotReview report={report} us={chart.symbol.startsWith('US.')}/>
    {report.drawings?.map(snapshot=><details className="analysis-overlay" key={report.completed+snapshot.query_kind!}>
      <summary>{methods[snapshot.query_kind!]} · {snapshot.proposals.length? '预览并加入图表':'查看依据'}</summary>
      <AnalysisDrawings chart={chart} archived={snapshot} onApply={batch=>onApply(batch,chart)}/>
    </details>)}
  </>;
}
function ReportHistory({symbol,onApply,onChart}:ArchiveActions & {symbol?:string}){
  const root=useRef<HTMLElement>(null);
  const [item,select]=useState<OpenReport|null>(null);
  const [fresh,setFresh]=useState(false);
  const [form]=useState(analysisForm);
  const scroll=useRef(0);
  useEffect(()=>{
    if(root.current)return mountReportHistory(root.current,select,symbol);
  },[symbol]);
  useLayoutEffect(()=>{
    const body=root.current?.closest('.analysis-body');
    if(!body)return;
    if(item){scroll.current=body.scrollTop;body.scrollTop=0}
    else body.scrollTop=scroll.current;
  },[item]);
  const chart=item?.chart, result=item?.result;
  const drawing=result&&'proposals' in result?result as unknown as Result:null;
  const usable=drawing&&Array.isArray(drawing.trace)&&drawing.trace.length&&Array.isArray(drawing.proposals);
  return <>
    <section hidden={!!item} className="analysis-card" aria-label="分析归档" ref={root}/>
    {chart&&result&&<>
      <div className="archive-tools">
        <button type="button" onClick={()=>{select(null);setFresh(false)}}>返回归档</button>
        <button type="button" onClick={()=>onChart(chart)}>查看对应图表</button>
      </div>
      <p><strong>{chart.symbol} · {periodNames[chart.period]}</strong> · {sessions[chart.mode]} · {new Date(result.completed).toLocaleString('zh-CN',{hour12:false})}</p>
      {usable?<AnalysisDrawings chart={chart} archived={drawing} onApply={batch=>onApply(batch,chart)}/>:<>
        <Gaps evidence={result.gap_evidence} us={chart.symbol.startsWith('US.')}/>{result.analysis&&<ReportResult html={form.report({...result,coverage:result.coverage??[]},chart.symbol.startsWith('US.'))}/>}
        {result.structure?.strokes&&<StructurePanel data={result.structure} us={chart.symbol.startsWith('US.')}/>}
        {result.methods?<EvidenceDrawings chart={chart} report={result} onApply={onApply}/>:<>
        <p>这条记录没有保存可还原的画线坐标。可用该股票和周期的最新行情生成新候选。</p>
        {fresh?<AnalysisDrawings chart={chart} onApply={batch=>onApply(batch,chart)}/>:
          <button type="button" onClick={()=>setFresh(true)}>按最新行情画线</button>}</>}
      </>}
    </>}
  </>;
}

export function AllReports({onApply,onChart}:ArchiveActions){
  return <section className="market-analysis review-reports" aria-label="全部股票分析归档">
    <div className="analysis-body"><ReportHistory onApply={onApply} onChart={onChart}/></div>
  </section>;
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

export default function MarketAnalysis({chart,onMode,onClose,onSettings,onApply,busy,onStart,opened,onChart}:{
  onMode:(mode:Mode)=>void; busy:boolean; onStart:(refs:PlanPeriod[],indicators:string[],expanded:boolean,selection:Selection)=>void; opened:OpenReport|null; onChart:ArchiveActions['onChart'];
  chart:AnalysisChart; onClose:()=>void; onSettings:()=>void; onApply:ArchiveActions['onApply'];
}) {

  const [view,setView] = useState<'analysis'|'history'>('analysis');
  const dialog = useRef<HTMLDialogElement>(null);

  const [options,setOptions] = useState<AnalysisOptions|null>(null);
  const [form]=useState(analysisForm);
  const [chosen,choose]=useState(opened?.result?.methods??['strokes','patterns','gaps']);
  const [six,setSix]=useState(opened?.result?.six??false);
  const [review,setReview]=useState(opened?.result?.chan_review??true);
  const [policy,setPolicy]=useState(opened?.result?.chan_policy??'balanced');
  const output=useRef<HTMLDivElement>(null);
  const [checking,setChecking]=useState(false);
  const check=useRef<AbortController|null>(null);
  useEffect(()=>()=>check.current?.abort(),[chart]);
  async function start(){
    const [references,indicators]=form.selection();
    const selection={methods:chosen,six,chan_policy:policy,chan_review:review&&chosen.includes('strokes')};
    const controller=new AbortController();check.current=controller;setChecking(true);setError('');
    try{
      const data=await checkSample({...chart,references,indicators,...selection},controller.signal);
      if(data&&!controller.signal.aborted)onStart(data.references,indicators,data.expanded,selection);
    }catch(e){if(!controller.signal.aborted)setError((e as Error).message)}
    finally{if(!controller.signal.aborted)setChecking(false)}
  }
  const [attempt,setAttempt] = useState(0);

  const [error,setError] = useState('');
  const result=opened?.result;
  useEffect(()=>{if(opened){setView('analysis');requestAnimationFrame(()=>output.current?.scrollIntoView({block:'start'}))}},[opened]);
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
      .then(read<AnalysisOptions>).then(data=>{if(!controller.signal.aborted){form.configure({...data,defaults:opened?.result?.ref_periods??data.defaults},opened?.result?.indicators);setOptions(data)} })
      .catch(e=>{if(!controller.signal.aborted)setError(e.message)});
    return ()=>controller.abort();
  },[chart.symbol,chart.period,attempt]);
  return createPortal(<dialog className="market-analysis" ref={dialog} aria-labelledby="analysis-title"
    onCancel={e=>{e.preventDefault();onClose()}} onKeyDown={e=>e.stopPropagation()}>
    <header><span className="analysis-mark"><Sparkles size={19} aria-hidden="true"/></span><div><h2 id="analysis-title">AI 分析</h2><p className="chart-context"><span>{chart.symbol} · {view==='history'?'全部周期':periodNames[chart.period]}</span>{chart.symbol.startsWith('US.')&&chart.period.endsWith('m')&&view!=='history'?
      <select aria-label="分析时段" disabled={busy||checking} value={chart.mode} onChange={e=>{setError('');onMode(e.target.value as Mode)}}>
        <option value="regular">常规时段</option><option value="extended">扩展时段（含盘前盘后）</option><option value="all">全时段（含夜盘）</option>
      </select>:view!=='history'&&<span>{sessions[chart.mode]}</span>}</p></div>
      <button type="button" aria-label="关闭AI分析" onClick={onClose}><X size={18}/></button></header>

      <div className="analysis-mode" role="group" aria-label="AI 功能">
        <button type="button" aria-pressed={view==='analysis'} onClick={()=>setView('analysis')}><ChartNoAxesCombined size={15} aria-hidden="true"/>综合分析</button>
        <button type="button" aria-pressed={view==='history'} onClick={()=>{setView('history')}}><History size={15}/>归档</button>
      </div>
      <div className="analysis-body">
      {!options && !error && view!=='history' && <p role="status">正在读取 AI 配置…</p>}
      {view==='history'&&<ReportHistory key={chart.symbol} symbol={chart.symbol} onApply={onApply} onChart={onChart}/>}
      {options && (options.enabled ? <>
      {view==='analysis'&&<div className="analysis-card">
      <fieldset className="analysis-choices" disabled={busy||checking}>
        <legend>分析方法 <small>量价为基础，可多选</small></legend>
        {Object.entries(methods).map(([key,name])=><label key={key}>
          <input type="checkbox" checked={chosen.includes(key)} onChange={e=>choose(e.target.checked?[...chosen,key]:chosen.filter(m=>m!==key))}/>{name}
        </label>)}
      </fieldset>
      {chosen.includes('strokes')&&<div className="chan-controls">
        <select aria-label="成笔规则" disabled={busy||checking} value={six?'six':'seven'} onChange={e=>setSix(e.target.value==='six')}>
          <option value="seven">七根起笔</option><option value="six">六根起笔</option>
        </select>
        <select aria-label="信号口径" disabled={busy||checking} value={policy} onChange={e=>setPolicy(e.target.value)}>
          <option value="early">宽松 · 提前观察</option><option value="balanced">中等 · 跨周期复核</option><option value="strict">严格 · 同级一类优先</option>
        </select>
      </div>}
      {chosen.includes('strokes')&&<label className="analysis-hint"><input type="checkbox" checked={review} disabled={busy||checking} onChange={e=>setReview(e.target.checked)}/> AI 独立复核 · 额外调用一次模型</label>}
      {chosen.includes('ai_trend')&&<p className="analysis-hint">AI 趋势线会额外调用一次模型选点。</p>}
      <ReportChoices form={form} busy={busy||checking} onPeriodChange={()=>setError('')}/>
      <div className="analysis-actions">
        <button type="button" className="analysis-run" disabled={busy||checking} onClick={()=>void start()}>
          {busy?<LoaderCircle className="analysis-spinner" size={15} aria-hidden="true"/>:<Sparkles size={15} aria-hidden="true"/>}
          {checking?'正在检查数据…':busy?'正在分析…':result?'重新分析':'开始综合分析'}
        </button>
        {busy&&<button type="button" onClick={onClose}>返回看盘</button>}
      </div>
      {busy&&<p className="analysis-hint" role="status">分析进行中。可以在此等候，或返回看盘，完成后会自动打开报告。</p>}
      </div>}
    </> : view==='analysis'&&<p>启用 AI 助手后即可分析当前图表。 <button onClick={onSettings}>打开 AI 助手设置</button></p>)}
    {view==='analysis' && (error||opened?.error) && <p role="alert">{error||opened?.error} {!options && <button onClick={()=>setAttempt(a=>a+1)}>重试</button>}</p>}
    {view==='analysis' && <div ref={output}>
      {result?.supplement?<section className="analysis-card">
        <h3>Agent 需要补充{result.supplement==='history'?'历史 K 线':periodNames[result.supplement]+'行情'}</h3>
        <p>确认后沿用原来的分析选项，重新读取行情并提交。只归档最终报告。</p>
        <button className="analysis-run" disabled={busy||checking} onClick={()=>{
          const refs=[...(result.ref_periods??[])];
          if(result.supplement && result.supplement!=='history')refs.push(result.supplement);
          onStart(refs,result.indicators??[],true,{methods:result.methods??[],six:!!result.six,chan_policy:result.chan_policy??'balanced',chan_review:result.chan_review,supplemented:true});
        }}>补取并继续</button>
      </section>:result&&<>
        <ReportResult html={form.report(result,us)}/>
        {result.methods&&<EvidenceDrawings report={result} chart={opened!.chart} onApply={onApply}/>}
        <Gaps evidence={result.gap_evidence} us={us}/>
        {result.structure?.strokes&&<details><summary>本次解读的缠论依据</summary><StructurePanel data={result.structure} us={us}/></details>}
      </>}
    </div>}
    {view==='analysis'&&(options||error)&&<details className="analysis-overlay">
      <summary>仅画线</summary>
      <AnalysisDrawings key={chart.symbol+chart.period+chart.mode+chart.adjustment} localOnly={!options?.enabled} chart={chart} onApply={batch=>onApply(batch,chart)}/>
    </details>}
    </div>
  </dialog>,document.body);
}

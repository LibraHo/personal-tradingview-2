import {useEffect, useRef, useState} from 'react';
import {displayTime, periodNames} from './tradeBookClient';
import type {AnalysisChart} from './MarketAnalysis';
import {fibPrices, type DrawingPoint, type FibDrawing, type HorizontalDrawing, type TrendDrawing} from './drawingTools';
import {FibonacciLevels, type Retracement} from './FibonacciLevels';
import StructurePanel,{type Evidence} from './StructurePanel';
import {analysisPath,marketAnalysisRequest} from './marketAnalysisClient';
import './analysis-drawings.css';

const focusNames = {patterns:'顶底形态、旗形与趋势线',levels:'附近支撑 / 压力',range:'震荡 / 成交密集带',strokes:'缠论参考笔',fibonacci:'斐波那契回撤与扩展'};
type Focus = keyof typeof focusNames;
type Line = {id:string;kind:'horizontal'|'trend'|'fib';points:DrawingPoint[];levels?:number[]};
type Proposal = {id:string;label:string;evidence:string;lines:Line[];fibonacci?:Retracement};
type Candle = [number,number,number,number,number];
const lookbackMessages = {
  stable:'最近 6 笔的端点时间和价格在最后两次计算中一致。',
  exhausted:'已查到可用历史的起点，尚未验证最近 6 笔一致。',
  limit:'已达到 640 根的回看上限，尚未验证最近 6 笔一致。',
  page_limit:'已达到本次历史翻页上限，尚未验证最近 6 笔一致。',
  unavailable:'较早的行情暂时无法继续读取，仅展示已取得的数据。',
  changed:'行情来源或复权口径发生变化，本次回看已停止。'
};
type Result = {structure?:Evidence;proposals:Proposal[];trace:[number,number][];candles?:Candle[];stale:boolean;evaluated:number;
  lookback?:{status:keyof typeof lookbackMessages;counts:number[]}};
export type AnalysisDrawingBatch = {horizontal:HorizontalDrawing[];trends:TrendDrawing[];fibos:FibDrawing[]};
const colors:Record<string,string> = {
  'chan-center':'#479deb','chan-range':'#32b89a',resistance:'#ef9474',support:'#4ac6a1',consolidation:'#72a8ed','volume-band':'#af94da','swing-strokes':'#e7b85d',
};
const price = (value:number)=>value.toLocaleString('zh-CN',{maximumFractionDigits:6});

function Preview({trace,candles,proposals}:{trace:Result['trace'];candles?:Candle[];proposals:Proposal[]}) {
  if (!trace.length) return null;
  const width=480, height=candles?170:128, pad=candles?18:10;
  const prices=trace.map(([,close])=>close).concat(proposals.flatMap(p=>p.lines.flatMap(l=>l.kind==='fib'?fibPrices(l).map(level=>level.price):l.points.map(a=>a.price))));
  const hi=Math.max(...prices,...(candles||[]).map(c=>c[2])), lo=Math.min(...prices,...(candles||[]).map(c=>c[3]));
  const x=(i:number)=>pad+i*(width-2*pad)/Math.max(trace.length-1,1);
  const y=(v:number)=>hi===lo?height/2:pad+(hi-v)*(height-2*pad)/(hi-lo);
  const path=trace.map(([,v],i)=>x(i)+','+y(v)).join(' ');
  const strokeLines=proposals.find(p=>p.id==='swing-strokes')?.lines;
  const endpoints=strokeLines?.length?[strokeLines[0].points[0],...strokeLines.map(l=>l.points[1])]:[];
  return <svg className="analysis-drawing-preview" viewBox={`0 0 ${width} ${height}`} role="img" aria-label={candles?'K 线与顶底分型画笔预览':'收盘走势和所选候选线预览'}>
    {candles ? candles.map(([t,open,high,low,close],i)=>{
      const bodyWidth=Math.min(6,(width-2*pad)/candles.length*.65);
      return <g key={t} stroke="currentColor">
        <line x1={x(i)} x2={x(i)} y1={y(high)} y2={y(low)}/>
        <rect x={x(i)-bodyWidth/2} y={y(Math.max(open,close))} width={bodyWidth} height={Math.max(1,Math.abs(y(open)-y(close)))}
          fill={close>=open?'var(--theme-page,#0c1623)':'currentColor'}/>
      </g>;
    }) : <polyline points={path} fill="none" stroke="currentColor" opacity=".65" strokeWidth="1.4"/>}
    {proposals.flatMap(p=>p.lines.map(line=>{
      const [a,b]=line.points;
      if(line.kind==='fib') return <g key={line.id}>{fibPrices(line).map(level=>
        <line key={level.ratio} x1={pad} x2={width-pad} y1={y(level.price)} y2={y(level.price)} stroke={level.color} strokeDasharray="5 3"/>
      )}</g>;
      const horizontal=line.kind==='horizontal';
      return <line key={p.id+line.id} x1={horizontal?pad:x(trace.findIndex(([t])=>t===a.time))}
        y1={y(a.price)} x2={horizontal?width-pad:x(trace.findIndex(([t])=>t===b.time))}
        y2={y(horizontal?a.price:b.price)} stroke={colors[p.id]||'#72a8ed'} strokeWidth="2" strokeDasharray={horizontal?'5 3':undefined}/>;
    }))}
    {endpoints.map((a,i)=>{
      const isTop=a.price>endpoints[i===0?1:i-1].price;
      const cx=x(trace.findIndex(([t])=>t===a.time)), cy=y(a.price);
      return <g key={a.time} fill={colors['swing-strokes']}>
        <circle cx={cx} cy={cy} r="2.5"/>
        <text x={cx} y={cy+(isTop?-5:14)} textAnchor="middle" fontSize="12">{isTop?'顶':'底'}</text>
      </g>;
    })}
  </svg>;
}

function StrokeDetails({lines,symbol}:{lines:Line[];symbol:string}) {
  const market=symbol.startsWith('US.')?'US':'CN';
  const time=(p:DrawingPoint)=>displayTime(market,new Date(p.time*1000).toISOString()).slice(2,16);
  return <details className="analysis-stroke-details"><summary>逐笔起止 · {market==='US'?'美东时间':'北京时间'}</summary>
    <ol>{lines.map(line=>{
      const [a,b]=line.points, up=b.price>a.price;
      return <li key={line.id}><strong>{up?'上行笔':'下行笔'}</strong> · {up?'底':'顶'} {price(a.price)} → {up?'顶':'底'} {price(b.price)}
        <div>{time(a)} → {time(b)}</div></li>;
    })}</ol>
  </details>;
}

function batchFor(proposals:Proposal[]):AnalysisDrawingBatch {
  const batch:AnalysisDrawingBatch={horizontal:[],trends:[],fibos:[]};
  const ids=new Set<string>();
  for(const proposal of proposals) for(const line of proposal.lines){
    if(ids.has(line.id)) continue;
    ids.add(line.id);
    const color=colors[proposal.id];
    if(line.kind==='horizontal') batch.horizontal.push({id:line.id,color,price:line.points[0].price,lineStyle:2,timeframeScope:'current'});
    else if(line.kind==='fib') batch.fibos.push({id:line.id,points:line.points,levels:line.levels,timeframeScope:'current'});
    else batch.trends.push({id:line.id,color,points:line.points,lineWidth:2,extend:'none',timeframeScope:'current'});
  }
  return batch;
}

export async function readStrokes(chart:AnalysisChart,signal:AbortSignal){
  const query=new URLSearchParams({symbol:chart.symbol,period:chart.period,mode:chart.mode});
  if(chart.adjustment)query.set('adjustment',chart.adjustment);
  const response=await fetch(analysisPath+'/structure?'+query,{signal,cache:'no-store'});
  const data=await response.json();
  if(!response.ok||!data.structure)throw Error(typeof data.detail==='string'?data.detail:'当前暂无参考笔数据，请稍后重试。');
  return data as Result & {structure:Evidence};
}

export default function AnalysisDrawings({chart,onApply,localOnly=false}:{localOnly?:boolean;chart:AnalysisChart;onApply:(batch:AnalysisDrawingBatch)=>void}){
  const [extensions,setExtensions]=useState('auto');
  const [focus,setFocus]=useState<Focus>(localOnly?'strokes':'levels');
  const [result,setResult]=useState<Result|null>(null);
  const [selected,setSelected]=useState<string[]>([]);
  const [notice,setNotice]=useState(''), [error,setError]=useState(''), [busy,setBusy]=useState(false);
  const pending=useRef<AbortController|null>(null);
  useEffect(()=>()=>pending.current?.abort(),[]);
  async function generate(){
    if(pending.current) return;
    const controller=new AbortController();
    pending.current=controller;setBusy(true);setResult(null);setError('');setNotice('');
    try {
      const data=focus==='strokes'?await readStrokes(chart,controller.signal):await marketAnalysisRequest<Result>({...chart,drawing_focus:focus,extensions,references:[]},controller.signal);
      if(!controller.signal.aborted){setResult(data);setSelected(data.proposals.map(p=>p.id))}
    } catch(e){if(!controller.signal.aborted)setError((e as Error).message)}
    finally{pending.current=null;if(!controller.signal.aborted)setBusy(false)}
  }
  const checked=result?.proposals.filter(p=>selected.includes(p.id))||[];
  const firstStrokeTime=result?.proposals.find(p=>p.id==='swing-strokes')?.lines[0]?.points[0].time;
  const previewStart=result?.candles&&firstStrokeTime!==undefined
    ? Math.max(0,Math.min(result.trace.length-80,result.trace.findIndex(([t])=>t===firstStrokeTime)-2)) : 0;
  return <div className="analysis-drawings">
    <div className="analysis-card">
    <fieldset className="analysis-choices" disabled={busy}><legend>画线类型</legend>{(Object.keys(focusNames) as Focus[]).filter(k=>!localOnly||k==='strokes').map(k=>
      <label key={k}><input type="radio" name="analysis-focus" checked={focus===k} onChange={()=>{setFocus(k);setResult(null);setError('');setNotice('')}}/>{focusNames[k]}</label>)}</fieldset>
    {focus==='strokes'&&<p>分析参考笔、平台震荡区间、中枢和一二三类买卖点。可勾选要添加的参考笔及边界线。</p>}
    {focus==='fibonacci'&&<label className="analysis-select">顺势扩展
      <select aria-label="顺势扩展" disabled={busy} value={extensions} onChange={e=>{setExtensions(e.target.value);setResult(null);setNotice('')}}>
        <option value="auto">自动 · 收盘突破波段终点时显示</option><option value="always">包含扩展线</option><option value="off">仅回撤线</option>
      </select></label>}
    <p>使用{periodNames[chart.period]}已完成的 K 线生成候选，勾选后添加到当前周期。</p>
    <button className="analysis-run" type="button" disabled={busy} onClick={()=>void generate()}>{busy?'正在生成候选…':focus==='strokes'?'分析缠论参考笔':'生成画线建议'}</button>
    </div>
    {error&&<p role="alert">{error}</p>}
    {result&&<section className="analysis-card" aria-label="画线预览"><h3>候选预览 <small>{result.trace.length} 根已完成 K 线{result.stale?' · 缓存未同步':''}</small></h3>
      {result.lookback&&<p>参与计算的已收盘 K 线：{result.lookback.counts.join(' → ')} 根。{lookbackMessages[result.lookback.status]}</p>}
      {result.structure&&<StructurePanel data={result.structure} us={chart.symbol.startsWith('US.')}/>}
      {!!result.proposals.length&&<><Preview trace={result.trace.slice(previewStart)} candles={result.candles?.slice(previewStart)} proposals={checked}/>
        <ul className="analysis-proposals">{result.proposals.map(p=><li key={p.id}>
          <label><input type="checkbox" checked={selected.includes(p.id)} onChange={e=>{setSelected(e.target.checked?[...selected,p.id]:selected.filter(id=>id!==p.id));setNotice('')}}/>
            <strong>{p.label}</strong><span>{p.lines.length===1&&p.lines[0].kind==='horizontal'?price(p.lines[0].points[0].price):p.lines[0].kind==='horizontal'?p.lines.map(l=>l.points[0].price).sort((a,b)=>a-b).map(price).join(' – '):p.fibonacci?p.fibonacci.levels.length+' 档':p.lines.length+(p.id==='swing-strokes'?' 笔':' 段')}</span></label>
          <small>{p.evidence}</small>
          {p.id==='swing-strokes'&&<StrokeDetails lines={p.lines} symbol={chart.symbol}/>}
          {p.fibonacci&&<FibonacciLevels value={p.fibonacci} symbol={chart.symbol} period={chart.period}/>}</li>)}</ul>
        <button className="analysis-run" type="button" disabled={!checked.length||!!notice} onClick={()=>{
          try{onApply(batchFor(checked));setError('');setNotice('已添加到当前周期，可在「画线管理」中调整。')}
          catch(e){setError((e as Error).message)}
        }}>添加所选画线</button> {notice&&<p role="status">{notice}</p>}</>}
      {!result.proposals.length&&<p>{focus==='strokes'?'这段行情还没有能连成一笔的顶底分型。合并包含 K 线后，两个分型之间至少要留一根独立 K 线。':result.evaluated?'AI 判断本次候选依据不足。':'这段行情没有形成所选结构。'}</p>}
    </section>}
  </div>;
}

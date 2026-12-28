import ChanContext from './ChanContext';
import ChanLevels from './ChanLevels';

import {Check, Plus, Sparkles} from 'lucide-react';
import {useEffect, useRef, useState} from 'react';
import {displayTime} from './tradeBookClient';
import type {AnalysisChart} from './MarketAnalysis';
import {fibPrices, type DrawingPoint, type FibDrawing, type HorizontalDrawing, type TrendDrawing} from './drawingTools';
import {FibonacciLevels, type Retracement} from './FibonacciLevels';
import StructurePanel,{pointLabel,type Evidence} from './StructurePanel';
import {noteId} from './drawingNames';
import {DrawingPeriods,type Scope} from './DrawingPeriods';
import {checkSample,marketAnalysisRequest} from './marketAnalysisClient';
import './analysis-drawings.css';

const focusNames = {strokes:'缠论 · 参考笔、背驰与买卖点',ai_trend:'AI 选点拟合趋势线',patterns:'规则识别 · 趋势线、图形与分型',levels:'附近支撑 / 压力',range:'震荡 / 成交密集带',fibonacci:'斐波那契回撤与扩展'};
type Focus = keyof typeof focusNames;
const focusButtons:Record<Focus,string> = {
  strokes:'缠论画线', ai_trend:'AI 趋势线', patterns:'形态识别',
  levels:'支撑与压力', range:'震荡与密集带', fibonacci:'斐波那契',
};
type Line = {id:string;kind:'horizontal'|'trend'|'fib'|'marker';points:DrawingPoint[];levels?:number[]};
type Proposal = {anchors?:DrawingPoint[];visible?:boolean;group?:string;span?:number;id:string;label:string;evidence:string;lines:Line[];fibonacci?:Retracement};
type Candle = [number,number,number,number,number];
const lookbackMessages = {
  stable:'两次回看中，最近 6 笔端点、最近中枢边界与近期买卖点状态一致。',
  exhausted:'已查到可用历史的起点，未完成结构一致性验证，标注可能随样本变化。',
  limit:'已达到 639 根已收盘 K 线的回看上限，未完成结构一致性验证，标注可能随样本变化。',
  page_limit:'已达到本次历史翻页上限，未完成结构一致性验证，标注可能随样本变化。',
  unavailable:'较早的行情暂时无法继续读取，仅展示已取得的数据。',
  changed:'行情来源或复权口径发生变化，本次回看已停止。'
};
export type Result = {histogram?:[number,number][];expanded?:boolean;ref_periods?:string[];references?:Evidence[];query_kind?:string;structure?:Evidence;proposals:Proposal[];trace:[number,number][];candles?:Candle[];stale:boolean;evaluated:number;
  lookback?:{status:keyof typeof lookbackMessages;counts:number[]}};
export type AnalysisDrawingBatch = {groupTitle?:string;horizontal:HorizontalDrawing[];trends:TrendDrawing[];fibos:FibDrawing[]};
const colors:Record<string,string> = {
  'AI 压力线':'#4788ed','AI 支撑线':'#149989',
  '下降压力趋势线':'#508deb','上升支撑趋势线':'#159e88','杯形':'#9775de','杯柄形':'#9775de',
  'W 底':'#159e88','M 顶':'#e78048','多重底':'#159e88','多重顶':'#e78048',
  '看涨吞没':'#d05258','看跌吞没':'#159e88','顶分型':'#be7020','底分型':'#357ade',
  'chan-center':'#479deb','chan-range':'#32b89a',resistance:'#ef9474',support:'#4ac6a1',consolidation:'#72a8ed','volume-band':'#af94da','swing-strokes':'#e7b85d',
};
const price = (value:number)=>value.toLocaleString('zh-CN',{maximumFractionDigits:6});

function Preview({trace,candles,proposals,data,us,previous,segments=false,histogram,invalid=false,includeTail=true}:{segments?:boolean;invalid?:boolean;histogram?:[number,number][];previous?:boolean;includeTail?:boolean;data?:Evidence;us:boolean;trace:Result['trace'];candles?:Candle[];proposals:Proposal[]}) {
  if (!trace.length) return null;
  const width=480, height=candles?226:128, pad=candles?32:10;
  const prices=trace.map(([,close])=>close).concat(proposals.flatMap(p=>p.lines.flatMap(l=>l.kind==='fib'?fibPrices(l).map(level=>level.price):l.points.map(a=>a.price))));
  const hi=Math.max(...prices,...(candles||[]).map(c=>c[2])), lo=Math.min(...prices,...(candles||[]).map(c=>c[3]));
  const x=(i:number)=>pad+i*(width-2*pad)/Math.max(trace.length-1,1);
  const y=(v:number)=>hi===lo?height/2:pad+(hi-v)*(height-2*pad)/(hi-lo);
  const path=trace.map(([,v],i)=>x(i)+','+y(v)).join(' ');
  const strokeLines=proposals.find(p=>p.id==='swing-strokes')?.lines;
  const endpoints=strokeLines?.length?[strokeLines[0].points[0],...strokeLines.map(l=>l.points[1])]:[];
  const zone=data?.platforms.at(-1);
  const tx=(t:number)=>x(Math.max(0,trace.findIndex(row=>row[0]>=t)));
  const date=(t:number)=>new Date(t*1000).toLocaleDateString('zh-CN',{timeZone:us?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit'});
  const bound=zone&&data?[tx(zone.origin_time??data.strokes[zone.start][0]),tx(data.strokes[zone.end][0])]:null;
  const bandLeft=zone?.band_start!=null?tx(zone.band_start):bound?.[0];
  const macd=histogram?.filter(([t])=>t>=trace[0][0]&&t<=trace[trace.length-1][0])??[];
  const max=Math.max(.0000001,...macd.map(r=>Math.abs(r[1])));
  const match=data?.divergence?.history.filter(h=>h.from>=trace[0][0]&&['candidate','pending'].includes(h.state)).at(-1);
  return <svg className="analysis-drawing-preview"  viewBox={`0 0 ${width} ${height+(macd.length?76:0)}`} role="img" aria-label={candles?'K 线与顶底分型画笔预览':'收盘走势和所选候选线预览'}>
    {data&&<>
      {[hi,(hi+lo)/2,lo].map((v,i)=><g key={i}>
        <path d={`M${pad} ${y(v)}H${width-pad}`} stroke="currentColor" opacity=".18"/>
        <text x="2" y={y(v)+3} fontSize="10" fill="currentColor">{Number(v.toPrecision(4))}</text>
      </g>)}
      {[0,Math.floor(trace.length/2),trace.length-1].map((i,k)=><text key={k} x={x(i)} y={height-3} fontSize="10" fill="currentColor" textAnchor="middle">{date(trace[i][0])}</text>)}
      {data.candidates.concat(data.observations??[]).filter(p=>p.kind.startsWith('三')&&p.basis&&p.state!=='invalid'&&p.state!=='stale').map(p=>{
        const z=p.basis!,start=trace.findIndex(([t])=>t>=z.start),end=tx(data.strokes[p.index][0]);
        if(start<0||end<=x(start))return null;
        const level=p.boundary??z.low;
        return <g key={p.kind+p.index} stroke="currentColor" opacity=".85">
          <line x1={x(start)} x2={end} y1={y(level)} y2={y(level)} strokeDasharray="2 3"/>
          <title>{'回试边界 '+price(level)}</title>
        </g>
      })}
      {previous&&data.platforms.slice(-2,-1).map(z=>{
        const start=tx(z.band_start??z.origin_time??data.strokes[z.start][0]),end=tx(data.strokes[z.end][0]);
        return end>start?<rect key={start} x={start} width={end-start} y={y(z.high)} height={y(z.low)-y(z.high)} fill="#479deb" fillOpacity=".1" stroke="#479deb" strokeDasharray="4 3"><title>前中枢 {z.low} – {z.high}</title></rect>:null;
      })}
      {zone?.entry_start!=null&&bandLeft!=null&&tx(zone.entry_start)<bandLeft&&proposals.some(p=>p.id==='chan-center')&&
       <rect x={tx(zone.entry_start)} width={bandLeft-tx(zone.entry_start)} y={y(zone.high)} height={y(zone.low)-y(zone.high)} fill="none" stroke={colors['chan-center']} strokeDasharray="4 3"><title>进入笔触及区间</title></rect>}
      {zone&&bound&&bandLeft!=null&&proposals.some(p=>p.id==='chan-center')&&<rect x={bandLeft} width={bound[1]-bandLeft} y={y(zone.high)} height={y(zone.low)-y(zone.high)} fill={colors['chan-center']} opacity=".2"/>}
    </>}
    {candles ? candles.map(([t,open,high,low,close],i)=>{
      const bodyWidth=Math.min(6,(width-2*pad)/candles.length*.65);
      return <g key={t} stroke="currentColor" opacity=".62"><title>{date(t)+'　开 '+open+'　高 '+high+'　低 '+low+'　收 '+close}</title>
        <line x1={x(i)} x2={x(i)} y1={y(high)} y2={y(low)}/>
        <rect x={x(i)-bodyWidth/2} y={y(Math.max(open,close))} width={bodyWidth} height={Math.max(1,Math.abs(y(open)-y(close)))}
          fill={close>=open?'var(--theme-page,#0c1623)':'currentColor'}/>
      </g>;
    }) : <polyline points={path} fill="none" stroke="currentColor" opacity=".65" strokeWidth="1.4"/>}
    {proposals.flatMap(p=>p.lines.map(line=>{
      const [a,b]=line.points;
      if(line.kind==='marker'){
        const cx=tx(a.time),cy=y(a.price),below=['底分型','看涨吞没'].includes(p.id);
        const offset=p.group==='分型'?12:24;
        return <g key={p.id} fill={colors[p.id]}><title>{p.label+' · '+price(a.price)}</title>
          <circle cx={cx} cy={cy} r="3"/><text x={Math.min(width-30,cx)} y={cy+(below?offset:-offset)}
            fontSize="10" textAnchor="middle">{p.label}</text></g>;
      }
      if(line.kind==='fib') return <g key={line.id}>{fibPrices(line).map(level=>
        <line key={level.ratio} x1={pad} x2={width-pad} y1={y(level.price)} y2={y(level.price)} stroke={level.color} strokeDasharray="5 3"/>
      )}</g>;
      const horizontal=line.kind==='horizontal';
      return <line key={p.id+line.id} x1={horizontal?(p.id==='chan-center'?bandLeft:bound?.[0])??pad:x(trace.findIndex(([t])=>t===a.time))}
        y1={y(a.price)} x2={horizontal?bound?.[1]??width-pad:x(trace.findIndex(([t])=>t===b.time))}
        y2={y(horizontal?a.price:b.price)} stroke={colors[p.id]||'#72a8ed'} strokeWidth="2" strokeDasharray={horizontal||p.group==='局部'||(p.id==='swing-strokes'&&line===strokeLines?.at(-1))?'5 3':undefined}><title>{p.label+' · '+p.evidence}</title></line>;
    }))}
    {proposals.flatMap(p=>p.anchors?.map((a,i)=><circle key={p.id+a.time} cx={tx(a.time)} cy={y(a.price)}
      r="3.6" fill="var(--theme-page,#fff)" stroke={colors[p.id]} strokeWidth="1.8">
      <title>{p.label+' · '+(i+1)+' · '+price(a.price)}</title></circle>)??[])}
    {includeTail&&strokeLines?.length&&data?.tail?.length ? <g fill="#b27a02">
      <polyline points={data.tail.map(([t,v])=>tx(t)+','+y(v)).join(' ')} fill="none" stroke="currentColor" style={{color:'#c48a13'}} strokeWidth="2" strokeDasharray="4 3"/>
      <circle cx={tx(data.as_of)} cy={y(data.close)} r="3"><title>{'最新收盘 '+price(data.close)}</title></circle>
    </g>:null}
    {segments&&data?.segments?.map(seg=>{
      const a=data.strokes[seg.start],b=data.strokes[seg.end];
      if(!a||!b||a[0]<trace[0][0])return null;
      return <path key={'seg'+seg.start} d={`M${tx(a[0])} ${y(a[1])}L${tx(b[0])} ${y(b[1])}`} stroke="#e5841c" strokeWidth="3" opacity=".86" strokeDasharray={seg.confirmed==null?'6 4':undefined}><title>{(seg.up?'向上':'向下')+' · '+(seg.confirmed==null?'未确认':'已结束')}</title></path>
    })}
    {!!macd.length&&<g transform={`translate(0 ${height+6})`}>
      {match&&[[match.from,match.to,'#8495af'],[match.start,match.pivot,'#ec5795']].map(([a,b,c])=>
        <rect key={a} x={tx(Number(a))} width={tx(Number(b))-tx(Number(a))} height="67" fill={String(c)} opacity=".22"/>)}
      <text x={pad} y="11" fontSize="10" fill="currentColor">MACD 12/26/9{match?' · '+(match.trend?'趋势':'盘整')+'背驰 · 面积比 '+(match.ratio*100).toFixed(0)+'%':''}</text>
      {macd.map(([t,v])=><path key={t} d={`M${tx(t)} 40v${-24*v/max}`} stroke={v>0?'#d34e65':'#089673'} strokeWidth={Math.min(4,340/macd.length)}/>)}
    </g>}
    {endpoints.map((a,i)=>{
      const isTop=a.price>endpoints[i===0?1:i-1].price;
      const cx=x(trace.findIndex(([t])=>t===a.time)), cy=y(a.price);
      const divergence=data?.divergence?.history.find(h=>h.pivot===a.time&&(h.state==='candidate'||h.state==='pending'));

      const pending=data?.observations?.filter(c=>c.state==='pending'&&data.strokes[c.index][0]===a.time).map(c=>pointLabel(c.kind)).join('/');
      const signals=data?.candidates.filter(c=>data.strokes[c.index][0]===a.time).map(c=>pointLabel(c.kind)).join('/');
      const expired=invalid&&data?.observations?.find(c=>c.state==='invalid'&&data.strokes[c.index][0]===a.time);
      if(!signals&&!divergence&&!pending)return expired?<g key={a.time}><circle cx={cx} cy={cy} r="7" stroke="#8893a4" strokeDasharray="2 2" fill="none"/><title>{pointLabel(expired.kind)+' 已失效'}</title></g>:null;
      const label=signals||pending||'';
      const color=label.startsWith('B')?'#bd2646':'#08775c';
      const half=label.length*3.6+5;
      const badgeY=cy+(isTop?-12:12);
      const badgeX=Math.max(half,Math.min(width-half,cx));
      return <g key={a.time} fill={signals?'var(--theme-text)':colors['swing-strokes']}>
        <title>{[date(a.time),price(a.price),signals||pending&&pending+' 待确认',divergence?'背驰候选 · 面积比 '+(divergence.ratio*100).toFixed(1)+'%':''].filter(Boolean).join(' · ')}</title>
        {divergence&&<g fill="var(--theme-text,#627f9e)">
          <circle cx={cx} cy={cy} r="5" fill="none" stroke="currentColor" strokeDasharray={divergence.state==='pending'?'2 2':undefined}/>
          <text x={cx} y={Math.min(height-14,Math.max(10,cy+(isTop?-26:30)))} fontSize="10" textAnchor="middle">背驰</text>
        </g>}
        <circle cx={cx} cy={cy} r="2.5"/>
        {label&&<g transform={`translate(${badgeX} ${badgeY})`}>
          <rect x={-half} y="-8" width={half*2} height="16" rx="8" fill={signals?color:'#fff'} stroke={color} strokeDasharray={signals?undefined:'3 2'}/>
          <text y="4" fill={signals?'white':color} textAnchor="middle" fontWeight="700" fontSize="11">{label}</text>
        </g>}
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

function batchFor(showSignals:boolean,proposals:Proposal[],scope:Scope,result:Result,period:string,focus:Focus,includeTail=true,previous=false,segments=false):AnalysisDrawingBatch {
  const batch:AnalysisDrawingBatch={horizontal:[],trends:[],fibos:[]};
  const ids=new Set<string>(),data=result.structure,zone=data?.platforms.at(-1);
  for(const proposal of proposals){
    const color=colors[proposal.id];
    const center=proposal.id==='chan-center';
    if(zone&&data&&(center||proposal.id==='chan-range')){
      const low=center?zone.low:zone.range_low,high=center?zone.high:zone.range_high;
      if(low!=null&&high!=null){
        if(center&&previous){
          const earlier=data.platforms.at(-2);
          if(earlier&&!earlier.clipped&&earlier.end>earlier.start){
            batch.trends.push({id:'zone-center-ai-strokes-'+period+'-2-line-prev-'+proposal.lines[0].id,
              points:[{time:earlier.band_start??earlier.origin_time??data.strokes[earlier.start][0],price:earlier.low},{time:data.strokes[earlier.end][0],price:earlier.high}],
              color,lineWidth:1,lineStyle:2,...scope});
          }
        }
        if(zone.clipped)throw Error('旧快照缺少平台起点，请重新计算参考笔。');
        const points=[{time:(center?zone.band_start:undefined)??zone.origin_time??data.strokes[zone.start][0],price:low},{time:data.strokes[zone.end][0],price:high}];
        batch.trends.push({id:'zone-'+(center?'center':'band')+'-ai-strokes-'+period+'-1-line-'+proposal.lines[0].id,
          points,color,lineWidth:1,lineStyle:center?0:2,...scope});
        continue;
      }
    }
    for(const line of proposal.lines){
      if(line.kind==='marker'){
        const a=line.points[0],id=noteId(line.id,proposal.label);
        if(id)batch.trends.push({id,color,points:[a,{...a,time:a.time+1}],lineWidth:1,extend:'none',...scope});
        continue;
      }
      if(ids.has(line.id))continue;
      ids.add(line.id);
      const end=line.points[1]?.time;
      const divergence=data?.divergence?.history.find(h=>h.pivot===end&&['candidate','pending'].includes(h.state));
      const tag=focus!=='strokes'?'':divergence&&!data?.stale?(divergence.side==='top'?'td':'bd')+(divergence.state==='pending'?'p':''):'';
      const side=focus==='strokes'?(line.points[1].price>line.points[0].price?'up':'down')+'-n-n':'line';
      const id='ai-'+focus+'-'+period+'-'+ids.size+'-'+side+'-'+(tag?'evt'+tag+'-':'')+line.id;
      if(line.kind==='horizontal')batch.horizontal.push({id,color,price:line.points[0].price,lineStyle:2,...scope});
      else if(line.kind==='fib')batch.fibos.push({id,points:line.points,levels:line.levels,...scope});
      else batch.trends.push({id,color,points:line.points,lineWidth:2,...(proposal.id==='swing-strokes'&&line===proposal.lines.at(-1)?{lineStyle:2 as const}:{}),extend:'none',...scope});
    }
  }
  if(showSignals&&focus==='strokes'&&data&&!data.stale){
    const times=new Set(proposals.filter(p=>p.id==='swing-strokes').flatMap(p=>p.lines.flatMap(l=>l.points.map(pt=>pt.time))));
    for(const [index,[time,price]] of data.strokes.entries()){
      if(!times.has(time))continue;
      const labels=[...new Set(data.candidates.filter(c=>c.index===index).map(c=>pointLabel(c.kind)))];
      if(!labels.length)continue;
      const id=noteId('chan-point-'+period+'-'+time,labels.join('/'));
      if(id)batch.trends.push({id,points:[{time,price},{time:time+1,price}],color:labels[0].startsWith('B')?'#bd3749':'#08795a',lineWidth:1,extend:'none',...scope});
    }
  }
  if(segments&&data)for(const seg of data.segments??[]){
    const points=[seg.start,seg.end].map(i=>({time:data.strokes[i][0],price:data.strokes[i][1]}));
    batch.trends.push({id:'chan-segment-'+period+'-'+points[0].time+'-'+data.key?.slice(0,12),color:'#e5841c',points,lineWidth:3,lineStyle:seg.confirmed==null?2:0,extend:'none',...scope});
  }
  if(includeTail&&data?.tail&&proposals.some(p=>p.id==='swing-strokes')){
    const tail=data.tail;
    for(let i=1;i<tail.length;i++){
      const points=tail.slice(i-1,i+1).map(([time,price])=>({time,price}));
      batch.trends.push({id:'chan-tail-'+period+'-'+data.as_of+'-'+i+'-'+data.key?.slice(0,12),
        color:'#c48a13',points,lineWidth:2,lineStyle:2,extend:'none',...scope});
    }
  }
  return batch;
}

function ModelPoints({points,symbol}:{points:DrawingPoint[];symbol:string}){
 const us=symbol.startsWith('US.');
 return <small>模型选点 · {us?'美东时间':'北京时间'}<br/>{points.map(a=>
   <span key={a.time} style={{display:'inline-block',marginRight:12,fontVariantNumeric:'tabular-nums'}}>
    {displayTime(us?'US':'CN',new Date(a.time*1000).toISOString()).slice(5,16)} · {price(a.price)}
   </span>)}</small>
}

export default function AnalysisDrawings({chart,onApply,localOnly=false,archived}:{archived?:Result;localOnly?:boolean;chart:AnalysisChart;onApply:(batch:AnalysisDrawingBatch)=>void}){
  const [six,setSix]=useState(!!archived?.structure?.six);
  const [policy,setPolicy]=useState(archived?.structure?.chan_policy??'balanced');
  const [segments,setSegments]=useState(false),[macd,setMacd]=useState(false),[invalid,setInvalid]=useState(false),[levels,setLevels]=useState(false);
  const [context,showContext]=useState(false);
  const [extensions,setExtensions]=useState('auto');
  const [focus,setFocus]=useState<Focus>(()=>archived?.query_kind&&Object.hasOwn(focusNames,archived.query_kind)?archived.query_kind as Focus:'strokes')
  const [scope,setScope]=useState<Scope>({timeframeScope:'current'});
  const [interpretError,setInterpretError]=useState('');
  const [reading,setReading]=useState(''),[interpreting,setInterpreting]=useState(false);
  const [result,setResult]=useState<Result|null>(archived??null);
  const [includeTail,setIncludeTail]=useState(true);
  const [showSignals,setShowSignals]=useState(true);
  const [selected,setSelected]=useState<string[]>(()=>archived?.proposals.filter(p=>p.id!=='chan-range'&&p.visible!==false).map(p=>p.id)??[]);
  const [notice,setNotice]=useState(''), [error,setError]=useState(''), [busy,setBusy]=useState(false);
  const pending=useRef<AbortController|null>(null);
  useEffect(()=>()=>pending.current?.abort(),[]);
  async function interpret(){
    const key=result?.structure?.key;
    if(!key||pending.current)return;
    const controller=new AbortController();
    pending.current=controller;setInterpreting(true);setInterpretError('');
    try{
      const reply=await marketAnalysisRequest<{analysis:string;structure:Evidence}>(
        {...chart,indicators:['MACD'],references:result?.ref_periods??[],expanded:result?.expanded,structure_key:key,six,chan_policy:policy},controller.signal,true);
      if(reply.structure?.key!==key)throw Error('行情已变化，请重新计算参考笔。');
      if(!controller.signal.aborted)setReading(reply.analysis);
    }catch(e){if(!controller.signal.aborted)setInterpretError((e as Error).message)}
    finally{pending.current=null;if(!controller.signal.aborted)setInterpreting(false)}
  }
  async function generate(){
    setReading('');setInterpretError('');
    if(pending.current) return;
    const controller=new AbortController();
    pending.current=controller;setBusy(true);setResult(null);setError('');setNotice('');
    try {
      const body={...chart,...(focus==='strokes'?{six,chan_policy:policy}:{}),drawing_focus:focus,extensions,references:[]};
      const sample=await checkSample(body,controller.signal);
      if(!sample)return;
      const data=await marketAnalysisRequest<Result>({...body,...sample},controller.signal,true);
      if(!controller.signal.aborted){setResult(data);setIncludeTail(true);setSelected(data.proposals.filter(p=>p.id!=='chan-range'&&p.visible!==false).map(p=>p.id))}
    } catch(e){if(!controller.signal.aborted)setError((e as Error).message)}
    finally{pending.current=null;if(!controller.signal.aborted)setBusy(false)}
  }
  const swing=result?.proposals.find(p=>p.id==='swing-strokes');
  const withStrokes=selected.includes('swing-strokes');
  const [compare,setCompare]=useState(true);
  const earlier=result?.structure?.platforms.at(-2);
  const comparable=!!earlier&&!earlier.clipped&&earlier.end>earlier.start&&selected.includes('chan-center');
  const [depth,setDepth]=useState(archived?0:6);
  const checked=result?.proposals.filter(p=>selected.includes(p.id)).map(p=>p.id==='swing-strokes'&&depth?{...p,lines:p.lines.slice(-depth)}:p)||[];
  const firstStrokeTime=result?.proposals.find(p=>p.id==='swing-strokes')?.lines[0]?.points[0].time;
  const previewStart=result?.candles&&firstStrokeTime!==undefined
    ? Math.max(0,Math.min(result.trace.length-80,result.trace.findIndex(([t])=>t===firstStrokeTime)-2)) : 0;

  return <div className="analysis-drawings">
    {!archived&&<><div className="drawing-setup">
      <h3 id="drawing-type-title">画线类型</h3>
      <button className={result?'':'analysis-run'} type="button" disabled={busy||interpreting} onClick={()=>void generate()}>{busy?(focus==='ai_trend'?'模型正在选点…':'正在生成候选…'):focus==='ai_trend'?'让 AI 选点':focus==='strokes'?'计算缠论参考笔':'生成画线建议'}</button>
    </div>
    <div className="drawing-types" role="group" aria-labelledby="drawing-type-title">
      {(Object.keys(focusNames) as Focus[]).filter(k=>!localOnly||k==='strokes').map(k=>
        <button key={k} type="button" aria-pressed={focus===k} title={focusNames[k]} disabled={busy||interpreting}
          onClick={()=>{
            if(k===focus)return;
            setFocus(k);setResult(null);setError('');setNotice('');setReading('');setInterpretError('');
          }}>
          {focus===k&&<Check size={15} aria-hidden="true"/>}{focusButtons[k]}
        </button>)}
    </div>
    {focus==='strokes'&&!archived&&<div className="chan-controls">
      <select aria-label="成笔规则" disabled={busy||interpreting} value={six?'six':'seven'} onChange={e=>{setSix(e.target.value==='six');setResult(null);setNotice('')}}>
        <option value="seven">七根起笔</option><option value="six">六根起笔</option>
      </select>
      <select aria-label="信号口径" disabled={busy||interpreting} value={policy} onChange={e=>{setPolicy(e.target.value);setResult(null);setNotice('')}}>
        <option value="early">宽松 · 提前观察</option><option value="balanced">中等 · 跨周期复核</option><option value="strict">严格 · 同级一类优先</option>
      </select>
    </div>}
    {focus==='ai_trend'&&<p>将当前周期已收盘的开高低收发给已配置的模型，由它独立选择高低点。圆点标出原始价格，实线为拟合结果。没有清晰趋势时可以不画。</p>}
    {focus==='patterns'&&<p>自动筛选趋势线、W 底、M 顶、多重顶底、旗形、杯形和杯柄形。最近的吞没与顶底分型可单独标注。</p>}
    {focus==='fibonacci'&&<label className="analysis-select">顺势扩展
      <select aria-label="顺势扩展" disabled={busy} value={extensions} onChange={e=>{setExtensions(e.target.value);setResult(null);setNotice('')}}>
        <option value="auto">自动 · 收盘突破波段终点时显示</option><option value="always">包含扩展线</option><option value="off">仅回撤线</option>
      </select></label>}

    </>}
    {error&&!result&&<p role="alert">{error}</p>}
    {result&&<section className="analysis-card drawing-result" aria-label="画线预览">
      <h3>{archived?'归档快照 · '+(focusButtons[focus]||'画线'):'画线预览'} <small>{result.trace.length} 根已收盘 · {result.stale?'缓存未同步':'已归档'}</small></h3>
      {focus==='patterns'&&!!result.proposals.length&&<div className="pattern-tools">
        <span>已选 {checked.length} / {result.proposals.length} · 少于 13 根的局部形态和单点标注默认隐藏</span>
        <button type="button" onClick={()=>{setSelected(result.proposals.filter(p=>p.visible).map(p=>p.id));setNotice('')}}>恢复默认</button>
        <button type="button" onClick={()=>{setSelected([]);setNotice('')}}>清空选择</button>
      </div>}
      {!!result.proposals.length&&<><Preview segments={segments} invalid={invalid} histogram={macd?result.histogram:undefined} previous={comparable&&compare} trace={result.trace.slice(previewStart)} candles={result.candles?.slice(previewStart)} includeTail={includeTail} proposals={checked} data={showSignals||!result.structure?result.structure:{...result.structure,candidates:[],observations:[]}} us={chart.symbol.startsWith('US.')}/>

        {result.structure&&<div className="chan-controls">
          {!!result.structure.segments?.length&&<button type="button" aria-pressed={segments} onClick={()=>{setSegments(!segments);if(!segments)setDepth(0)}}>线段</button>}
          {!!result.histogram?.length&&<button type="button" aria-pressed={macd} onClick={()=>setMacd(!macd)}>MACD 对照</button>}
          {showSignals&&<button type="button" aria-pressed={invalid} onClick={()=>setInvalid(!invalid)}>失效点</button>}
          {!archived&&['1d','5m'].includes(chart.period)&&<button type="button" aria-pressed={levels} onClick={()=>setLevels(!levels)}>三级对照</button>}
        </div>}
        {levels&&!archived&&result.structure&&<ChanLevels current={result.structure} chart={chart}/>}
        {segments&&result.structure?.segments?.length?<details><summary>线段依据 · 橙色虚线未确认</summary>
          {result.structure.segments.map(s=><p key={s.start}>{s.up?'上升':'下降'} · {s.end-s.start} 笔 · {({gap:'缺口后反向分型确认',origin:'回到起点',fractal:'特征序列分型',gap_wait:'等待缺口后反向分型',forming:'形成中'} as Record<string,string>)[s.reason]}</p>)}
        </details>:null}
        {showSignals&&result.structure&&checked.some(p=>p.id==='swing-strokes')&&<small>红 B 买点 · 绿 S 卖点　实心候选可加入为文字，虚线待确认仅供预览。</small>}
        {result.structure?<div className="chan-choices" role="group" aria-label="选择画线">
          {result.proposals.map(p=><label key={p.id}>
            <input type="checkbox" checked={selected.includes(p.id)} onChange={e=>{
              setSelected(e.target.checked?[...selected,p.id]:selected.filter(id=>id!==p.id));setNotice('');
            }}/>
            <span>{p.id==='swing-strokes'?'参考笔':p.id==='chan-center'?'参考中枢':p.id==='chan-range'?'震荡区间':p.label}</span>
            <small>{p.id==='swing-strokes'?(depth?Math.min(depth,p.lines.length):p.lines.length)+' / '+p.lines.length+' 笔':p.lines.map(l=>l.points[0].price).sort((a,b)=>a-b).map(price).join(' – ')}</small>
          </label>)}
          {comparable&&<label><input type="checkbox" checked={compare} onChange={e=>setCompare(e.target.checked)}/><span>对照前中枢</span><small>{earlier?.low} – {earlier?.high}</small></label>}
          {withStrokes&&<div className="chan-extras"><label>显示范围<select value={depth} onChange={e=>{setDepth(Number(e.target.value));setNotice("")}}><option value="3">最近 3 笔</option><option value="6">最近 6 笔</option><option value="0">全部参考笔</option></select></label>
            {!!result.structure.tail?.length&&<label><input type="checkbox" checked={includeTail} onChange={e=>{setIncludeTail(e.target.checked);setNotice('')}}/>跟踪至收盘</label>}
            {<label><input type="checkbox" checked={showSignals} onChange={e=>{setShowSignals(e.target.checked);setNotice('')}}/>加入买卖点文字</label>}
          </div>}
        </div>:<>
        <ul className="analysis-proposals">{[...result.proposals].sort((a,b)=>Number(!!b.visible)-Number(!!a.visible)).map(p=><li key={p.id}>
          <label><input type="checkbox" checked={selected.includes(p.id)} onChange={e=>{setSelected(e.target.checked?[...selected,p.id]:selected.filter(id=>id!==p.id));setNotice('')}}/>
            <strong style={{borderLeft:p.group?'4px solid '+(colors[p.id]||'#72a8ed'):undefined,paddingLeft:p.group?6:0}}>{p.label}</strong><span>{p.group?p.group+' · '+(p.lines[0].kind==='marker'?price(p.lines[0].points[0].price):p.span+' 根'):p.lines.length===1&&p.lines[0].kind==='horizontal'?price(p.lines[0].points[0].price):p.lines[0].kind==='horizontal'?p.lines.map(l=>l.points[0].price).sort((a,b)=>a-b).map(price).join(' – '):p.fibonacci?p.fibonacci.levels.length+' 档':p.lines.length+(p.id==='swing-strokes'?' 笔':' 段')}</span></label>
          <small>{p.group&&new Date(p.lines[0].points[0].time*1000).toLocaleString('zh-CN',{timeZone:chart.symbol.startsWith('US.')?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit'})+' · '}{p.evidence}</small>
          {p.anchors&&<ModelPoints points={p.anchors} symbol={chart.symbol}/>}
          {p.group&&<button type="button" className="pattern-only" onClick={()=>{setSelected([p.id]);setNotice('')}}>只看此项</button>}
          {p.id==='swing-strokes'&&<StrokeDetails lines={p.lines} symbol={chart.symbol}/>}
          {p.fibonacci&&<FibonacciLevels value={p.fibonacci} symbol={chart.symbol} period={chart.period}/>}</li>)}</ul>
        </>}
        {result.lookback&&['changed','unavailable','page_limit'].includes(result.lookback.status)&&
          <p role="alert">{lookbackMessages[result.lookback.status]}</p>}
        <div className="drawing-apply">
          <span>显示周期</span>
          <DrawingPeriods period={chart.period} value={scope} name="新增画线" onChange={v=>{setScope(v);setNotice('')}}/>
        <button className="analysis-run" type="button" disabled={!checked.length||!!notice} onClick={()=>{
          try{onApply({...batchFor(showSignals,checked,scope,result,chart.period,focus,includeTail,comparable&&compare,segments),groupTitle:(archived?'归档 · ':'')+focusButtons[focus]});setError('');setNotice('已添加并自动分组，可在「画线管理」中调整。')}
          catch(e){setError((e as Error).message)}
        }}><Plus size={16} aria-hidden="true"/>{archived?'将所选画线添加到 '+chart.symbol:'添加所选画线'}</button>
        </div>
        {notice&&<p role="status">{notice}</p>}
      </>}
      {error&&<p role="alert">{error}</p>}
      {!result.proposals.length&&<p>{focus==='ai_trend'?'模型未找到有足够依据的趋势线，本次没有添加规则线。':focus==='strokes'?'这段行情还没有能连成一笔的顶底分型。请检查合并后的分型间距。':result.evaluated?'AI 判断本次候选依据不足。':'这段行情没有形成所选结构。'}</p>}
    </section>}
    {result?.structure&&<section className="chan-review structure-panel" aria-label="缠论分析">
      <div className="review-title"><h3>缠论分析</h3>
          {archived?null:localOnly?<p>启用 AI 助手后可解读这组笔。</p>:<button type="button" className="interpret-button"
            disabled={interpreting||!!reading||result.stale||!result.structure.key} onClick={()=>void interpret()}>
            <Sparkles size={15} aria-hidden="true"/>{interpreting?'AI 正在解读…':'AI 解读这组笔'}</button>}
      </div>
      {interpretError&&<p role="alert">{interpretError}</p>}
      {reading&&<section className="analysis-text" aria-label="AI 解读">{reading}</section>}
      {!archived&&result.structure.analysis&&chart.period!=='1m'&&<>
        <div className="chan-controls"><button type="button" aria-pressed={context} onClick={()=>showContext(!context)}>区间套 · 核对次级别</button></div>
        {context&&<ChanContext chart={chart} current={result.structure}/>}
      </>}
      <StructurePanel compact data={result.structure} us={chart.symbol.startsWith('US.')}/>
      {swing&&<StrokeDetails lines={swing.lines} symbol={chart.symbol}/>}
      <details><summary>图例与计算依据</summary>
        <p>金色为参考笔，末笔和收盘跟踪用虚线。MACD 灰底为对照段，粉底为离开段。蓝色为中枢，绿色虚线为震荡范围。背驰标记的虚线圈表示尚缺反向笔。细虚线为回试边界。</p>
        {result.proposals.map(p=><p key={p.id}>{p.label} · {p.evidence}</p>)}
      {result.references?.filter(d=>d.strokes).map(d=><details key={d.period}><summary>{d.period} 参考结构</summary>
        <StructurePanel data={d} us={chart.symbol.startsWith('US.')}/></details>)}
      {result.lookback&&<p>参与计算的已收盘 K 线：{result.lookback.counts.join(' → ')} 根。{lookbackMessages[result.lookback.status]}</p>}

      </details>
    </section>}
  </div>;
}

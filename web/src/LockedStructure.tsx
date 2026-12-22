import {useState} from 'react';
import {modeLabels,selectedLevels,type ChanAnalysis,type ChanMode,type LockedCenter,type LockedLeg} from './chanView';

type Props={analysis:ChanAnalysis;stale:boolean;date:(t:number)=>string};
const price=(v:number)=>Number(v.toPrecision(6));
const relation={first:'起始',higher:'上移',lower:'下移',overlapping:'重叠',expansion:'可能扩张'};

function LockedDetails({analysis:a,stale,date,mode}:Props&{mode:ChanMode}){
 const levels=mode==='confirmed'?[{level:0,centers:a.centers}]:selectedLevels(a,0);
 const old=stale||a.data_quality?.stale;
 const legs=(label:string,items:LockedLeg[])=><details>
  <summary>{label} · {items.length}</summary>
  {items.slice().reverse().map(p=><p key={p.from}>
   {date(p.from)} 至 {date(p.to)}　{price(p.p0)} → {price(p.p1)}
   <br/>确认 K 线 {date(p.known_bar)}
   {p.outside_bar!=null&&<> · 原始影线越界 {date(p.outside_bar)}</>}
  </p>)}
 </details>;
 const zone=(z:LockedCenter)=><p key={z.origin_time}>
  <strong>{relation[z.relation]}　{price(z.low)} – {price(z.high)}</strong>
  <br/>外围 {price(z.dd)} – {price(z.gg)}{z.nine_leg_watch?' · 九段升级观察':''}
  <br/>起点 {date(z.origin_time)}　形成 {date(z.formed_bar)}
  <br/>确认 K 线 {date(z.known_bar)}
  {z.exit&&<><br/>{z.exit.side==='above'?'向上':'向下'}离开 · 回试 {date(z.exit.retest_bar)} · 确认 K 线 {date(z.exit.known_bar)}</>}
 </p>;
 return <>
  <small>{a.engine_version} · {a.data_quality?.count} 根 · 时间为 K 线标签，确认须等该根收盘。</small>
  {old&&<p role="status">行情过期，以下仅保留历史结构。</p>}
  {a.data_quality?.issues?.length>0&&<p>{a.data_quality.issues.join(' · ')}</p>}
  {levels.some(l=>l.centers.length)?levels.map(l=>
   l.centers.length>0&&<details key={l.level} open>
    <summary>{l.level===0?'笔中枢':l.level===1?'L1 线段中枢':'L'+l.level+' 递归中枢'} · {l.centers.length}</summary>
    {zone(l.centers[l.centers.length-1])}
    {l.centers.length>1&&<details><summary>更早中枢</summary>{l.centers.slice(0,-1).reverse().map(zone)}</details>}
   </details>):<p>{mode==='confirmed'?'尚无锁笔中枢。':'暂无线段或更高层级中枢，未用笔中枢代替。'}</p>}
  {legs('确认笔',a.pens)}{legs('确认线段',a.segments)}
  <details><summary>分型与首次识别 · {a.fractals.length}</summary>
   {a.fractals.slice().reverse().map(f=><p key={f.time}>
    {f.top?'顶':'底'}　{price(f.price)} · {date(f.time)}<br/>首次识别 {date(f.first_seen_at)} · 确认 K 线 {date(f.known_bar)}
   </p>)}
  </details>
  <details><summary>笔级背驰 · {a.divergences.length}</summary>
   {a.divergences.slice().reverse().map(d=><p key={d.time}>
    {d.trend?'趋势':'盘整'}{d.side==='top'?'顶':'底'}背驰 · {date(d.time)} · 确认 K 线 {date(d.known_bar)}
    <br/>同向面积 {price(d.base)} → {price(d.area)}　DIF 极值 {price(d.base_dif)} → {price(d.dif)}
    {d.auxiliary&&<>
     <br/>均线差面积（5、10） {price(d.auxiliary.base_sma5_10_area)} → {price(d.auxiliary.sma5_10_area)}
     <br/>两段之间 DIF 回零 {d.auxiliary.dif_zero_bar!=null?date(d.auxiliary.dif_zero_bar):'未观察到'}
    </>}
    <br/>对照 {date(d.from)} 至 {date(d.to)} · 本段始于 {date(d.start)}
   </p>)}
  </details>
  <details><summary>笔级信号记录 · {a.signals.length}</summary>
   {a.signals.slice().reverse().map(p=><p key={p.kind+p.time}>
    <strong>{p.kind} · {p.state==='invalid'?'已失效':p.state==='unverified'?'未核验':old||p.state==='stale'?'历史确认':'已确认'}</strong> · {price(p.price)}
    <br/>极值 {date(p.time)}{p.fractal_first_seen_at!=null&&<> · 分型首见 {date(p.fractal_first_seen_at)}</>}
    <br/>确认 K 线 {date(p.known_bar)} · 失效边界 {price(p.invalidation)}
    {p.invalidated_at!=null&&<> · 失效于 {date(p.invalidated_at)}</>}
    {a.centers[p.center]&&<><br/>依据 · 笔中枢 {price(a.centers[p.center].low)} – {price(a.centers[p.center].high)}</>}
   </p>)}
  </details>
 </>;
}

export default function LockedStructure({children,...props}:Props&{children:React.ReactNode}){
 const [mode,setMode]=useState<ChanMode>('reference');
 return <>
  <div className="chan-controls" role="group" aria-label="查看结构依据">
   {(Object.keys(modeLabels) as ChanMode[]).map(k=><button type="button" key={k} aria-pressed={mode===k}
    onClick={()=>setMode(k)}>{modeLabels[k]}</button>)}
  </div>
  {mode==='reference'?children:<LockedDetails {...props} mode={mode}/>}
 </>;
}

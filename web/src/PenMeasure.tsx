import {useEffect,useImperativeHandle,useMemo,useState,type Ref} from 'react';
import type {ISeriesApi,ISeriesPrimitive,SeriesAttachedParameter,Time,UTCTimestamp} from 'lightweight-charts';
import {macd} from './indicatorMath';
import {choosePen,compareStrength,manualPen,measurePen,type Anchor,type Candle,type Pen,type Strength} from './penComparison';
import './pen-measure.css';

const colors=['#3178da','#b36a10'];
// An indicator series can be rebuilt while a manual measurement stays open.
export function penBands(){
 let spans:Pen[]=[];
 const listeners=new Set<()=>void>();
 return {
  update(value:Pen[]){spans=value;for(const redraw of listeners)redraw()},
  layer():ISeriesPrimitive<Time>{
   let host:SeriesAttachedParameter<Time>|undefined;
   const redraw=()=>host?.requestUpdate();
   return {attached(p){host=p;listeners.add(redraw)},detached(){listeners.delete(redraw);host=undefined},
    paneViews:()=>[{zOrder:()=>'bottom',renderer:()=>({draw(target){
     if(!host||!spans.length)return;
     const scale=host.chart.timeScale();
     target.useMediaCoordinateSpace(({context:c,mediaSize:size})=>{
      c.save();
      spans.forEach((v,i)=>{
       const l=scale.timeToCoordinate(v.from as UTCTimestamp),r=scale.timeToCoordinate(v.to as UTCTimestamp);
       if(l===null||r===null)return;
       const half=scale.options().barSpacing/2;
       c.fillStyle=colors[i]+'26';c.fillRect(l+half,0,r-l,size.height);
       c.fillStyle=colors[i];c.fillRect(l+half,0,1,size.height);c.fillRect(r+half,0,1,size.height);
      });
      c.restore();
     });
    }})}]};
  }
 };
}

function highlights(pens:Pen[],anchor:Anchor|null):ISeriesPrimitive<Time>{
 let host:SeriesAttachedParameter<Time>|undefined;
 return {attached(p){host=p},detached(){host=undefined},paneViews:()=>[{
  zOrder:()=>'top',renderer:()=>({draw(target){
   if(!host)return;
   const {chart,series}=host;
   const x=(time:number)=>chart.timeScale().timeToCoordinate(time as UTCTimestamp);
   target.useMediaCoordinateSpace(({context:c,mediaSize:size})=>{
    c.save();
    function dot(px:number,py:number){
     c.beginPath();c.arc(px,py,4,0,2*Math.PI);c.fill();
    }
    pens.forEach(({from,to,p0,p1},i)=>{
     const l=x(from),r=x(to),t=series.priceToCoordinate(p0),b=series.priceToCoordinate(p1);
     if(l===null||r===null||t===null||b===null)return;
     c.fillStyle=colors[i]+'12';c.fillRect(l,0,r-l,size.height);
     c.strokeStyle=c.fillStyle=colors[i];c.lineWidth=3;
     c.beginPath();c.moveTo(l,t);c.lineTo(r,b);c.stroke();dot(l,t);dot(r,b);
     const cx=(l+r)/2,cy=Math.max(11,Math.min(size.height-11,(t+b)/2-17));
     c.beginPath();c.arc(cx,cy,10,0,Math.PI*2);c.fill();
     c.fillStyle='#fff';c.textAlign='center';c.font='bold 12px system-ui';c.fillText(i?'C':'A',cx,cy+4);
    });
    if(anchor){
     const l=x(anchor.time),t=series.priceToCoordinate(anchor.price);
     if(l!==null&&t!==null){c.fillStyle=colors[pens.length];dot(l,t)}
    }
    c.restore();
   });
  }})
 }]};
}
const fmt=(v:number)=>Number(v.toPrecision(5)).toString();
const ratio=(a:number,c:number)=>a===0?'—':((c/a-1)*100>0?'+':'')+((c/a-1)*100).toFixed(1)+'%';
const slope=(s:Strength)=>s.slope===null?'—':s.slope.toFixed(3)+'%';
function Metrics({a,c}:{a:Strength;c?:Strength}){
 const compare=c&&compareStrength(a,c);
 const prompt=a.sign>0?'新高':'新低';
 const warm=a.warm&&(!c||c.warm);
 return <>
  <table><thead><tr><th>{a.sign>0?'向上':'向下'}笔</th><th>A</th><th>C</th><th>变化</th></tr></thead>
   <tbody>
    <tr><th>终点价</th><td>{fmt(a.p1)}</td><td>{c?fmt(c.p1):'—'}</td><td>{compare?(compare.extreme?'创':'未创')+prompt:'—'}</td></tr>
    <tr><th>K 线数</th><td>{a.count}</td><td>{c?.count??'—'}</td><td>{c?c.count-a.count:'—'}</td></tr>
    {(['area','peak','dif'] as const).map((field,i)=><tr key={field}>
     <th>{['同向柱面积','柱峰值','DIF 极值'][i]}</th>
     <td>{a.warm?fmt(a[field]):'—'}</td><td>{c?.warm?fmt(c[field]):'—'}</td>
     <td>{!warm||!c?'—':field==='dif'?((c.dif-a.dif)*a.sign<0?'减弱':c.dif===a.dif?'持平':'增强'):ratio(a[field],c[field])}</td>
    </tr>)}
    <tr><th>斜率 / 根</th><td>{slope(a)}</td><td>{c?slope(c):'—'}</td><td>{c&&a.slope!==null&&c.slope!==null?ratio(a.slope,c.slope):'—'}</td></tr>
   </tbody>
  </table>
  {!warm?<p>起点前不足 34 根 K 线，请加载更早行情。</p>:!a.area?<p>A 段无同向柱，无法比较力度。</p>:compare&&
   <p><b>{compare.votes} / 3 项减弱</b> · {compare.extreme?'已创':'未创'}{prompt}，需结合中枢判断背驰。</p>}
  <details><summary>计算口径 · MACD 12 / 26 / 9</summary>
   按图中已加载的收盘价计算，不含起点，含终点。上行累加 DIF − DEA 的正值，下行累加负值的绝对值。DIF 上行取最高、下行取最低。斜率为区间涨跌幅除以 K 线数，不计入三项。暂定笔可能变化。</details>
 </>;
}

export type PenPicker={pick:(pen:Pen|null,time:number|null,price:number|null)=>void};
export default function PenMeasure({ref,bars,series,auto,us,close,bands}:{
 ref:Ref<PenPicker>; bands:ReturnType<typeof penBands>;bars:readonly Candle[];series:ISeriesApi<any>;auto:boolean;us:boolean;close:()=>void
}){
 const [manual,setManual]=useState(!auto),[pens,setPens]=useState<Pen[]>([]),[anchor,setAnchor]=useState<Anchor|null>(null);
 const [issue,setIssue]=useState(''),[right,setRight]=useState(false),[collapsed,collapse]=useState(false);
 const stamp=useMemo(()=>new Intl.DateTimeFormat('zh-CN',{timeZone:us?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hourCycle:'h23'}),[us]);
 function reset(){setAnchor(null);setPens([]);setIssue('')}
 const metrics=useMemo(()=>{
  if(!pens.length||!bars.length)return [];
  const lines=macd(bars.map(b=>b.close),12,26,9);
  return pens.map(p=>measurePen(bars,lines,p));
 },[pens,bars]);
 useEffect(()=>{
  const layer=highlights(pens,anchor);
  series.attachPrimitive(layer);
  return ()=>{series.detachPrimitive(layer)};
 },[series,pens,anchor]);
 useEffect(()=>{bands.update(pens);return ()=>bands.update([])},[pens,bands]);
 useImperativeHandle(ref,()=>({pick(pen,time,price){
  setIssue('');
  if(pens.length===2){setIssue('请先撤销 C 段或清空重选');return}
  if(manual||!auto){
   const b=bars.find(v=>v.time===time);
   if(!b||price===null){setIssue('请在已有 K 线上点选');return}
   const point={time:b.time,price:Math.abs(price-b.high)<Math.abs(price-b.low)?b.high:b.low};
   if(!anchor){setAnchor(point);return}
   pen=manualPen(anchor,point);
  }
  if(!pen){collapse(false);setIssue('请点击笔线中部，或切换到手选端点');return}
  const next=choosePen(pens,pen);
  if(typeof next==='string'){collapse(false);setIssue(next);return}
  setPens(next);setAnchor(null);if(next.length===2)collapse(false);
 }}));
 const byHand=manual||!auto;
 return <div role="region" className={'pen-measure'+(right?' dock-right':'')} aria-label="笔力度对比">
  <div className="pen-measure-head"><strong>笔力度对比</strong>
   <button onClick={()=>setRight(!right)}>{right?'移左':'移右'}</button>
   <button onClick={()=>collapse(!collapsed)}>{collapsed?'展开':'收起'}</button>
   <button onClick={close} aria-label="关闭笔力度对比">×</button></div>
  {!collapsed&&<>
   <div className="pen-measure-actions">
    {auto&&<button aria-pressed={!byHand} onClick={()=>setManual(false)} disabled={!!anchor}>点选笔</button>}
    <button aria-pressed={byHand} onClick={()=>setManual(true)}>手选端点</button>
    <button disabled={!pens.length&&!anchor} onClick={()=>{if(anchor)setAnchor(null);else setPens(pens.slice(0,-1));setIssue('')}}>撤销</button>
    <button onClick={reset}>清空</button>
   </div>
   <div role="status">{issue||(pens.length<2?(byHand?'点击 '+(pens.length?'C':'A')+' 段'+(anchor?'终点':'起点')+'，吸附最近的最高或最低价':pens.length?'再点一条同向笔，按时间自动排序':'点击图上第一条缠论笔'):'')}</div>
   {pens.map((v,i)=><div className="pen-measure-range" key={v.from} title={fmt(v.p0)+' → '+fmt(v.p1)}>
    <b>{i?'C':'A'} · {v.source}</b> {stamp.format(v.from*1000)} – {stamp.format(v.to*1000)}
   </div>)}
   {pens.length>0&&(metrics[0]&&(pens.length===1||metrics[1])?<Metrics a={metrics[0]} c={metrics[1]??undefined}/>:<p>区间不完整，请加载更早行情。</p>)}
  </>}
 </div>;
}

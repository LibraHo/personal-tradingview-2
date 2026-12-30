import PenForce from './PenForce';
import {useEffect,useRef} from 'react';
import type {ChanPoint} from './chanOverlay';
import './chanPoint.css';

type Props={points:ChanPoint[];symbol:string;period:string;close:()=>void};
export default function ChanPointDialog({points,symbol,period,close}:Props){
 const ref=useRef<HTMLDialogElement>(null);
 useEffect(()=>{ref.current?.showModal()},[]);
 const us=symbol.startsWith('US.');
 const clock=new Intl.DateTimeFormat('zh-CN',{timeZone:us?'America/New_York':'Asia/Shanghai',
  year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});
 const stamp=(n:number)=>clock.format(n*1000);
 const price=(n:number)=>n.toFixed(2);
 const ratio=(n:number)=>(n*100).toFixed(1)+'%';
 const head=points[0];
 const shared=head.known!=null&&points.every(p=>p.known===head.known);
 return <dialog className="chan-point" aria-label="缠论信号详情" ref={ref}
  onCancel={close} onClick={e=>{e.stopPropagation();if(e.target===ref.current)close()}}
  onPointerDown={e=>e.stopPropagation()} onMouseDown={e=>e.stopPropagation()} onKeyDown={e=>e.stopPropagation()}>
  <article>
   <header><strong>{symbol} · {period}</strong><button type="button" onClick={close} aria-label="关闭信号详情">×</button></header>
   <h3>{head.top?'高点':'低点'} {price(head.price)}</h3>
   <dl>
    <dt>极值 K 线</dt><dd>{stamp(head.time)}</dd>
    {head.firstSeen!=null&&head.firstSeen!==head.fractal&&<><dt>分型首见</dt><dd>{stamp(head.firstSeen)}</dd></>}
    <dt>{head.top?'顶':'底'}分型成立</dt><dd>{head.fractal!=null?stamp(head.fractal):head.preview?'尚未成立':'无匹配的新笔分型'}</dd>
    {shared&&<><dt>信号确认</dt><dd>{stamp(head.known!)}</dd></>}
    {head.penKnown!=null&&head.penKnown!==head.known&&<><dt>新笔锁定</dt><dd>{stamp(head.penKnown)}</dd></>}
   </dl>
   {head.leg?.force&&<section><strong>已锁定笔 · 同向比较</strong><PenForce pen={head.leg} date={stamp}/>
    <p>力度减弱不能单独确认结构背驰或大级别反转。</p></section>}
   {points.map((p,i)=>{
    const m=p.penDiv??p.preview?.metrics??p.swing?.metrics;
    const second=p.name.startsWith('二'),similar=p.name.startsWith('类二');
    return <section key={i}>
     <strong>{p.name.startsWith('趋')?'趋势'+p.name.slice(1)+'驰':p.name.startsWith('盘')?'盘整'+p.name.slice(1)+'驰':p.name}</strong><small>{p.source} · {p.status==='锁笔'?'已确认':p.status==='预警'?'预警 · 未确认':p.status}</small>
     <dl>
      {p.spacing&&<>
       <dt>锁定笔</dt><dd>{price(p.spacing.p0)} → {price(p.spacing.p1)}</dd>
       <dt>笔起点</dt><dd>{stamp(p.spacing.from)}</dd>
       {p.spacing.inside!=null&&<><dt>两极值之间</dt><dd>{p.spacing.inside} 根原始 K 线，至少需 3 根</dd></>}
       {p.spacing.shared!=null&&<><dt>包含处理后</dt><dd>{p.spacing.shared?'顶底分型共用 K 线':'顶底分型未共用 K 线'}</dd></>}
      </>}
      {(second||similar)&&p.parentTime!=null&&<><dt>对应{similar?'二':'一'}类点</dt><dd>{stamp(p.parentTime)}</dd></>}
      {p.swing&&<><dt>候选可见</dt><dd>{stamp(p.swing.observed_at)}</dd></>}
      {p.opposite!=null&&<><dt>反向笔端点</dt><dd>{stamp(p.opposite)}</dd></>}
      {!shared&&!p.endpoint&&<><dt>信号确认</dt><dd>{p.known!=null?stamp(p.known):p.swing||p.preview?'未确认':'参考信号无锁笔确认时间'}</dd></>}
      {p.invalidAt!=null&&<><dt>失效时间</dt><dd>{stamp(p.invalidAt)}</dd></>}
      {p.preview&&<><dt>观察截至</dt><dd>{stamp(p.preview.as_of)}</dd></>}
      {p.boundary!=null&&(p.boundary!==p.price||p.source==='锁定笔')&&<><dt>{p.name.includes('三买')?'中枢上沿':p.name.includes('三卖')?'中枢下沿':similar?'二类点极值':second?'前极值':p.source==='锁定笔'?'失效边界':'参考边界'}</dt><dd>{price(p.boundary)}</dd></>}
      {p.ratio!=null&&<><dt>{p.trend?'趋势':'盘整'} · 柱面积比</dt><dd>{ratio(p.ratio)}</dd></>}
      {p.penDiv&&<>
       <dt>前笔{p.top?'高':'低'}点</dt><dd>{price(p.penDiv.prior_price)} · {stamp(p.penDiv.to)}</dd>
       <dt>前笔起点</dt><dd>{stamp(p.penDiv.from)}</dd>
       <dt>本笔起点</dt><dd>{stamp(p.penDiv.start)}</dd>
      </>}
      {m&&<><dt>{p.swing&&second?'一类点动能减弱':'动能减弱'}</dt><dd>{m.votes} / 3 项</dd>
       <dt>柱面积比</dt><dd>{ratio(m.area_ratio)}</dd><dt>柱峰值比</dt><dd>{ratio(m.peak_ratio)}</dd>
       <dt>DIF 前段 → 本段</dt><dd>{price(m.base_dif)} → {price(m.dif)}</dd></>}
     </dl>
     {p.spacing&&<p>成笔要求两端分型不共用合并后的 K 线，且两极值之间至少有 3 根原始 K 线。这里保留分型，不另画一笔。</p>}
     {p.penDiv&&<p>相邻同向笔比较，价格创{p.top?'新高':'新低'}，MACD 动能减弱。{p.penDiv.pending?'末笔可能延伸，提示可撤销。':''}仅作观察，不触发监控。</p>}
     {p.swing&&<p>{second?'一类候选后的首次回试没有突破前极值。':'相邻中枢核心同向移动，价格创新极值，同向笔动能减弱。'}仅作观察，不触发监控。</p>}
     {p.preview&&<p>{p.preview.reason}，预警可能撤销。</p>}
    </section>
   })}
   <footer>{us?'纽约':'上海'}时间 · 按 K 线标签显示，须等对应 K 线收盘后才可知。分型采用新笔口径。</footer>
  </article>
 </dialog>
}

import type {LockedLeg} from './chanView';
const fmt=(v:number)=>Number(v.toPrecision(5));
export default function PenForce({pen,date}:{pen:LockedLeg;date:(t:number)=>string}){
 const f=pen.force;
 if(!f)return null;
 const z=f.zone,p=f.prior;
 return <span>
   <br/><strong>{pen.p1<pen.p0?'空头':'多头'}力度 · {f.votes==null?(!f.warm?'MACD 预热中':p?'前段无同向柱':'缺少可比笔'):f.votes+' / 3 项减弱'}</strong>
   {p&&<><br/>前同向笔 {date(p.from)} 至 {date(p.to)} · 端点 {fmt(p.price)}</>}
   <br/>同向柱面积 {p&&fmt(p.area)+' → '}{fmt(f.area)}　峰值 {p&&fmt(p.peak)+' → '}{fmt(f.peak)}
   <br/>DIF 极值 {p&&fmt(p.dif)+' → '}{fmt(f.dif)}
   <br/>{z?<>锁笔时最近中枢 {fmt(z.low)} – {fmt(z.high)} · {z.gap>0?'笔区间距边界 '+fmt(z.gap):'笔区间与中枢相交'}
    {z.reclaim!==undefined&&<><br/>{pen.p1<pen.p0?'跌破下沿':'突破上沿'} · {z.reclaim==null?'锁笔时收盘仍未越回边界':'首次收盘越回边界 '+date(z.reclaim)+(z.held_at_lock?' · 锁笔收盘已收回':' · 锁笔收盘再次越界')}</>}</>:'锁笔时暂无已确认中枢'}
 </span>;
}

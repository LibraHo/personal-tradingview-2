import LockedStructure from './LockedStructure';
import {useState} from 'react';
import {workspaceView} from './workspaceModel';
type PointFact={
  method?:'minute_retest'|'early';previous_extreme?:number;second_time?:number;first_time?:number;compared_from?:number;index:number;kind:string;area_ratio?:number;boundary?:number;source_start?:number;source_end?:number;departure?:number;
  state?:'candidate'|'pending'|'invalid'|'stale'|'unverified';invalidation?:number;invalid_at?:number;opposite_time?:number;
  basis?:{start:number;end:number;low:number;high:number};exit_price?:number;
};
type Comparison={side:'top'|'bottom';trend:boolean;from:number;to:number;base:number;threshold:number;edge:number};
type Divergence={
  history:(Comparison&{index:number;state:'candidate'|'pending'|'invalid'|'stale';start:number;pivot:number;prior:number;price:number;area:number;ratio:number;invalid_at:number|null;opposite:number|null})[];
  watch:(Comparison&{state:'forming'|'strong'|'next'|'watch';area:number|null;start:number|null;extreme:number|null;crossed:boolean})[];
};
function DivergenceReview({facts,date,stale}:{facts:Divergence;date:(t:number)=>string;stale:boolean}){
  const states={candidate:'已有反向笔',pending:'等待反向笔',invalid:'已失效',stale:'行情过期'};
  const name=(v:Comparison)=>(v.trend?'趋势':'盘整')+(v.side==='top'?'顶背驰':'底背驰');
  const area=(n:number)=>Number(n.toPrecision(5));
  const recent=facts.history.filter(v=>v.state==='candidate'||v.state==='pending');
  const other=facts.history.filter(v=>v.state==='invalid'||v.state==='stale');
  function entry(v:Divergence['history'][number]){
    return <div className="chan-observation" key={v.pivot}>
      <strong>{name(v)}候选 · {states[v.state]}</strong>　{date(v.pivot)}　
      {price(v.prior)} → {price(v.price)}
      <div>同向柱面积 {area(v.base)} → {area(v.area)}，缩小 {((1-v.ratio)*100).toFixed(1)}%</div>
      <small>对照 {date(v.from)} – {date(v.to)}<br/>本段 {date(v.start)} – {date(v.pivot)}</small>
      {v.invalid_at?<div>{date(v.invalid_at)} 再创新极值，原判断失效。</div>:
        <div>{v.opposite?'反向笔端点 '+date(v.opposite)+'。':''}后续{v.side==='top'?'高于':'低于'} {price(v.price)} 时重新评估。</div>}
    </div>
  }
  return <section className="chan-divergence">
    <h3>背驰识别 · 笔级参考</h3>
    {!recent.length&&<div>{stale?'行情过期，暂停识别与推演。':'当前没有可复核的背驰候选。'}</div>}
    {recent.slice(-2).reverse().map(entry)}
    {!!(other.length+Math.max(0,recent.length-2))&&<details><summary>更早记录与失效依据</summary>
      {recent.slice(0,-2).reverse().map(entry)}{other.slice().reverse().map(entry)}</details>}
    {!stale&&<><h3>下一段怎样才可能背驰</h3>
      {!facts.watch.length&&<div>尚无足够的中枢或同向动能样本，等待可比较的走势。</div>}
      {facts.watch.map(w=>{
        const top=w.side==='top';
        return <div className="chan-observation" key={w.side}>
          <strong>{name(w)} · {{forming:'形成中',strong:'力度未减弱',next:'下段推演',watch:'观察中'}[w.state]}</strong>
          {w.state==='strong'?<div>同向面积已达到或超过 {area(w.base)}，本段不符合力度减弱条件。</div>:<div>{w.state==='next'?'若后续形成新的同向笔，':w.crossed?'本段已':'需要'}{top?'突破':'跌破'} <b>{price(w.threshold)}</b>，
            {w.crossed?'仍需':'且'}{top?'正':'负'}柱累计面积大于零且小于 <b>{area(w.base)}</b>，
            再出现{top?'向下':'向上'}反向笔，才列为候选。</div>}
          {w.start!=null&&<div>自 {date(w.start)} 起，{top?'最高':'最低'} {price(w.extreme!)}，同向面积 {w.area==null?'尚未出现':area(w.area)}。</div>}
          <small>对照 {date(w.from)} – {date(w.to)}。{w.state==='strong'?'需等新一段。':'面积达到对照值或中枢改变时重新评估。'}</small>
        </div>
      })}
    </>}
    <small>MACD（12、26、9）只计算同向柱的绝对面积。两中枢同向迁移且方向匹配时对比进入笔与离开笔，其余对比平台内相邻同向笔。结果可能修订，不能单凭背驰判断反转。</small>
  </section>;
}

export type Evidence={
  analysis?:import('./chanView').ChanAnalysis;
  inclusion?:{groups:[number,number,number,number,(-1|0|1)?][];turns:[number,number,boolean,boolean][]};
  trend?:string;six?:boolean;chan_policy?:string;
  segments?:{start:number;end:number;confirmed:number|null;reason:string;up:boolean}[];
  pen_divergences?:import('./chanView').PenDivergence[];
  divergence?:Divergence;
  key?:string;as_of:number;close:number;stale:boolean;period:string;
  strokes:[number,number][];tail?:[number,number][];tail_bars?:number;
  platforms:{relation?:"first"|"overlapping"|"expansion"|"higher"|"lower";extensions?:number;start:number;end:number;low:number;high:number;entry_start?:number|null;formed_bar?:number;band_start?:number;origin_time?:number;clipped?:boolean;range_low?:number;range_high?:number}[];
  retests?:{side:'B2'|'S2';time:number;price:number;prior:number;prior_time:number}[];
  candidates:PointFact[];observations?:PointFact[];
  volume:{state:string;multiple?:number;time:number}[];
  last_range?:[number,number];
  paths?:{name:string;trigger:string;invalid:string}[];
};

export const pointLabel=(kind:string)=>kind.startsWith('类二')?(kind.endsWith('买')?'B2S':'S2S'):(kind.endsWith('买')?'B':'S')+('一二三'.indexOf(kind[0])+1);
const colors=['#e66b65','#c49b38','#29ab8b'];
const price=(n:number)=>Number(n.toPrecision(6));

function Scenarios({data:d}:{data:Evidence}){
  const [direction,setDirection]=useState<boolean>();
  const z=d.platforms.at(-1);
  if(!z||d.stale||!d.paths?.length||z.high<=z.low)return null;
  const up=direction??(d.close<=(z.high+z.low)/2);
  type Choice={first:string;routes:[string,string][]};
  const scene=workspaceView<{top:number;height:number;history:string;close:number;wick:number[];choices:Choice[];routes:{path:string;label:number;dash:string;end:number}[]}|null>('market_v2',
    {op:'scenarios',low:z.low,high:z.high,close:d.close,up,range:d.last_range,tail:d.tail?.slice(1,-1).map(p=>p[1]),prices:d.strokes.slice(z.start).map(p=>p[1])});
  if(!scene)return null;
  // Draw shared legs once, so overlapping dashes don't suggest priority.
  const coords=scene.routes.map(r=>r.path.slice(1).split(' L'));
  const shared=coords.map(line=>line.findIndex((v,j)=>!coords.some(other=>other!==line&&other[j]===v&&other[j-1]===line[j-1])));
  const paths=scene.choices[up?0:1].routes;
  const inside=d.close>=z.low&&d.close<=z.high;
  const [low,high]=d.last_range??[d.close,d.close];
  const location=!inside?(d.close>z.high?'收于中枢上方':'收于中枢下方'):
    low<z.low&&high>z.high?'上下沿均触及，收回中枢':low<z.low?'下探下沿后收回':high>z.high?'上穿上沿后收回':'收于中枢内';
  const watches=d.divergence?.watch??[];
  const watch=watches.find(w=>w.state==='forming'&&w.side===(low<z.low?'bottom':high>z.high?'top':up?'top':'bottom'))
    ??watches.find(w=>w.side===(up?'top':'bottom'));
  return <figure style={{margin:'12px 0'}}>
    <div><strong>{location}</strong>　中枢 {price(z.low)} – {price(z.high)}</div>
    <div role="group" aria-label="选择第一段走势" style={{display:'flex',gap:6,margin:'10px 0'}}>
     {scene.choices.map(({first},i)=><button type="button" key={first} aria-pressed={up===(i===0)}
      style={{flex:1,padding:'6px 0',background:up===(i===0)?'#205eb1':undefined,color:up===(i===0)?'white':undefined}}
      onClick={()=>setDirection(i===0)}>{first}</button>)}
    </div>
    <svg role="img" aria-label="历史参考笔与三条条件走势" viewBox="0 0 520 186" width="100%">
      <rect x="10" y={scene.top} width="416" height={scene.height} fill="#479deb" opacity=".16"/>
      <path d={scene.history} fill="none" stroke="currentColor" strokeWidth="2"/>
      <path d="M192 6V161" stroke="currentColor" opacity=".45" strokeDasharray="2 3"/>
      <line x1="192" x2="192" y1={scene.wick[0]} y2={scene.wick[1]} stroke="currentColor" strokeWidth="2"><title>{'末根最低 '+price(low)+' · 最高 '+price(high)}</title></line>
      <path d={'M'+coords[1].slice(0,shared[1]).join(' L')} stroke="currentColor" opacity=".7" fill="none" strokeWidth="2" strokeDasharray="5 3"/>
      {scene.routes.map((route,i)=><g key={i}>
        <path d={'M'+coords[i].slice(shared[i]-1).join(' L')} stroke={colors[i]} fill="none" strokeWidth="2.5" strokeDasharray={route.dash}/>
        <line x1="423" x2="439" y1={route.end} y2={route.label-4} stroke={colors[i]} opacity=".6"/>
        <text x="444" y={route.label} fontSize="13" fill="currentColor">{paths[i][0]}</text>
      </g>)}
      <circle cx="192" cy={scene.close} r="3" fill="currentColor"/>
      <g fontSize="12" fill="currentColor"><text x="10" y="180">历史走势</text><text x="192" y="180" textAnchor="middle">收盘 {price(d.close)}</text><text x="510" y="180" textAnchor="end">条件路径</text></g>
    </svg>
    {paths.map(([name,detail],i)=><div key={name} style={{marginTop:5}}><b style={{color:colors[i]}}>{name}</b>　{detail}</div>)}
    {watch&&<div style={{marginTop:8}}><b>{watch.trend?'趋势':'盘整'}{watch.side==='top'?'顶':'底'}背驰</b>　{watch.state==='forming'?'同向柱面积暂为参照段的 '+Math.round(100*(watch.area??0)/watch.base)+'%，待反向笔，不预设反转。':watch.state==='strong'?'同向力度未减弱。':'待价格创新'+(watch.side==='top'?'高':'低')+'且同向柱面积缩小，再看反向笔。'}</div>}
    <figcaption style={{marginTop:6}}>蓝带为中枢。虚线只示意先后关系，不代表概率或目标价。B3、S3 须另核次级别。</figcaption>
  </figure>;
}

export default function StructurePanel({data:d,us,compact=false}:{data:Evidence;us:boolean;compact?:boolean}){
  const date=(time:number)=>new Date(time*1000).toLocaleString('zh-CN',{
    timeZone:us?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',
    hour:'2-digit',minute:'2-digit',hour12:false});
  const zone=d.platforms.at(-1);
  const range=(z:Evidence['platforms'][number])=>{
    const prices=d.strokes.slice(z.start,z.end+1).map(p=>p[1]);
    return [z.range_low??Math.min(...prices),z.range_high??Math.max(...prices)];
  };
  function basis(p:PointFact){
    return p.basis&&<div>依据　{date(p.basis.start)} 至 {date(p.basis.end)} 重叠区 {price(p.basis.low)} – {price(p.basis.high)}
      {p.exit_price!=null?'，离开至 '+price(p.exit_price):''}</div>
  }
  const relation={first:'首个参考中枢',overlapping:'两段核心区重合，按同一震荡区域观察',expansion:'核心区分离，外围波动重叠，可能扩展成更大级别中枢',higher:'两个独立参考中枢，后一个上移',lower:'两个独立参考中枢，后一个下移'};
  const pending=d.observations?.filter(p=>p.state==='pending')??[];
  const latest=[...d.candidates,...pending].sort((a,b)=>b.index-a.index)[0];
  const trend=!zone?'中枢未形成':zone.relation==='higher'?'中枢上移':zone.relation==='lower'?'中枢下移':zone.relation==='expansion'?'可能扩张':'盘整参考';
  const overview=<>
    <strong>缠论结构 · {d.period}　{date(d.as_of)}　收盘 {price(d.close)}</strong>
    {!!d.tail_bars&&<p>最后参考端点 {date(d.strokes[d.strokes.length-1][0])}，之后 {d.tail_bars} 根已收盘 K 线以虚线跟踪至 {date(d.as_of)}。后续走势尚未与前笔衔接，不计入中枢或买卖点。</p>}
    {d.stale&&<p>缓存过期，暂停情景推演。</p>}
    {zone&&<p>参考中枢取连续三笔的重叠部分，震荡范围取整个平台的最高和最低点。两者来自同一组笔，不能重复计作信号。这里用笔近似次级别走势，尚未递归确认。</p>}
    {zone?.relation&&<p><strong>{relation[zone.relation]}</strong> · 三笔确定核心区后，另有 {zone.extensions??0} 笔与它相交。{zone.clipped?'起点早于当前展示范围。':''}</p>}
    {zone&&<div className="structure-summary">
      <div>平台震荡区间<strong>{range(zone).map(price).join(' – ')}</strong></div>
      <div>参考中枢 · 三笔重叠<strong>{price(zone.low)} – {price(zone.high)}</strong></div>
      <div>收盘位置<strong>{d.close>zone.high?'中枢上方':d.close<zone.low?'中枢下方':'中枢内'}</strong></div>
    </div>}
    {zone?<>
      <details><summary>平台明细 · 共 {d.platforms.length} 个</summary>
      {d.platforms.map((z,i)=><p key={i}>平台 {i+1}　{z.relation&&relation[z.relation]}　{date(z.band_start??z.origin_time??d.strokes[z.start][0])} – {date(d.strokes[z.end][0])}<br/>
        {z.entry_start!=null&&<>进入笔触及 {date(z.entry_start)}<br/></>}
        {z.origin_time!=null&&z.formed_bar!=null&&<>三笔起点 {date(z.origin_time)} · 第三笔终点 {date(z.formed_bar)}<br/></>}
        震荡区间 {range(z).map(price).join(' – ')}　中枢 {price(z.low)} – {price(z.high)}</p>)}</details></>:
      <p>已识别 {Math.max(0,d.strokes.length-1)} 笔，尚未形成三笔重叠的参考中枢，暂无平台推演。</p>}
  </>;
  const divergence=d.divergence&&<DivergenceReview facts={d.divergence} date={date} stale={d.stale}/>;
  const points=<>
    {!compact&&<h3>买卖点候选 · {d.candidates.length} 个</h3>}
    {!d.candidates.length&&!pending.length&&<p>{d.stale?'行情过期':'暂无有效信号'}</p>}
    {[...d.candidates,...pending].sort((a,b)=>b.index-a.index).map(p=>
      <details key={p.index+p.kind}>
        <summary><b>{pointLabel(p.kind)}</b> · {p.state==='pending'?'待确认':'候选'}　{date(d.strokes[p.index][0])}</summary>
        {basis(p)}
        {p.previous_extreme!=null&&<div>创新极值，同向 MACD 面积缩小。</div>}
        {p.first_time&&<div>首次回试守住一类点 · 本周期笔级近似，未复核次级别。</div>}
        {p.second_time&&<div>类二 · 再越过前一波极值后，首次回试守住二类点。</div>}
        {p.method==='early'?<div>早期回试 · 尚未通过次级别复核</div>:p.method==='minute_retest'?<div>1 分钟笔级复核{p.state==='pending'?' · 结构未完整':' · 转折回试'}</div>:p.state==='pending'&&<div>等待反向笔。</div>}
        {p.invalidation!=null&&<div>失效参考 {price(p.invalidation)}</div>}
      </details>)}
    <details><summary>判定依据与历史状态</summary>
      <p>一类看趋势背驰，二类看转折后的回试，5 分钟图仅对部分额外回试做 1 分钟复核，三类看离开后首次回试是否触及中枢。候选仍可能修订。</p>
      {d.retests?.map(r=><div key={r.time}>{r.side} · 回试依据不足</div>)}
      {d.observations?.filter(p=>p.state!=='pending').map(p=><div key={p.kind+p.index}>
        {pointLabel(p.kind)} · {p.state==='invalid'?'已失效':p.state==='stale'?'行情过期':'依据不足'}　{date(p.invalid_at??d.strokes[p.index][0])}
      </div>)}
    </details>
  </>;
  const scenarios=<>
    {!d.stale&&!!d.paths?.length&&<><h3>可能走势 · 条件推演</h3><Scenarios data={d}/></>}
    <div>量价变化　{d.volume.map(v=>v.state+(v.multiple===undefined?'':' '+v.multiple+'×')).join(' → ')}</div>
    <small>时间标在历史拐点，须等后续反向笔才列为候选。笔级近似，不代表确认交易信号。倍数按同类交易时段前 5–20 根成交量中位数计算。</small>
  </>;
  const reference=compact?<>
    <div className="structure-brief">
      <span>{d.period} · {d.trend??trend}</span>
      {zone&&<span>{d.close>zone.high?'中枢上方':d.close<zone.low?'中枢下方':'中枢内'}</span>}
      <span>{d.stale?'行情过期':latest?pointLabel(latest.kind)+(latest.state==='pending'?' 待确认':' 候选')+' · '+date(d.strokes[latest.index][0]):'暂无有效信号'}</span>
    </div>
    <details><summary>中枢与震荡区间</summary>{overview}</details>
    {divergence&&<details><summary>背驰与潜在背驰</summary>{divergence}</details>}
    <details><summary>买卖点 · {d.candidates.length} 个候选 · {pending.length} 个待确认</summary>{points}</details>
    <details><summary>走势推演与量价变化</summary>{scenarios}</details>
  </>:<>{overview}{divergence}{points}{scenarios}</>;
  const clock=new Intl.DateTimeFormat('zh-CN',{timeZone:us?'America/New_York':'Asia/Shanghai',
   year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});
  const body=d.analysis?<LockedStructure analysis={d.analysis} stale={d.stale} date={t=>clock.format(t*1000)}>
   {reference}
  </LockedStructure>:reference;
  return compact?body:<section className="structure-panel">{body}</section>;
}

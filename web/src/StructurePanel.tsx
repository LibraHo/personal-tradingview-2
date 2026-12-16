import {workspaceView} from './workspaceModel';
type PointFact={
  previous_extreme?:number;first_time?:number;compared_from?:number;index:number;kind:string;area_ratio?:number;boundary?:number;source_start?:number;source_end?:number;departure?:number;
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
  divergence?:Divergence;
  key?:string;as_of:number;close:number;stale:boolean;period:string;
  strokes:[number,number][];tail?:[number,number][];tail_bars?:number;
  platforms:{relation?:"first"|"overlapping"|"expansion"|"higher"|"lower";extensions?:number;start:number;end:number;low:number;high:number;origin_time?:number;clipped?:boolean;range_low?:number;range_high?:number}[];
  retests?:{side:'B2'|'S2';time:number;price:number;prior:number;prior_time:number}[];
  candidates:PointFact[];observations?:PointFact[];
  volume:{state:string;multiple?:number;time:number}[];
  paths?:{name:string;trigger:string;invalid:string}[];
};

export const pointLabel=(kind:string)=>(kind.endsWith('买')?'B':'S')+('一二三'.indexOf(kind[0])+1);
const colors=['#e66b65','#c49b38','#29ab8b'];
const price=(n:number)=>Number(n.toPrecision(6));

function Scenarios({data:d}:{data:Evidence}){
  const z=d.platforms.at(-1);
  if(!z||d.stale||d.paths?.length!==3||z.high<=z.low)return null;
  const scene=workspaceView<{top:number;height:number;history:string;close:number;routes:{path:string;label:number;dash:string}[]}|null>('market_v2',
    {op:'scenarios',low:z.low,high:z.high,close:d.close,stale:d.stale,prices:d.strokes.slice(z.start).map(p=>p[1])});
  if(!scene)return null;
  return <figure style={{margin:'12px 0'}}>
    <svg role="img" aria-label="历史参考笔与三条条件走势" viewBox="0 0 520 178" width="100%">
      <rect x="12" y={scene.top} width="425" height={scene.height} fill="#479deb" opacity=".16"/>
      <path d={scene.history} fill="none" stroke="currentColor" strokeWidth="2"/>
      <path d="M224 6V155" stroke="currentColor" opacity=".45" strokeDasharray="2 3"/>
      <circle cx="224" cy={scene.close} r="3" fill="currentColor"/>
      {scene.routes.map((route,i)=><g key={i}>
        <path d={route.path} stroke={colors[i]} fill="none" strokeWidth="2.5" strokeDasharray={route.dash}/>
        <text x="445" y={route.label} fontSize="13" fill="currentColor">{d.paths?.[i].name}</text>
      </g>)}
      <g fontSize="12" fill="currentColor"><text x="12" y="173">历史参考笔</text><text x="224" y="173" textAnchor="middle">收盘 {price(d.close)}</text><text x="510" y="173" textAnchor="end">条件路径</text></g>
    </svg>
    <figcaption>蓝带为参考中枢。虚线仅表示触发顺序和方向，横向间距不代表时间，端点不代表目标价。</figcaption>
  </figure>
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
      {d.platforms.map((z,i)=><p key={i}>平台 {i+1}　{z.relation&&relation[z.relation]}　{date(z.origin_time??d.strokes[z.start][0])} – {date(d.strokes[z.end][0])}<br/>
        震荡区间 {range(z).map(price).join(' – ')}　中枢 {price(z.low)} – {price(z.high)}</p>)}</details></>:
      <p>已识别 {Math.max(0,d.strokes.length-1)} 笔，尚未形成三笔重叠的参考中枢，暂无平台推演。</p>}
  </>;
  const divergence=d.divergence&&<DivergenceReview facts={d.divergence} date={date} stale={d.stale}/>;
  const points=<>
    {!compact&&<h3>买卖点候选 · {d.candidates.length} 个</h3>}
    <p>以下为历史结构复核，反向笔形成后才能观察到，仍可能修订。不可按拐点价格假设成交。</p>
    <small>B1 / S1　两中枢同向分离，离开笔创新极值且同向 MACD 面积小于进入笔。盘整背驰单列。<br/>B2 / S2　一类点之后首次回试守住极值。<br/>B3 / S3　离开中枢后首次回试未触及边界。</small>
    {d.candidates.map(({index:i,kind,area_ratio,boundary,source_start,source_end,departure},k)=><div key={k}>
      {basis(d.candidates[k])}
      {d.candidates[k].previous_extreme!=null&&<div>同向笔越过前极值 {price(d.candidates[k].previous_extreme!)}，MACD 同向面积缩小。</div>}
      {d.candidates[k].first_time&&<div>一类候选后首次反向回试，未越过 {date(d.candidates[k].first_time!)} 的极值。</div>}
      <b>{pointLabel(kind)}</b>　{kind}候选 · 拐点　{date(d.strokes[i][0])}　{price(d.strokes[i][1])}
      <div>评估截至 {date(d.as_of)}　失效参考 {d.candidates[k].invalidation??'—'}</div>
      {area_ratio!==undefined?'　同向 MACD 面积比 '+area_ratio:boundary!=null?'　当时边界 '+price(boundary):''}
      {departure!=null&&source_start!=null&&source_end!=null&&<div>
        {date(d.strokes[source_start][0])} 至 {date(d.strokes[source_end][0])} 三笔重叠后，
        {kind==='三买'?'向上离开至':'向下离开至'} {price(d.strokes[departure][1])}，
        {kind==='三买'?'首次回踩仍高于当时上沿':'首次反抽仍低于当时下沿'}。</div>}</div>)}
    {!d.candidates.length&&<p>暂无有效候选。{!zone?'尚缺三笔重叠。':d.stale?'行情过期，等待更新。':d.observations?.some(p=>p.state==='pending')?'等待反向笔形成。':'一类需前后中枢和同向动能减弱，二类需一类后的首次回试，三类需离开后首次回试不触及中枢。'}</p>}
    {d.observations?.map(p=><div key={p.kind+p.index} className="chan-observation">
      <strong>{{pending:'待确认',invalid:'已失效',unverified:'依据不足',stale:'行情过期',candidate:'候选'}[p.state??'unverified']} · {p.kind}</strong>
      <div>{date(d.strokes[p.index][0])}　拐点 {price(d.strokes[p.index][1])}</div>
      {basis(p)}
      {p.state==='pending'&&<div>末笔仍可能延伸，需等待反向笔。{p.invalidation!=null&&'触及 '+price(p.invalidation)+' 则失效。'}</div>}
      {p.state==='invalid'&&p.invalid_at&&p.invalidation!=null&&<div>{date(p.invalid_at)} 已触及或越过 {price(p.invalidation)}，不再标注。</div>}
    </div>)}
    {d.retests?.map(r=><div key={r.time} className="chan-observation">
      <strong>{date(r.time)} · 为何没有 {r.side}？</strong>
      <div>{r.side==='B2'?'回调低点抬高':'反弹高点降低'}，{price(r.prior)} → {price(r.price)}。
        {date(r.prior_time)} 的前{r.side==='B2'?'低未识别为 B1':'高未识别为 S1'}，仅凭这次回试不能判为{r.side==='B2'?'二买':'二卖'}。</div>
    </div>)}
    {!d.candidates.length&&!d.observations?.length&&<div>最近各笔未检出候选。一类需两个独立中枢同向迁移后创新极值且 MACD 面积缩小，二类需首次回试守住一类极值，三类需离开后首次回试不进入原中枢。</div>}
  </>;
  const scenarios=<>
    {!d.stale&&!!d.paths?.length&&<><h3>可能走势 · 条件推演</h3><Scenarios data={d}/></>}
    {!d.stale&&d.paths?.map((p,i)=><div key={p.name}><b style={{color:colors[i]}}>{p.name}</b>　{p.trigger}，{p.invalid}时失效</div>)}
    <div>量价变化　{d.volume.map(v=>v.state+(v.multiple===undefined?'':' '+v.multiple+'×')).join(' → ')}</div>
    <small>时间标在历史拐点，须等后续反向笔才列为候选。笔级近似，不代表确认交易信号。倍数按同类交易时段前 5–20 根成交量中位数计算。</small>
  </>;
  if(compact)return <>
    <div className="structure-brief">
      <span>{d.period} · {trend}</span>
      {zone&&<span>{d.close>zone.high?'中枢上方':d.close<zone.low?'中枢下方':'中枢内'} · {price(zone.low)} – {price(zone.high)}</span>}
      <span>{d.stale?'行情过期':latest?pointLabel(latest.kind)+(latest.state==='pending'?' 待确认':' 候选')+' · '+date(d.strokes[latest.index][0]):'暂无有效信号'}</span>
    </div>
    <details><summary>中枢与震荡区间</summary>{overview}</details>
    {divergence&&<details><summary>背驰与潜在背驰</summary>{divergence}</details>}
    <details><summary>买卖点 · {d.candidates.length} 个候选 · {pending.length} 个待确认</summary>{points}</details>
    <details><summary>走势推演与量价变化</summary>{scenarios}</details>
  </>;
  return <section className="structure-panel">{overview}{divergence}{points}{scenarios}</section>
}

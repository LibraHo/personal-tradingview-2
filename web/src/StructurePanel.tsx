type PointFact={
  index:number;kind:string;area_ratio?:number;boundary?:number;source_start?:number;source_end?:number;departure?:number;
  state?:'candidate'|'pending'|'invalid'|'stale'|'unverified';invalidation?:number;invalid_at?:number;opposite_time?:number;
  basis?:{start:number;end:number;low:number;high:number};exit_price?:number;
};
export type Evidence={
  key?:string;as_of:number;close:number;stale:boolean;period:string;
  strokes:[number,number][];
  platforms:{start:number;end:number;low:number;high:number;range_low?:number;range_high?:number}[];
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
  const past=d.strokes.slice(z.start).map(p=>p[1]).concat(d.close);
  const w=z.high-z.low,mid=(z.high+z.low)/2;
  const routes=[
    [Math.max(d.close,z.high)+w*.38,z.high+w*.08,z.high+w*.75],
    [mid-w*.25,mid+w*.28,mid],
    [Math.min(d.close,z.low)-w*.38,z.low-w*.08,z.low-w*.75],
  ];
  const values=past.concat(routes.flat());
  const min=Math.min(...values),max=Math.max(...values);
  const y=(v:number)=>18+134*(max-v)/(max-min);
  return <figure style={{margin:'12px 0'}}>
    <svg role="img" aria-label="历史参考笔与三条条件走势" viewBox="0 0 520 178" width="100%">
      <rect x="12" y={y(z.high)} width="425" height={y(z.low)-y(z.high)} fill="#479deb" opacity=".16"/>
      <path d={past.map((v,i)=>(i?'L':'M')+(12+212*i/(past.length-1))+' '+y(v)).join(' ')} fill="none" stroke="currentColor" strokeWidth="2"/>
      <path d="M224 6V155" stroke="currentColor" opacity=".45" strokeDasharray="2 3"/>
      <circle cx="224" cy={y(d.close)} r="3" fill="currentColor"/>
      {routes.map((points,i)=><g key={i}>
        <path d={'M224 '+y(d.close)+points.map((v,j)=>' L'+(292+70*j)+' '+y(v)).join('')} stroke={colors[i]} fill="none" strokeWidth="2.5" strokeDasharray={['10 4','2 4','8 3 2 3'][i]}/>
        <text x="445" y={Math.max(18+i*22,Math.min(110+i*22,y(points[2])+4))} fontSize="13" fill="currentColor">{d.paths?.[i].name}</text>
      </g>)}
      <g fontSize="12" fill="currentColor"><text x="12" y="173">历史参考笔</text><text x="224" y="173" textAnchor="middle">收盘 {price(d.close)}</text><text x="510" y="173" textAnchor="end">条件路径</text></g>
    </svg>
    <figcaption>蓝带为参考中枢。虚线仅表示触发顺序和方向，横向间距不代表时间，端点不代表目标价。</figcaption>
  </figure>
}

export default function StructurePanel({data:d,us}:{data:Evidence;us:boolean}){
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
  return <section className="structure-panel">
    <strong>缠论结构 · {d.period}　{date(d.as_of)}　收盘 {price(d.close)}</strong>
    {d.stale&&<p>缓存过期，暂停情景推演。</p>}
    {zone&&<p>参考中枢取连续三笔的重叠部分，震荡范围取整个平台的最高和最低点。两者来自同一组笔，不能重复计作信号。这里用笔近似次级别走势，尚未递归确认。</p>}
    {zone&&<div className="structure-summary">
      <div>平台震荡区间<strong>{range(zone).map(price).join(' – ')}</strong></div>
      <div>参考中枢 · 三笔重叠<strong>{price(zone.low)} – {price(zone.high)}</strong></div>
      <div>收盘位置<strong>{d.close>zone.high?'中枢上方':d.close<zone.low?'中枢下方':'中枢内'}</strong></div>
    </div>}
    {zone?<>
      <details><summary>平台明细 · 共 {d.platforms.length} 个</summary>
      {d.platforms.map((z,i)=><p key={i}>平台 {i+1}　{date(d.strokes[z.start][0])} – {date(d.strokes[z.end][0])}<br/>
        震荡区间 {range(z).map(price).join(' – ')}　中枢 {price(z.low)} – {price(z.high)}</p>)}</details></>:
      <p>已识别 {Math.max(0,d.strokes.length-1)} 笔，尚未形成三笔重叠的参考中枢，暂无平台推演。</p>}
    <h3>买卖点候选 · {d.candidates.length} 个</h3>
    <small>一买 B1、二买 B2、三买 B3　·　一卖 S1、二卖 S2、三卖 S3</small>
    {d.candidates.map(({index:i,kind,area_ratio,boundary,source_start,source_end,departure},k)=><div key={k}>
      {basis(d.candidates[k])}
      <b>{pointLabel(kind)}</b>　{kind}候选　{date(d.strokes[i][0])}　{price(d.strokes[i][1])}
      {area_ratio!==undefined?'　同向 MACD 面积比 '+area_ratio:boundary!=null?'　当时边界 '+price(boundary):''}
      {departure!=null&&source_start!=null&&source_end!=null&&<div>
        {date(d.strokes[source_start][0])} 至 {date(d.strokes[source_end][0])} 三笔重叠后，
        {kind==='三买'?'向上离开至':'向下离开至'} {price(d.strokes[departure][1])}，
        {kind==='三买'?'首次回踩仍高于当时上沿':'首次反抽仍低于当时下沿'}。</div>}</div>)}
    {!d.candidates.length&&!!d.observations?.length&&<p>当前无有效候选。</p>}
    {d.observations?.map(p=><div key={p.kind+p.index} className="chan-observation">
      <strong>{{pending:'待确认',invalid:'已失效',unverified:'依据不足',stale:'行情过期',candidate:'候选'}[p.state??'unverified']} · {p.kind}</strong>
      <div>{date(d.strokes[p.index][0])}　拐点 {price(d.strokes[p.index][1])}</div>
      {basis(p)}
      {p.state==='pending'&&<div>末笔仍可能延伸，需等待反向笔。{p.invalidation!=null&&'触及 '+price(p.invalidation)+' 则失效。'}</div>}
      {p.state==='invalid'&&p.invalid_at&&p.invalidation!=null&&<div>{date(p.invalid_at)} 已触及或越过 {price(p.invalidation)}，不再标注。</div>}
    </div>)}
    {!d.candidates.length&&!d.observations?.length&&<div>最近各笔未检出候选。一类需平台迁移后创新极值且 MACD 面积缩小，二类需首次回试守住一类极值，三类需离开后首次回试不进入原中枢。</div>}
    {!d.stale&&!!d.paths?.length&&<><h3>可能走势 · 条件推演</h3><Scenarios data={d}/></>}
    {!d.stale&&d.paths?.map((p,i)=><div key={p.name}><b style={{color:colors[i]}}>{p.name}</b>　{p.trigger}，{p.invalid}时失效</div>)}
    <div>量价变化　{d.volume.map(v=>v.state+(v.multiple===undefined?'':' '+v.multiple+'×')).join(' → ')}</div>
    <small>时间标在历史拐点，须等后续反向笔才列为候选。笔级近似，不代表确认交易信号。倍数按同类交易时段前 5–20 根成交量中位数计算。</small>
  </section>
}

export type Evidence={
  as_of:number;close:number;stale:boolean;period:string;
  strokes:[number,number][];
  platforms:{start:number;end:number;low:number;high:number;range_low?:number;range_high?:number}[];
  candidates:{index:number;kind:string;area_ratio?:number;boundary?:number}[];
  volume:{state:string;multiple?:number;time:number}[];
  paths?:{name:string;trigger:string;invalid:string;prices:number[]}[];
};

const pointLabel=(kind:string)=>(kind.endsWith('买')?'B':'S')+('一二三'.indexOf(kind[0])+1);
const colors=['#e66b65','#c49b38','#29ab8b'];
const price=(n:number)=>Number(n.toPrecision(6));

export default function StructurePanel({data:d,us}:{data:Evidence;us:boolean}){
  const date=(time:number)=>new Date(time*1000).toLocaleString('zh-CN',{
    timeZone:us?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',
    hour:'2-digit',minute:'2-digit',hour12:false});
  const zone=d.platforms.at(-1);
  const range=(z:Evidence['platforms'][number])=>{
    const prices=d.strokes.slice(z.start,z.end+1).map(p=>p[1]);
    return [z.range_low??Math.min(...prices),z.range_high??Math.max(...prices)];
  };
  const values=[d.close,...d.strokes.map(p=>p[1]),...(d.paths||[]).flatMap(p=>p.prices)];
  const low=Math.min(...values),high=Math.max(...values);
  const y=(v:number)=>166-135*(v-low)/(high-low||1);
  const x=(i:number)=>74+292*i/Math.max(1,d.strokes.length-1);
  const points=new Map<number,string[]>();
  for(const {index,kind} of d.candidates)points.set(index,[...(points.get(index)||[]),kind]);
  return <section className="structure-panel">
    <strong>缠论结构 · {d.period}　{date(d.as_of)}　收盘 {price(d.close)}</strong>
    {d.stale&&<p>缓存过期，暂停情景推演。</p>}
    {zone&&<div className="structure-summary">
      <div>平台震荡区间<strong>{range(zone).map(price).join(' – ')}</strong></div>
      <div>参考中枢 · 三笔重叠<strong>{price(zone.low)} – {price(zone.high)}</strong></div>
      <div>收盘位置<strong>{d.close>zone.high?'中枢上方':d.close<zone.low?'中枢下方':'中枢内'}</strong></div>
    </div>}
    {d.strokes.length>=2&&<div className="structure-plot"><svg style={{minWidth:Math.max(520,d.strokes.length*36)}} viewBox="0 -6 620 210" role="img" aria-label="历史笔、平台与条件推演，横轴为阶段">
      {[high,(high+low)/2,low].map((v,i)=><g key={i}>
        <path d={'M68 '+y(v)+'H609'} stroke="currentColor" opacity=".12"/>
        <text x="61" y={y(v)+4} textAnchor="end">{price(v)}</text></g>)}
      {d.platforms.map((z,i)=><rect key={'range'+i} x={x(z.start)} y={y(range(z)[1])}
        width={x(z.end)-x(z.start)} height={y(range(z)[0])-y(range(z)[1])}
        fill="none" stroke="currentColor" opacity=".5" strokeDasharray="3 3"/>)}
      {d.platforms.map((z,i)=><rect key={i} x={x(z.start)} y={y(z.high)}
        width={(z===zone?405:x(z.end))-x(z.start)} height={y(z.low)-y(z.high)}
        fill="#479deb" opacity=".19"/>)}
      <polyline points={d.strokes.map(([,v],i)=>x(i)+','+y(v)).join(' ')} fill="none" stroke="currentColor" strokeWidth="1.8"/>
      {Array.from(points,([i,kinds])=>{
        const buy=kinds[0].endsWith('买'),color=colors[buy?0:2];
        const label=kinds.map(pointLabel).join('/'),width=label.length*8+8;
        const offset=buy?15:-15;
        return <g key={i} transform={`translate(${x(i)},${y(d.strokes[i][1])})`}>
          <title>{kinds.join(' / ')+'候选 · '+date(d.strokes[i][0])+' · '+price(d.strokes[i][1])}</title>
          <circle r="3.5" fill={color}/>
          <rect x={-width/2} y={offset-9} width={width} height="17" rx="4" fill={color}/>
          <text textAnchor="middle" y={offset+4} style={{fill:'#071821',fontWeight:750,fontSize:12}}>{label}</text>
        </g>;
      })}
      <path d="M405 17V180" stroke="currentColor" opacity=".4" strokeDasharray="3 4"/>
      {d.paths?.map((p,i)=><polyline key={p.name} points={p.prices.map((v,j)=>(405+199*j/(p.prices.length-1))+','+y(v)).join(' ')}
        stroke={colors[i]} strokeWidth="2.5" strokeDasharray="6 4" fill="none"/>)}
      <circle cx="405" cy={y(d.close)} r="4" fill="currentColor"/>
      <text x="74" y="196">历史分型</text><text x="405" y="196" textAnchor="middle">收盘</text>
      <text x="516" y="196" textAnchor="middle">{d.paths?.length?'情景示意':'暂无推演'}</text>
    </svg></div>}
    {zone?<><small>虚框为平台内各笔的震荡范围，蓝色为三笔重叠的参考中枢。</small>
      <details><summary>平台明细 · 共 {d.platforms.length} 个</summary>
      {d.platforms.map((z,i)=><p key={i}>平台 {i+1}　{date(d.strokes[z.start][0])} – {date(d.strokes[z.end][0])}<br/>
        震荡区间 {range(z).map(price).join(' – ')}　中枢 {price(z.low)} – {price(z.high)}</p>)}</details></>:
      <p>已识别 {Math.max(0,d.strokes.length-1)} 笔，尚未形成三笔重叠的参考中枢，暂无平台推演。</p>}
    <h3>买卖点候选 · {d.candidates.length} 个</h3>
    <small>一买 B1、二买 B2、三买 B3　·　一卖 S1、二卖 S2、三卖 S3</small>
    {d.candidates.map(({index:i,kind,area_ratio,boundary},k)=><div key={k}>
      <b>{pointLabel(kind)}</b>　{kind}候选　{date(d.strokes[i][0])}　{price(d.strokes[i][1])}
      {area_ratio!==undefined?'　同向 MACD 面积比 '+area_ratio:boundary!=null?'　参考边界 '+price(boundary):''}</div>)}
    {!d.candidates.length&&<div>未识别到买卖点候选</div>}
    {d.paths?.map((p,i)=><div key={p.name}><b style={{color:colors[i]}}>{p.name}</b>　{p.trigger}，{p.invalid}时失效</div>)}
    <div>量价变化　{d.volume.map(v=>v.state+(v.multiple===undefined?'':' '+v.multiple+'×')).join(' → ')}</div>
    <small>笔级近似，不代表确认交易信号。排除末根 K 线。倍数按同类交易时段前 5–20 根成交量中位数计算。虚线仅示意走法，横轴按阶段排列。</small>
  </section>
}

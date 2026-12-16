import {useMemo,useState} from 'react';
import {workspaceView} from './workspaceModel';
import type {Snapshot} from './industryRanks';
import './rotation.css';

type Day={mean:number;above:number;below:number;count:number;top:number|null;weights:(number|null)[];total:number};
type Stats={days:(Day|null)[];x:number|null;y:number|null};
const pct=(v:number|null|undefined)=>v==null?'—':v.toFixed(2)+'%';
const palette=['#332168','#48389a','#375abc','#227fc6','#199da9','#30be94','#9ada63','#ffdc48'];
function scale(v:number,max:number){
 return palette[Math.round(7*Math.sqrt(v/max))];
}
export default function Rotation({dates,query}:{dates:Snapshot[];query:string}){
 const [day,pick]=useState('');
 const [amount,setAmount]=useState(false);
 const [all,expand]=useState(false);
 const [symbol,focus]=useState('');
 const stats=useMemo(()=>workspaceView<Stats>('market_v2',{op:'rotation',columns:dates.map(d=>d.rows.map(r=>r.rise))}),[dates]);
 const last=dates.length-1;
 if(last<0)return null;
 const index=dates.findIndex(d=>d.day===day);
 const at=index<0?last:index;
 const current=stats.days[at];
 const heatAmount=amount||!stats.days.some(d=>d?.top!=null);
 const label=heatAmount?'成交额占比':'强度占比';
 const names=new Map<string,string>();
 const columns=dates.map((d,i)=>new Map(d.rows.map((r,k)=>{
   names.set(r.symbol,r.name);
   const value=heatAmount?(r.share==null?null:r.share*100):stats.days[i]?.weights[k];
   return [r.symbol,{value,rise:r.rise}];
 })));
 const cell=(s:string,i=at)=>columns[i].get(s)?.value;
 const order=(i:number)=>[...names.keys()].sort((a,b)=>(cell(b,i)??-1)-(cell(a,i)??-1));
 const leaders=order(at).filter(s=>(cell(s)??0)>0).slice(0,3);
 const search=query.trim().toLowerCase();
 const matches=order(last).filter(s=>(names.get(s)+s).toLowerCase().includes(search));
 const visible=all||search?matches:matches.slice(0,12);
 const max=Math.max(.01,...columns.map(c=>Math.max(0,...Array.from(c.values(),r=>r.value??0))));
 const selected=symbol&&names.has(symbol)?symbol:leaders[0];
 const points=stats.days.flatMap((d,i)=>d&&d.top!=null?[{...d,top:d.top,i}]:[]);
 const xs=points.map(d=>d.above),ys=points.map(d=>d.top);
 const left=Math.max(0,Math.min(...xs)-2),right=left+4*Math.ceil((Math.max(...xs)+2-left)/4);
 const low=Math.max(0,Math.floor(Math.min(...ys)/5)*5-5),high=Math.min(100,Math.ceil(Math.max(...ys)/5)*5+5);
 const x=(v:number)=>40+280*(v-left)/(right-left);
 const y=(v:number)=>194-164*(v-low)/(high-low);
 const classify=current?.top!=null&&points.length>1?(current.above>stats.x!?'强势面较广':current.above<stats.x!?'强势面较窄':'广度居中')+' · '+(current.top>stats.y!?'集中度偏高':current.top<stats.y!?'相对分散':'集中度居中'):'';
 const move=(i:number)=>{pick(dates[i].day);focus('')};
 return <section className="rotation">
 <div className="rot-head"><strong>行业轮动</strong>
  <button disabled={at===0} aria-label="上一交易日" onClick={()=>move(at-1)}>‹</button>
  <select aria-label="轮动观察日" value={dates[at].day} onChange={e=>{pick(e.target.value);focus('')}}>{dates.map(d=><option key={d.day}>{d.day}</option>)}</select>
  <button disabled={at===last} aria-label="下一交易日" onClick={()=>move(at+1)}>›</button>
  <button disabled={at===last} onClick={()=>move(last)}>区间末</button>
 </div>
 <div className="rot-grid">
 <div>
 <h4>强势广度与集中度</h4>
 {points.length?<svg viewBox="0 0 344 232" aria-label="横轴为跑赢行业均值的行业数，纵轴为前三强度占比">
 {[0,.25,.5,.75,1].map(f=><g key={f}>
 <path d={`M40 ${30+164*f}h280 M${40+280*f} 30v164`} stroke="currentColor" opacity=".11"/>
 <text x="34" y={34+164*f} textAnchor="end">{+(high-(high-low)*f).toFixed(1)}%</text>
 <text x={40+280*f} y="209" textAnchor="middle">{+(left+(right-left)*f).toFixed(1)}</text></g>)}
 <text x="40" y="16">前三强度占比</text><text x="320" y="16" textAnchor="end">每点为一个交易日</text>
 <text x="180" y="228" textAnchor="middle">跑赢行业均值的行业数</text>
 <path d={`M40 ${y(stats.y!)}H320 M${x(stats.x!)} 30V194`} stroke="currentColor" opacity=".55" strokeDasharray="4 4"/>
 {points.sort((a,b)=>Number(a.i===at)-Number(b.i===at)).map(p=><circle key={p.i} cx={x(p.above)} cy={y(p.top)} r={p.i===at?7:4.8}
 fill={p.mean>0?'#db435b':p.mean<0?'#0ca384':'#8791a6'} opacity={p.i===at?1:.7} stroke={p.i===at?'currentColor':'none'} strokeWidth="2"
 onClick={()=>move(p.i)}><title>{dates[p.i].day} · 跑赢 {p.above} · 前三 {pct(p.top)} · 均值 {pct(p.mean)}</title></circle>)}
 </svg>:<p>缺少可比较的行业涨跌数据，可查看成交额占比。</p>}
 <div className="rot-note">红涨绿跌按行业均值着色，虚线为区间中位数。点选散点联动热图。</div>
 {current&&<div className="rot-info">
 <strong>{dates[at].day}　{classify}</strong>
 <div>行业均涨跌 {pct(current.mean)}　样本 {current.count}</div>
 <div>跑赢 {current.above}　跑输 {current.below}　前三 {pct(current.top)}</div>
 </div>}
 </div>
 <div>
 <div className="rot-head"><h4>行业热图</h4>
 <button aria-pressed={!heatAmount} disabled={!stats.days.some(d=>d?.top!=null)} onClick={()=>setAmount(false)}>强度占比</button>
 <button aria-pressed={heatAmount} onClick={()=>setAmount(true)}>成交额占比</button></div>
 <div className="rot-note">0% <i style={{background:'linear-gradient(90deg,'+palette.join(',')+')'}}/> {pct(max)}　灰色缺数据</div>
 <div className="rot-row"><span/><div className="rot-dates"><span>{dates[0].day.slice(5)}</span><span>{dates.length} 个交易日</span>{last>0&&<span>{dates[last].day.slice(5)}</span>}</div></div>
 <div className="rot-map">
 <div className="rot-row"><span/><div className="rot-axis">{dates.map((d,i)=><button key={d.day} aria-label={d.day} title={d.day} aria-pressed={at===i} onClick={()=>move(i)}></button>)}</div></div>
 {visible.map(s=><div className="rot-row" key={s}><span title={names.get(s)}>{names.get(s)}</span><div>
 {dates.map((d,i)=>{
 const v=cell(s,i),title=names.get(s)+' '+d.day+' '+label+' '+pct(v);
 return <button key={d.day} title={title} aria-label={title} onClick={()=>{pick(d.day);focus(s)}} style={{background:v==null?'#9099ac55':scale(v,max)}} data-col={at===i} aria-pressed={at===i&&selected===s}/>;
 })}</div></div>)}
 {!visible.length&&<p>没有匹配的行业</p>}
 </div>
 {selected&&<div className="rot-read">{dates[at].day.slice(5)}　<b>{names.get(selected)}</b>　{label} {pct(cell(selected))}　涨跌 {pct(columns[at].get(selected)?.rise)}</div>}
 {!search&&matches.length>12&&<button onClick={()=>expand(!all)}>{all?'收起至期末前 12':'全部 '+matches.length+' 个行业'}</button>}
 </div></div>
 <div className="rot-leaders"><strong>当日{label}前三</strong>{leaders.map(s=><span key={s}>{names.get(s)} <b>{pct(cell(s))}</b></span>)}{!leaders.length&&'暂无有效数据'}</div>
 <details><summary>统计口径与读图方法</summary>以同来源当日有涨跌数据的行业为样本。行业强度取涨跌幅超过行业等权均值的部分，未跑赢记为零。前三强度占比为最强三行业占全部正超额之比，无正超额时不绘点。越靠右，跑赢行业越多，越靠上，强度越集中。成交额占比直接采用行情源数据，两项都不代表主力净流入。热图按区间末日排序，颜色按区间最大值的平方根比例显示。搜索仅筛选热图行。</details>
 </section>
}

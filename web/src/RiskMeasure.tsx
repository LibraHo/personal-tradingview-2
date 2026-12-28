import {useState,useRef,useEffect} from 'react';
import {createPortal} from 'react-dom';
import {X} from 'lucide-react';
import {rewardRisk,type RiskDraft} from './tradePlanAnalysis';
import './drawing-dialog.css';

const levels=['target','entry','stop'] as const;
const names={target:'目标价',entry:'入场价',stop:'防守价',qty:'股数',budget:'风险预算'};
const round=(v:number)=>Number(v.toFixed(6));
export default function RiskMeasure({price,close,apply,symbol}:{price:number;symbol:string;close:()=>void;apply:(d:RiskDraft)=>void}){
 const dialog=useRef<HTMLDialogElement>(null);
 const [d,set]=useState<RiskDraft>({entry:price,target:round(price*1.04),stop:round(price*.98),qty:null,budget:null});
 const [short,flip]=useState(false);
 const range=useRef<[number,number]|null>(null);
 const result=rewardRisk(d,short);
 const low=Math.min(...levels.map(k=>d[k])),high=Math.max(...levels.map(k=>d[k]));
 const [min,max]=range.current??[low,high];
 const span=max-min||1;
 const y=(p:number)=>22+128*(max-p)/span;
 const money=(n:number)=>Number.isFinite(n)?n.toLocaleString('zh-CN',{maximumFractionDigits:4}):'—';
 useEffect(()=>{const el=dialog.current!;el.showModal();return ()=>el.close()},[]);
 return createPortal(<dialog ref={dialog} className="drawing-dialog" aria-label="风险收益测量" onCancel={close}>
  <header><strong>{symbol} · 风险收益</strong><button onClick={close} aria-label="关闭"><X size={18}/></button></header>
  <p>拖动三条价位线或输入价格。初始区间仅为示例，未计费用与滑点。</p>
  <label>方向<select value={short?'short':'long'} onChange={()=>{flip(!short);set({...d,stop:d.target,target:d.stop})}}>
   <option value="long">做多</option><option value="short">做空测算</option></select></label>
  <svg viewBox="0 0 320 172" style={{width:'100%',touchAction:'none'}} aria-label="拖动调整价位">
   {levels.map(k=><rect key={k} width="320" y={Math.min(y(d[k]),y(d.entry))} height={Math.abs(y(d[k])-y(d.entry))} fill={k==='target'?'#13b48a':'#f36464'} opacity=".16"/>)}
   {levels.map(k=><g key={k} transform={'translate(0 '+y(d[k])+')'} style={{cursor:'ns-resize'}}
    onPointerDown={e=>{range.current=[min,max];e.currentTarget.setPointerCapture(e.pointerId)}}
    onPointerMove={e=>{
     if(!range.current||!e.currentTarget.hasPointerCapture(e.pointerId))return;
     const box=e.currentTarget.ownerSVGElement!.getBoundingClientRect();
     const pos=(e.clientY-box.top)*172/box.height;
     const v=round(max-(Math.min(170,Math.max(2,pos))-22)*span/128);
     if(v>0)set(old=>({...old,[k]:v}));
    }}
    onLostPointerCapture={()=>{range.current=null;set(old=>({...old}))}}>
    <rect y="-14" width="320" height="28" fill="transparent"/>
    <path d="M0 0H320" stroke={k==='entry'?'#528fea':k==='target'?'#18b28b':'#f36464'} strokeWidth="2"/>
    <text x="6" y="-5" fontSize="12" fill="currentColor">{names[k]} {d[k]}</text>
    <path d="M294 -4h18m-18 8h18" stroke="currentColor"/>
   </g>)}
  </svg>
  <div className="risk-grid">{(['entry','stop','target','qty','budget'] as const).map(k=>
   <label key={k}>{names[k]}<input type="number" step="any" min="0" value={d[k]||''} placeholder="可选"
    onChange={e=>set({...d,[k]:e.target.value?Number(e.target.value):k==='qty'||k==='budget'?null:0})}/></label>)}</div>
  {result?<p aria-live="polite"><b>收益风险比 {result.ratio.toFixed(2)} : 1</b><br/>潜在收益 {money(result.gain)} · 风险 {money(result.loss)}
   {Number.isFinite(result.shares)&&<> · 预算可承担 {money(result.shares)} 股（未按买入单位调整）</>}</p>:
   <p role="alert">{short?'目标价 < 入场价 < 防守价':'防守价 < 入场价 < 目标价'}，价格须为正数</p>}
  <footer><button onClick={close}>关闭</button>{!short&&<button className="primary" disabled={!result||[d.qty,d.budget].some(v=>v!=null&&v<=0)} onClick={()=>apply(d)}>带入买入计划</button>}</footer>
 </dialog>,document.body)
}

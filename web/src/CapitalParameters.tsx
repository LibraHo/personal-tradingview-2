import {useState} from 'react';
import {capitalDefaults,capitalLines} from './capitalFlow';
import type {Indicator} from './indicators';

export default function CapitalParameters({indicator,onChange}:{indicator:Indicator;onChange:(params:string)=>void}){
 const [issue,setIssue]=useState('');
 let parsed:Record<string,any>={};try{const value=JSON.parse(indicator.params);if(value&&typeof value==='object'&&!Array.isArray(value))parsed=value}catch{}
 const p={...capitalDefaults(indicator.name),...parsed};
 const available=capitalLines(indicator.name);
 if(!Array.isArray(p.lines)||p.lines.some((v:unknown)=>typeof v!=='string'||!available.includes(v)))p.lines=capitalDefaults(indicator.name).lines;
 const patch=(next:Record<string,unknown>)=>{onChange(JSON.stringify({...parsed,...next}));setIssue('')};
 return <>
  {indicator.name==='CAPITAL_FLOW'?<label>日内显示<select aria-label="资金流显示方式" value={p.display} onChange={e=>patch({display:e.target.value})}><option value="cumulative">当日累计净流入</option><option value="delta">每根 K 线净流入</option></select></label>:<>
   <p>按单笔成交金额分类，门槛单位为当前市场本币（A 股人民币／美股美元）；这是自定分类。支持分钟、小时及已采集数据的日／周／月图，缺失历史留空。</p>
   <div className="parameter-grid">{[['small','小单／中单分界'],['medium','中单／大单分界'],['large','大单／特大单分界']].map(([key,label])=><label key={key}>{label}<input aria-label={`分类 VWAP ${label}`} type="number" min="0.01" max="1000000000000" step="any" key={String(p[key])} defaultValue={p[key]} onBlur={e=>{const next={...p,[key]:Number(e.target.value)};if(!e.target.value||![next.small,next.medium,next.large].every(v=>Number.isFinite(v)&&v>0&&v<=1e12)||!(next.small<next.medium&&next.medium<next.large)){setIssue('请输入三个递增的正数金额门槛');return}patch({[key]:next[key]})}}/></label>)}</div>
   <label>成交方向<select aria-label="分类 VWAP 成交方向" value={p.direction} onChange={e=>patch({direction:e.target.value})}><option value="all">全部方向（含中性盘）</option><option value="buy">主动买入</option><option value="sell">主动卖出</option></select></label>
   <p>默认过滤可识别的竞价及特殊成交，以及盘前盘后成交。修改金额门槛后使用该口径独立累计。当前没有复权切换按钮；前复权行情请选择独立副图使用。</p>
  </>}
  <div className="scope-chips">{capitalLines(indicator.name).map(line=><label key={line}><input type="checkbox" checked={p.lines.includes(line)} onChange={e=>patch({lines:e.target.checked?[...p.lines,line]:p.lines.filter((v:string)=>v!==line)})}/>{line}</label>)}</div>
  {issue&&<p role="alert">{issue}</p>}
 </>;
}

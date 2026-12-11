import {useMemo} from 'react';
import type {Bar,Indicator} from './indicators';
import {capitalSettings,projectCapital} from './capitalFlow';
import type {CapitalResult} from './useCapitalIndicators';
import {indicatorDefaultColor,selectedColor} from './histogramColors';
import './capital-flow.css';

export default function CapitalReadout({indicator,result,symbol,bars,period,hoverIndex,issue}:{indicator:Indicator;result?:CapitalResult;symbol:string;bars:Bar[];period:string;hoverIndex:number|null;issue?:string}){
 const vwap=indicator.name==='CLASSIFIED_VWAP',data=result?.data;
 const long=['1d','1w','1mo'].includes(period)||(!symbol.startsWith('US.')&&period==='240m');
 const currentPrice=data?.current_price;
 let lines:string[]=[],display='cumulative',direction='all';try{const p=capitalSettings(indicator.name,indicator.params,symbol);lines=p.lines;display=p.display;direction=p.direction}catch{}
 const zone=symbol.startsWith('US.')?'America/New_York':'Asia/Shanghai';
 const clock=(n:number)=>new Intl.DateTimeFormat('zh-CN',{timeZone:zone,hour:'2-digit',minute:'2-digit',second:'2-digit',hourCycle:'h23'}).format(n*1000);
 const projected=useMemo(()=>{try{return data?projectCapital(bars,data,period,indicator.name,capitalSettings(indicator.name,indicator.params,symbol)):null}catch{return null}},[bars,data,period,indicator.name,indicator.params,symbol]);
 let lastIndex=hoverIndex??-1;if(hoverIndex===null)for(let i=bars.length-1;i>=0;i--)if(projected&&Object.values(projected).some(row=>row[i]!=null)){lastIndex=i;break}
 const values=projected&&lastIndex>=0?Object.fromEntries(Object.entries(projected).map(([k,row])=>[k,row[lastIndex]])):null;
 return <div className="capital-readout" aria-label={vwap?'分类 VWAP 数据状态':'资金流数据状态'}>
  <strong>{vwap?'分类 VWAP · '+({all:'全部方向',buy:'主动买入',sell:'主动卖出'} as Record<string,string>)[direction]:'资金流 · '+(data?.cycle==='day'?period==='1w'?'周净流入':period==='1mo'?'月净流入':'日净流入':display==='delta'?'单根净流入':'当日累计')+' · 官方'}</strong>
  <span className="capital-current-price" title={data?.price_asof??undefined}>现价 {typeof currentPrice==='number'&&Number.isFinite(currentPrice)?currentPrice.toLocaleString('zh-CN',{maximumFractionDigits:4}):'—'}</span>
  {issue?<span role="alert">{issue}</span>:!result?<span role="status">正在读取…</span>:result.error?<span role="alert">{result.error}</span>:!data?.points.length&&!(long&&data?.daily_points?.length)?<span role="status">暂无符合口径的成交数据</span>:hoverIndex===-1?<span>所指位置暂无指标数据</span>:!values?<span>已取得 {data?.trade_date} 数据，当前图表无对应数据点</span>:<span>{bars[lastIndex].trade_date} · {vwap?'不复权成交价':data?.currency==='USD'?'万美元':'万元人民币'}</span>}
  {values&&<div className="capital-values">{lines.map((line,i)=>{const v=values[line];return <span key={line} style={{color:selectedColor(indicator.colors,line,indicatorDefaultColor(indicator.name,line,i))}}>{line} {v==null?'—':(vwap?v:v/10000).toLocaleString('zh-CN',{maximumFractionDigits:vwap?4:2})}</span>})}</div>}
  {vwap&&data&&(long?<small>局部样本 · 已采集 {data.daily_points?.length??0} 个交易日 · 缺失日期留空，非完整周期均价</small>:<small>局部累计 · {data.coverage_start?clock(data.coverage_start):'—'}—{data.coverage_end?clock(data.coverage_end):'—'} · {data.sample_count??0} 笔{data.excluded_count?` · 已过滤 ${data.excluded_count} 笔`:''}{data.gap?' · 发现缺口，已重新累计':''} · {data.currency==='USD'?'美东时间':'北京时间'}</small>)}
 </div>;
}

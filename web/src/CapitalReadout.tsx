import {useMemo} from 'react';
import type {Bar,Indicator} from './indicators';
import {capitalReadout,capitalSettings,projectCapital,type CapitalResult} from './capitalFlow';
import {indicatorDefaultColor,selectedColor} from './histogramColors';
import './capital-flow.css';

export default function CapitalReadout({indicator,result,symbol,bars,period,hoverIndex,issue}:{indicator:Indicator;result?:CapitalResult;symbol:string;bars:Bar[];period:string;hoverIndex:number|null;issue?:string}){
 const data=result?.data,currentPrice=data?.current_price;
 const settings=useMemo(()=>{
  try{return capitalSettings(indicator.name,indicator.params,symbol)}catch{return null}
 },[indicator.name,indicator.params,symbol]);
 const {projected,last}=useMemo(()=>{
  if(data&&settings)try{
   const projected=projectCapital(bars,data,period,indicator.name,settings);
   const series=Object.values(projected);
   for(let i=bars.length-1;i>=0;i--)if(series.some(row=>row[i]!=null))return {projected,last:i};
   return {projected,last:-1};
  }catch{}
  return {projected:null,last:-1};
 },[bars,data,period,indicator.name,settings]);
 const index=hoverIndex??last;
 const selected=projected&&bars[index]?projected:null;
 const view=capitalReadout(indicator.name,symbol,period,settings,result,issue,hoverIndex,selected?bars[index].trade_date:undefined);
 const coverage=view.coverage;
 const clock=(n:number|null|undefined,zone:string)=>n?new Intl.DateTimeFormat('zh-CN',{
  timeZone:zone,hour:'2-digit',minute:'2-digit',second:'2-digit',hourCycle:'h23',
 }).format(n*1000):'—';
 return <div className="capital-readout" aria-label={view.label}>
  <strong>{view.title}</strong>
  <span className="capital-current-price" title={data?.price_asof??undefined}>现价 {typeof currentPrice==='number'&&Number.isFinite(currentPrice)?currentPrice.toLocaleString('zh-CN',{maximumFractionDigits:4}):'—'}</span>
  <span role={view.role??undefined}>{view.message}</span>
  {selected&&<div className="capital-values">{(settings?.lines as string[]).map((line,i)=>{
   const v=selected[line][index];
   return <span key={line} style={{color:selectedColor(indicator.colors,line,indicatorDefaultColor(indicator.name,line,i))}}>
    {line} {v==null?'—':(v/view.divisor).toLocaleString('zh-CN',{maximumFractionDigits:view.digits})}
   </span>;
  })}</div>}
  {coverage&&<small>{'text' in coverage?coverage.text:<>{coverage.prefix}{clock(data?.coverage_start,coverage.zone)}—{clock(data?.coverage_end,coverage.zone)}{coverage.suffix}</>}</small>}
 </div>;
}

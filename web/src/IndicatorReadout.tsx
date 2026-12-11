import type {Indicator} from './indicators';
import {indicatorDefaultColor,macdHistogramColor,selectedColor} from './histogramColors';
import {macdCross} from './macdStructure';
import {tdxCatalog} from './tdxIndicators';

type Values=Record<string,(number|null)[]>;
export type PaneReadout={indicator:Indicator;values:Values;element:HTMLDivElement;signals:Map<number,string[]>};
const macdLabels:Record<string,string>={macd:'DIF',signal:'DEA',hist:'柱'};
const number=new Intl.NumberFormat('zh-CN',{maximumSignificantDigits:6});

export default function IndicatorReadout({readout,index,title}:{readout:PaneReadout;index:number;title:string}){
 const {indicator,values,signals}=readout,name=indicator.name,tdx=tdxCatalog[name];
 const keys=tdx?Object.keys(tdx.plots):name==='SIXPULSE'?['SCORE','MACD','KDJ','RSI','LWR','BBI','MTM']:Object.keys(values);
 const cross=name==='MACD'?macdCross(values.hist,index):'';
 return <div className="indicator-readout" role="group" aria-label={title+' 指标数值'}>
  <strong>{title}</strong>
  {keys.filter(key=>!(name==='ATR'&&key.startsWith('stop_'))&&!(name==='SUPERTREND'&&key==='direction')).map((key,i)=>{
   const value=values[key]?.[index],hist=name==='MACD'&&key==='hist';
   const color=hist&&value!=null?macdHistogramColor(value,values[key][index-1],indicator.colors):selectedColor(indicator.colors,key,tdx?.plots[key]?.color||indicatorDefaultColor(name,key,i));
   const label=name==='MACD'?macdLabels[key]:key==='main'?'数值':key==='SCORE'?'红灯数':tdx?.plots[key]?.label||key;
   return <span key={key}><i style={{background:color}}/>{label} <b>{value==null||!Number.isFinite(value)?'—':number.format(value)}</b></span>;
  })}
  {cross&&<strong>{cross}</strong>}{signals.get(index)?.map(signal=><strong key={signal}>{signal}</strong>)}
 </div>;
}

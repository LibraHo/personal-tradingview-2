import {editableParameters} from './indicatorParameterModel';
import type {Indicator} from './indicators';
import {macdHistogramColor,type ReadoutColumn} from './histogramColors';
import {macdCross} from './macdStructure';

type Values=Record<string,(number|null)[]>;
export type PaneReadout={fy?:ReturnType<typeof import('./fengyun').fengyun>|null;detail?:(index:number)=>string;indicator:Indicator;columns:ReadoutColumn[];values:Values;element:HTMLDivElement;signals:Map<number,string[]>};
const paperNumber=new Intl.NumberFormat('zh-CN',{maximumFractionDigits:2});
const number=new Intl.NumberFormat('zh-CN',{maximumSignificantDigits:6});

export default function IndicatorReadout({readout,index,title,simulation,layered,toggleLayers}:{layered?:boolean;toggleLayers?:()=>void;simulation?:boolean;readout:PaneReadout;index:number;title:string}){
 const {indicator,values,signals,columns,fy}=readout;
 const six=indicator.name==='SIXPULSE'?editableParameters(indicator.params):null;
 const params=!readout.detail&&indicator.name==='MACD'?editableParameters(indicator.params):null;
 const cross=params&&params.showPaneSignals!==false&&params.crossReadout!==false?macdCross(values.hist,index):'';
 return <div className="indicator-readout" data-indicator={indicator.name} role="group" aria-label={title+' 指标数值'}>
  <strong>{title}</strong>
  {fy&&toggleLayers&&<button type="button" className="macd-layers" aria-label="MACD 信号分层" aria-pressed={layered} title={layered?'切回原位显示':'将 MACD 的计数、图标和文字分层显示'} onClick={e=>{e.stopPropagation();toggleLayers()}}>{layered?'分层':'原位'}</button>}
  {six&&six.motionCircles!==false&&<span>{six.approachSolid?'●':'○'} 靠近变色线</span>}
  {columns.map(({key,label,color:fallback,histogram})=>{
   const value=values[key]?.[index];
   const der=indicator.name==='DER';
   const color=value==null?fallback:fy?fy.color(key,index):der?(value<0?'#ef5350':'#26a69a')
    :histogram?macdHistogramColor(value,values[key][index-1],indicator.colors):fallback;
   return <span key={key} data-line={key}><i style={{background:color}}/>{der?'柱值':label} <b>{value==null||!Number.isFinite(value)?'—':(simulation?paperNumber:number).format(value)}</b></span>;
  })}
  {fy?.notes(index).map(note=><strong key={note} style={note==='量能上升'?{color:fy.colors.lamp}:undefined}>{note}</strong>)}
  {readout.detail&&<span>{readout.detail(index)}</span>}
  {cross&&<strong>{cross}</strong>}{signals.get(index)?.map(signal=><strong key={signal}>{signal}</strong>)}
 </div>;
}

import {chartSignalMarkers} from './chartSignalMarkers';
import {addMainCandles} from './mainCandleSeries';
import {addIndicatorPlot} from './indicatorPlot';
import {type IChartApi,type ISeriesApi,type SeriesMarker,type Time,type UTCTimestamp} from 'lightweight-charts';
import {tdxCatalog} from './tdxIndicators';
import type {Bar,Indicator} from './indicators';

const LineStyle={Solid:0,Dotted:1,Dashed:2} as const;

export const resonanceColors={below:'#269d87',neutral:'#8795a8',strong:'#d5a746',buy:'#ff5269'};

/** Render only declared visual lines; boolean scan outputs must not distort price axes. */
export function drawTdx(chart:IChartApi,engine:WebAssembly.Module,bars:Bar[],ind:Indicator,values:Record<string,(number|null)[]>,pane:number,series:ISeriesApi<any>[],markers:SeriesMarker<Time>[],cleanup:(()=>void)[]=[]){
 const item=tdxCatalog[ind.name];if(!item)return false;
 if(ind.name==='SUPER_CHIEF'){
  // Floating bands use the chart's candle renderer. All conditions come from the shared graph.
  for(const [key,base,top,color] of [
   ['快线',0,0,''],['低位回升',0,50,'#ef5350'],['大资金进场',1,60,'#ffd34d'],
   ['高位走强',95,100,'#26a69a'],['高位箭头',86,94,'#ffd34d']
  ] as const){
   const band=addMainCandles(chart,engine,{title:key,wickVisible:false,borderVisible:false,lastValueVisible:false,priceLineVisible:false},pane);
   band.setData(bars.map((bar,i)=>{
    const time=bar.time as UTCTimestamp;
    const trend=key==='快线';
    const open=trend?values.机构趋势[i]:base,close=trend?values.快线[i]:top;
    if(open===null||close===null||open===close||(!trend&&values[key][i]!==1))return {time};
    return {time,open,close,high:Math.max(open,close),low:Math.min(open,close),
     color:ind.colors?.[key]||color||(close>open?'#ef5350':'#26a69a')};
   }));
   series.push(band);
  }
 }
 if(ind.name==='FULAI'){
  const s=addMainCandles(chart,engine,{lastValueVisible:false,priceLineVisible:false,wickVisible:false,borderVisible:false,title:'福来K线提示'},pane);
  const colors:Record<string,string>={'1':'#ef5350','-1':'#26a69a','-2':'#2685bb','3':'#ff7777','4':'#e040fb','5':'#eeee33'};
  s.setData(bars.map((b,i)=>{const color=colors[String(values['K线状态'][i])],time=b.time as UTCTimestamp;return color?{time,open:b.open,close:b.close,high:b.high,low:b.low,color,wickColor:color,borderColor:color}:{time}}));series.push(s);
 }
 for(const [key,style] of Object.entries(item.plots)){
  const hist=['institution-bar','institution-retail','relative-volume','hist','band','control','resonance-deviation'].includes(style.kind);
  const threshold=style.kind==='resonance-threshold',reference=threshold||style.kind==='resonance-zero';
  const s=addIndicatorPlot(chart,engine,hist,{color:ind.colors?.[key]||style.color,lineWidth:reference||style.kind==='dotted'?1:2,lineStyle:threshold?LineStyle.Dashed:style.kind==='dotted'?LineStyle.Dotted:LineStyle.Solid,
   ...(ind.name==='CHIEF_RESONANCE_PANE'?{priceFormat:{type:'percent' as const,precision:1,minMove:.1}}:{}),
   lastValueVisible:style.kind==='relative-volume',priceLineVisible:false,title:style.label||`${item.label.split(' · ')[0]} ${key}`},pane);
  s.setData(values[key].map((v,i)=>{
   const time=bars[i].time as UTCTimestamp;if(v===null||!Number.isFinite(v))return {time};
   let color=ind.colors?.[key]||style.color,value=v;
   if(ind.name==='FS_STRENGTH' && key==='现价'){
    const net=values.涨跌额差万[i]??0;
    if(net)color=net>0?'#ef5350':'#26a69a';
   }
   if(ind.name==='FS_MACD' && key==='柱值' && v<0)color='#26a69a';
   if(ind.name==='FS_AMOUNT' && key==='成交额万'){
    const change=i && bars[i-1].trade_date===bars[i].trade_date?bars[i].close-bars[i-1].close:0;
    color=change>0?'#ef5350':change<0?'#26a69a':'#8495a7';
   }
   if(style.kind==='institution-bar'&&v===0)return {time};
   if(style.kind==='institution-retail'){if(v!==1)return {time};value=0.3}
   if(style.kind==='band'){value=95;color=({'-1':'#26a69a','0':'#546e7a','1':'#fdd835','2':'#ef5350','3':'#f48fb1','4':'#e040fb'} as Record<string,string>)[String(v)]}
   if(style.kind==='trend')color=v>=(values[key][i-1]??v)?'#e040fb':'#26a69a';
   if(style.kind==='fuline')color=v>(values['B2均线'][i]??v)?'#ef5350':'#26a69a';
   if(style.kind==='control')color=v<0?'#26a69a':v>(values[key][i-1]??v)?'#ef5350':'#fdd835';
   if(style.kind==='resonance-deviation')color=values['共振'][i]===1?resonanceColors.buy:v>5?resonanceColors.strong:v<0?resonanceColors.below:color;
   return {time,value,color};
  }));
  if(style.kind==='relative-volume')s.createPriceLine({price:1,color:'#8495a7',lineWidth:1,lineStyle:LineStyle.Dashed,axisLabelVisible:true,title:'1 倍'});
  if(style.kind==='institution-retail')s.applyOptions({base:-0.3});
  if(style.kind==='band')s.applyOptions({base:94});
  series.push(s);
 }
 const localMarkers:SeriesMarker<Time>[]=[];
 for(const [key,signal] of Object.entries(item.signals))for(let i=0;i<bars.length;i++)if(values[key][i]===1){
  localMarkers.push({time:bars[i].time as UTCTimestamp,position:signal.down?'aboveBar':'belowBar',shape:signal.shape||(signal.down?'arrowDown':'arrowUp'),color:ind.colors?.[key]||signal.color,text:signal.text||undefined,size:signal.shape==='circle'?.7:1,id:`${ind.id}:${key}:${bars[i].time}`});
 }
 if(pane===0)markers.push(...localMarkers);
 else if(localMarkers.length){
  // Signals belong to this indicator pane, never to the main price candle.
  const anchor=addIndicatorPlot(chart,engine,false,{visible:true,lineVisible:false,pointMarkersVisible:false,lastValueVisible:false,priceLineVisible:false,crosshairMarkerVisible:false},pane);
  const reference=values['趋势']||values[Object.keys(item.plots)[0]];
  const fallback=ind.name==='CHIEF_RESONANCE_PANE'||ind.name.startsWith('FS_')?0:24;
  anchor.setData(bars.map((b,i)=>({time:b.time as UTCTimestamp,value:reference?.[i]??fallback})));
  series.push(anchor);
  const plugin=chartSignalMarkers(chart,engine,anchor,localMarkers.sort((a,b)=>Number(a.time)-Number(b.time)));
  cleanup.push(()=>plugin.detach());
 }

 return true;
}

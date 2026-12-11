import {chartCalendar} from './chartCalendar';
import {installChartSeries} from './chartSeries';
import {installTimeline} from './chartTimeline';
import {installPaneLayout} from './paneLayout';
import {installPriceLabelLayout} from './priceLabelLayout';
import {installTimeAxisPainter} from './timeAxisPainter';
import {installMagnet} from './crosshairMagnet';
import {version,createChartEx,type IHorzScaleBehavior,type ChartOptions,type DeepPartial,type IChartApi,type Time,type TickMarkWeightValue} from 'lightweight-charts';
import {installPaneLines} from './paneLines';
import {plotGeometry} from './plotGeometry';

export function marketTimeAxis(module:WebAssembly.Module):IHorzScaleBehavior<Time>{
 const kernel=plotGeometry(module);
 const axis:IHorzScaleBehavior<Time>={...chartCalendar(kernel),
 fillWeightsForPoints(points,start=0){
  const count=points.length-start;
  if(count<=0 || (start===0&&count===1))return;
  const previous=start>0?Number(axis.key(points[start-1].time)):0;
  const ptr=kernel.tick_times(count),times=new Float64Array(kernel.memory.buffer,ptr,count);
  for(let i=0;i<count;i++)times[i]=Number(axis.key(points[start+i].time));
  const result=kernel.tick_weights(start>0,previous),weights=new Uint8Array(kernel.memory.buffer,result,count);
  for(let i=0;i<count;i++)points[start+i].timeWeight=weights[i] as TickMarkWeightValue;
 },
 maxTickMarkWeight(marks){
  let max=0;
  for(const mark of marks)max=Math.max(max,mark.weight);
  return kernel.emphasized_weight(max) as TickMarkWeightValue;
 }};
 return axis;
}

export function createMarketChart(element:HTMLElement,module:WebAssembly.Module,options:DeepPartial<ChartOptions>):IChartApi{
 const axis=marketTimeAxis(module);
 const chart=createChartEx<Time,typeof axis>(element,axis,{...options,
  localization:{dateFormat:"dd MMM 'yy",...options.localization}});
 installTimeline(chart,module,axis,(time:Parameters<typeof axis.key>[0])=>Number(axis.key(time)),'_private__timeScale' in chart.timeScale());
 installChartSeries(chart,module,'_private__timeScale' in chart.timeScale());
 installTickSelection(chart,module);
 installPaneLines(chart,module);
 installMagnet(chart,module);
 return chart;
}

type Tick={index:number;weight:number};
// Use the built-in registry and invalidation events during migration. 5.2.1
// has a public hook for weights but keeps spacing-based selection internal.
function installTickSelection(chart:IChartApi,module:WebAssembly.Module){
 const api=chart.timeScale();
 const fields='_private__timeScale' in api?
  {scale:'_private__timeScale',ticks:'_private__tickMarks',groups:'_private__marksByWeight',uniform:'_private__uniformDistribution',build:'_private__buildMarksImpl'}:
  {scale:'ia',ticks:'Ku',groups:'Vu',uniform:'Bu',build:'Wu'};
 const host=api as unknown as Record<string,Record<string,Record<string,unknown>>>;
 const ticks=host[fields.scale]?.[fields.ticks];
 if(version()!=='5.2.1'||typeof ticks?.[fields.build]!=='function')throw Error('Unsupported time tick host '+version());
 const kernel=plotGeometry(module);
 const dev='_private__timeScale' in api;
 installPaneLayout(chart,kernel,dev);
 installTimeAxisPainter(chart,kernel,dev);
 installPriceLabelLayout(chart,kernel,dev);
 ticks[fields.build]=(distance:number,check:boolean,withData:Map<number,unknown>)=>{
  const groups=ticks[fields.groups] as Map<number,Tick[]>;
  let count=0;
  for(const rows of groups.values())count+=rows.length;
  const records:Tick[]=new Array(count);
  const buffer=kernel.tick_candidates(count),candidates=new Uint8Array(kernel.memory.buffer,buffer,count);
  for(const rows of groups.values())for(const mark of rows){
   records[mark.index]=mark;
   candidates[mark.index]=mark.weight|(check&&!withData.has(mark.index)?128:0);
  }
  const pointer=kernel.choose_ticks(distance,Boolean(ticks[fields.uniform]));
  return Array.from(new Uint32Array(kernel.memory.buffer,pointer,kernel.tick_count()),index=>records[index]);
 };
}

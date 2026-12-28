import {addMarketSeries} from './seriesPane';
import {seriesPreset} from './seriesPresets';
import {registerMagnetSource} from './crosshairMagnet';
import {
 type IChartApi,type ISeriesApi,type ICustomSeriesPaneView,
 type CustomSeriesOptions,type HistogramStyleOptions,type HistogramData,type WhitespaceData,type Time,
 type HistogramSeriesPartialOptions,type LineSeriesPartialOptions,type PaneRendererCustomData,
} from 'lightweight-charts';

import {addIndicatorLine} from './indicatorLine';

type Options=CustomSeriesOptions & HistogramStyleOptions;
type Input=HistogramData<Time>&{span?:number;forecastTotal?:number};
type Engine={
 bar_x(width:number,spacing:number,right:number,index:number):number;
 histogram_begin(spacing:number,ratioX:number,ratioY:number,base:number):void;
 histogram_bar(index:number,time:number,x:number,y:number):void;
 histogram_draw():void;
};

export function addIndicatorPlot(chart:IChartApi,module:WebAssembly.Module,histogram:boolean,
 options:HistogramSeriesPartialOptions & LineSeriesPartialOptions,pane:number,opacity=1):ISeriesApi<any>{
 if(!histogram)return addIndicatorLine(chart,module,options,pane);
 let pixelSpacing=0;
 let forecastEdge:{index:number;actual:number;total:number;stroke:number}|undefined;
 let data:PaneRendererCustomData<Time,Input>,style:Options,ctx:CanvasRenderingContext2D|undefined;
 const engine=new WebAssembly.Instance(module,{canvas:{
  label(){},
  rect(index:number,x:number,y:number,w:number,h:number){
   if(!ctx)return;
   // A confirmed higher-period column ends at its last small candle.
   const extra=Math.round(((data.bars[index].originalData.span??1)-1)*pixelSpacing);
   ctx.fillStyle=data.bars[index].barColor||style.color;
   ctx.fillRect(x-extra,y,w+extra,h);
   if(forecastEdge?.index===index){
    const {actual,total,stroke}=forecastEdge;
    if(Math.abs(actual-total)<stroke)return;
    ctx.save();
    ctx.strokeStyle=ctx.fillStyle;
    ctx.lineWidth=stroke;
    ctx.setLineDash([2*stroke,2*stroke]);
    ctx.strokeRect(x+stroke/2,total,Math.max(0,w-stroke),actual-total);
    ctx.restore();
   }
  }
 }}).exports as unknown as Engine;
 const view:ICustomSeriesPaneView<Time,Input,Options>={
  defaultOptions:()=>seriesPreset(module,'histogram'),
  priceValueBuilder:bar=>bar.forecastTotal===undefined?[options.base??0,bar.value]:[options.base??0,bar.forecastTotal,bar.value],
  isWhitespace:(bar):bar is WhitespaceData<Time>=>!('value' in bar)||bar.value===undefined,
  update(next,appearance){data=next;style=appearance},
  renderer:()=>({draw(target,priceToY){
   const scale=chart.timeScale(),logical=scale.getVisibleLogicalRange(),range=data.visibleRange;
   const base=priceToY(style.base);
   if(!range||!logical||base===null)return;
   // Built-in histograms also include the bars just outside the logical range.
   // Their rounded edges can affect the first and last visible columns.
   const n=data.bars.length;
   const from=range.from>0 && range.from<n ? range.from-1 : range.from;
   const to=range.to>0 && range.to<n ? range.to+1 : range.to;
   const width=chart.paneSize().width;
   target.useBitmapCoordinateSpace(({context,horizontalPixelRatio,verticalPixelRatio})=>{
    ctx=context;pixelSpacing=data.barSpacing*horizontalPixelRatio;
    forecastEdge=undefined;
    const alpha=context.globalAlpha;
    try{
     if(opacity!==1)context.globalAlpha=alpha*opacity;
     engine.histogram_begin(data.barSpacing,horizontalPixelRatio,verticalPixelRatio,base);
     for(let i=from;i<to;i++){
      const bar=data.bars[i],y=priceToY(bar.originalData.value);
      if(y!==null&&bar.originalData.forecastTotal!==undefined){
       const top=priceToY(bar.originalData.forecastTotal);
       if(top!==null)forecastEdge={index:i,actual:Math.round(y*verticalPixelRatio),
        total:Math.round(top*verticalPixelRatio),stroke:Math.max(1,Math.round(horizontalPixelRatio))};
      }
      if(y!==null)engine.histogram_bar(i,bar.time,engine.bar_x(width,data.barSpacing,logical.to,bar.time),y);
     }
     engine.histogram_draw();
    }finally{if(opacity!==1)context.globalAlpha=alpha;ctx=undefined}
   });
  }}),
 };
 return registerMagnetSource(addMarketSeries(chart,'histogram',view,options,pane),'histogram');
}


type PackedSample=Input & {points:{value:number;color?:string}[]};

// Draw all samples inside their parent candle without inserting extra times
// into the price chart. Include every point in the visible price range.
export function addPackedPlot(chart:IChartApi,module:WebAssembly.Module,histogram:boolean,
 options:LineSeriesPartialOptions,pane:number,opacity=1){
 let data:PaneRendererCustomData<Time,PackedSample>;
 const view:ICustomSeriesPaneView<Time,PackedSample,Options>={
  defaultOptions:()=>seriesPreset(module,'histogram'),
  priceValueBuilder:bar=>{
   const values=bar.points.map(point=>point.value);
   return histogram?[0,...values]:values;
  },
  isWhitespace:(bar):bar is WhitespaceData<Time>=>!('points' in bar),
  update(next){data=next},
  renderer:()=>({draw(target,priceToY){
   const zero=priceToY(0);
   if(!data.visibleRange||zero===null)return;
   target.useMediaCoordinateSpace(({context})=>{
    context.save();
    context.lineWidth=options.lineWidth??2;
    context.strokeStyle=options.color??'#8ccaff';
    if(options.lineStyle===2)context.setLineDash([6,4]);
    if(histogram)context.globalAlpha*=opacity;
    context.beginPath();
    for(const bar of data.bars){
     const points=bar.originalData.points;
     const width=data.barSpacing/points.length;
     for(const [i,point] of points.entries()){
      const x=bar.x-data.barSpacing/2+width*(i+.5);
      const y=priceToY(point.value);
      if(y===null)continue;
      if(histogram){
       context.fillStyle=point.color??bar.barColor;
       context.fillRect(x-width*.43,zero,width*.86,y-zero);
      }else context.lineTo(x,y);
     }
    }
    if(!histogram)context.stroke();
    context.restore();
   });
  }}),
 };
 return addMarketSeries(chart,'histogram',view,{color:options.color,lastValueVisible:false,priceLineVisible:false},pane);
}

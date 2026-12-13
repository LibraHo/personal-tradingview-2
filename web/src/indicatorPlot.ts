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
type Input=HistogramData<Time>&{span?:number};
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
 let data:PaneRendererCustomData<Time,Input>,style:Options,ctx:CanvasRenderingContext2D|undefined;
 const engine=new WebAssembly.Instance(module,{canvas:{
  label(){},
  rect(index:number,x:number,y:number,w:number,h:number){
   if(!ctx)return;
   // A confirmed higher-period column ends at its last small candle.
   const extra=Math.round(((data.bars[index].originalData.span??1)-1)*pixelSpacing);
   ctx.fillStyle=data.bars[index].barColor||style.color;
   ctx.fillRect(x-extra,y,w+extra,h);
  }
 }}).exports as unknown as Engine;
 const view:ICustomSeriesPaneView<Time,Input,Options>={
  defaultOptions:()=>seriesPreset(module,'histogram'),
  priceValueBuilder:bar=>[options.base??0,bar.value],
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
    const alpha=context.globalAlpha;
    try{
     if(opacity!==1)context.globalAlpha=alpha*opacity;
     engine.histogram_begin(data.barSpacing,horizontalPixelRatio,verticalPixelRatio,base);
     for(let i=from;i<to;i++){
      const bar=data.bars[i],y=priceToY(bar.originalData.value);
      if(y!==null)engine.histogram_bar(i,bar.time,engine.bar_x(width,data.barSpacing,logical.to,bar.time),y);
     }
     engine.histogram_draw();
    }finally{if(opacity!==1)context.globalAlpha=alpha;ctx=undefined}
   });
  }}),
 };
 return registerMagnetSource(addMarketSeries(chart,'histogram',view,options,pane),'histogram');
}

import type {ISeriesPrimitive,Time,SeriesAttachedParameter,UTCTimestamp} from 'lightweight-charts';
import type {Bar} from '../../src/indicators';

/** Short leaders at the visible candles, with no price-axis lines or autoscale changes. */
export function visibleExtremeLabels(bars:Bar[]):ISeriesPrimitive<Time>{
 let attached:SeriesAttachedParameter<Time>|null=null;
 const view={zOrder:()=>'top' as const,renderer:()=>({draw:(target:any)=>{
  if(!attached)return;const {chart,series}=attached,range=chart.timeScale().getVisibleRange();
  if(!range||typeof range.from!=='number'||typeof range.to!=='number')return;
  target.useMediaCoordinateSpace(({context:ctx,mediaSize}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
   const top=series.coordinateToPrice(0),bottom=series.coordinateToPrice(mediaSize.height);if(top===null||bottom===null)return;
   const visibleBars=bars.filter(bar=>{if(bar.time<Number(range.from)||bar.time>Number(range.to))return false;const x=chart.timeScale().timeToCoordinate(bar.time as UTCTimestamp);return x!==null&&x>=0&&x<=mediaSize.width});
   const extremes=visiblePriceVertices(visibleBars,Number(range.from),Number(range.to),top,bottom);
   const background=chart.options?.().layout.background;
   const light=background&&'color' in background&&background.color==='#ffffff';
   ctx.save();ctx.font='11px system-ui';ctx.textBaseline='middle';
   for(const high of [true,false]){
    const point=high?extremes.high:extremes.low;if(!point)continue;const price=point.price;
    const x=chart.timeScale().timeToCoordinate(point.time as UTCTimestamp),y=series.priceToCoordinate(price);if(x===null||y===null||x<0||x>mediaSize.width||y<0||y>mediaSize.height)continue;
    const text=price.toFixed(price<1?4:2),width=ctx.measureText(text).width;
    const dir=x+width+34<mediaSize.width?1:-1,dy=high?-15:15,labelY=Math.max(9,Math.min(mediaSize.height-9,y+dy));
    ctx.strokeStyle=high?(light?'#8c570d':'#d9b36b'):(light?'#285c8f':'#8cb5dc');ctx.fillStyle=ctx.strokeStyle;ctx.lineWidth=1;ctx.setLineDash([]);ctx.beginPath();ctx.moveTo(x,y);ctx.lineTo(x+dir*10,labelY);ctx.lineTo(x+dir*22,labelY);ctx.stroke();
    ctx.textAlign=dir===1?'left':'right';ctx.fillText(text,x+dir*26,labelY);
   }ctx.restore();
  });
 }})};
 return {attached:p=>{attached=p;p.requestUpdate()},detached:()=>{attached=null},paneViews:()=>[view]};
}

/** Only actual wick endpoints inside BOTH visible axes are candidates. */
export function visiblePriceVertices(bars:Pick<Bar,'time'|'high'|'low'>[],from:number,to:number,priceA:number,priceB:number){
 const lower=Math.min(priceA,priceB),upper=Math.max(priceA,priceB);
 let high:{time:number;price:number}|null=null,low:{time:number;price:number}|null=null;
 for(const bar of bars){
  if(bar.time<from||bar.time>to)continue;
  if(Number.isFinite(bar.high)&&bar.high>=lower&&bar.high<=upper&&(!high||bar.high>high.price))high={time:bar.time,price:bar.high};
  if(Number.isFinite(bar.low)&&bar.low>=lower&&bar.low<=upper&&(!low||bar.low<low.price))low={time:bar.time,price:bar.low};
 }
 return {high,low};
}

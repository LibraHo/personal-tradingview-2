import type {ISeriesPrimitive,Time,SeriesAttachedParameter,UTCTimestamp} from 'lightweight-charts';
import type {Bar} from './indicators';

// The canvas renderer knows the actual text width and leader direction.
type LabelBox={left:number;right:number;top:number;bottom:number};
export const extremeBoxes=new WeakMap<object,LabelBox[]>();

export type ExtremeGeometry = {
 extremes_begin(top:number,bottom:number,width:number):void;
 extremes_bar(index:number,x:number,high:number,low:number):void;
 extreme_index(high:boolean):number;
 extreme_label_direction(x:number,textWidth:number,width:number):number;
 extreme_label_y(y:number,height:number,high:boolean):number;
};

/** Short leaders at the visible candles, with no price-axis lines or autoscale changes. */
export function visibleExtremeLabels(bars:Bar[],geometry:ExtremeGeometry,digits=2):ISeriesPrimitive<Time>{
 let attached:SeriesAttachedParameter<Time>|null=null;
 const view={zOrder:()=>'top' as const,renderer:()=>({draw:(target:any)=>{
  if(!attached)return;const {chart,series}=attached,range=chart.timeScale().getVisibleRange();
  const boxes:LabelBox[]=[];
  extremeBoxes.set(series,boxes);
  if(!range||typeof range.from!=='number'||typeof range.to!=='number')return;
  target.useMediaCoordinateSpace(({context:ctx,mediaSize}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
   const top=series.coordinateToPrice(0),bottom=series.coordinateToPrice(mediaSize.height);if(top===null||bottom===null)return;
   geometry.extremes_begin(top,bottom,mediaSize.width);
   for(let i=0;i<bars.length;i++){
    const bar=bars[i];
    if(bar.time<Number(range.from)||bar.time>Number(range.to))continue;
    const x=chart.timeScale().timeToCoordinate(bar.time as UTCTimestamp);
    geometry.extremes_bar(i,x??NaN,bar.high,bar.low);
   }
   const background=chart.options?.().layout.background;
   const light=background&&'color' in background&&background.color==='#ffffff';
   ctx.save();ctx.font='11px system-ui';ctx.textBaseline='middle';
   for(const high of [true,false]){
    const point=bars[geometry.extreme_index(high)];if(!point)continue;const price=high?point.high:point.low;
    const x=chart.timeScale().timeToCoordinate(point.time as UTCTimestamp),y=series.priceToCoordinate(price);if(x===null||y===null||x<0||x>mediaSize.width||y<0||y>mediaSize.height)continue;
    const text=price.toFixed(digits===3?3:price<1?4:2),width=ctx.measureText(text).width;
    const dir=geometry.extreme_label_direction(x,width,mediaSize.width),labelY=geometry.extreme_label_y(y,mediaSize.height,high);
    const edge=x+dir*(26+width);
    boxes.push({left:Math.min(x,edge),right:Math.max(x,edge),top:Math.min(y,labelY)-7,bottom:Math.max(y,labelY)+7});
    ctx.strokeStyle=high?(light?'#8c570d':'#d9b36b'):(light?'#285c8f':'#8cb5dc');ctx.fillStyle=ctx.strokeStyle;ctx.lineWidth=1;ctx.setLineDash([]);ctx.beginPath();ctx.moveTo(x,y);ctx.lineTo(x+dir*10,labelY);ctx.lineTo(x+dir*22,labelY);ctx.stroke();
    ctx.textAlign=dir===1?'left':'right';ctx.fillText(text,x+dir*26,labelY);
   }ctx.restore();
  });
 }})};
 return {attached:p=>{attached=p;p.requestUpdate()},detached:()=>{if(attached)extremeBoxes.delete(attached.series);attached=null},paneViews:()=>[view]};
}

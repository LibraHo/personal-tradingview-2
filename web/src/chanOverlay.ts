import type {ISeriesPrimitive,SeriesAttachedParameter,Time,UTCTimestamp} from 'lightweight-charts';
import type {CanvasRenderingTarget2D} from 'fancy-canvas';
import type {Evidence} from './StructurePanel';

export function chanOverlay(data:Evidence):ISeriesPrimitive<Time>{
 let host:SeriesAttachedParameter<Time>|undefined;
 const view={zOrder:()=>'normal' as const,renderer:()=>({draw(target:CanvasRenderingTarget2D){
  if(!host)return;
  const {chart,series}=host;
  const x=(t:number)=>chart.timeScale().timeToCoordinate(t as UTCTimestamp);
  const y=(p:number)=>series.priceToCoordinate(p);
  target.useMediaCoordinateSpace(({context:c})=>{
   c.save();
   c.fillStyle='rgba(128,105,195,.13)';
   for(const zone of data.platforms){
    const left=x(zone.start),right=x(zone.end),top=y(zone.high),bottom=y(zone.low);
    if(left!==null&&right!==null&&top!==null&&bottom!==null)c.fillRect(left,top,right-left,bottom-top);
   }
   c.strokeStyle='#638ac3';c.lineWidth=1.25;
   for(const [path,dash] of [[data.strokes,[]],[data.tail??[],[3,4]]] as const){
    c.setLineDash([...dash]);c.beginPath();let active=false;
    for(const [time,price] of path){
     const px=x(time),py=y(price);
     if(px===null||py===null){active=false;continue}
     if(active)c.lineTo(px,py);else c.moveTo(px,py);
     active=true;
    }
    c.stroke();
   }
   c.fillStyle='#ae5189';c.font='11px system-ui';
   for(const d of data.divergence?.history??[]){
    if(d.state!=='candidate'||data.stale)continue;
    const px=x(d.pivot),py=y(d.price);
    if(px!==null&&py!==null)c.fillText(d.trend?'趋势背驰':'盘整背驰',px+3,py+(d.side==='top'?-6:13));
   }
   c.restore();
  });
 }})};
 return {attached(p){host=p},detached(){host=undefined},paneViews:()=>[view]};
}

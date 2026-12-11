import {fibPrices,type DrawingSelection,type DrawingKind,type HorizontalDrawing,type TrendDrawing,type FibDrawing,type MeasureDrawing} from '../../src/drawingTools';
export function hitTestDrawing(point:{x:number;y:number},horizontal:HorizontalDrawing[],trends:TrendDrawing[],fibos:FibDrawing[],priceToY:(price:number)=>number|null,timeToX:(time:number)=>number|null,measures:MeasureDrawing[]=[]):DrawingSelection|null {
 const hits:(DrawingSelection&{distance:number})[]=[];
 for(const line of measures){
  if(line.visible===false)continue;
  const [a,b]=line.points;
  const x1=timeToX(a.time),x2=timeToX(b.time),y1=priceToY(a.price),y2=priceToY(b.price);
  if(x1===null||x2===null||y1===null||y2===null)continue;
  const dx=Math.max(0,Math.min(x1,x2)-point.x,point.x-Math.max(x1,x2));
  const dy=Math.max(0,Math.min(y1,y2)-point.y,point.y-Math.max(y1,y2));
  const distance=Math.hypot(dx,dy);
  if(distance<=10)hits.push({kind:'measure',id:line.id,distance});
 }
 const horizontalHit=(price:number,kind:DrawingKind,id:string)=>{const y=priceToY(price);if(y!==null&&Number.isFinite(y)&&Math.abs(y-point.y)<=10)hits.push({kind,id,distance:Math.abs(y-point.y)})};
 for(const line of horizontal)if(line.visible!==false)horizontalHit(line.price,'horizontal',line.id);
 for(const line of trends){
  if(line.visible===false||line.points.length!==2)continue;
  const [a,b]=[...line.points].sort((a,b)=>a.time-b.time),x1=timeToX(a.time),x2=timeToX(b.time),y1=priceToY(a.price),y2=priceToY(b.price);
  if(x1===null||x2===null||y1===null||y2===null)continue;
  const dx=x2-x1,dy=y2-y1,length=dx*dx+dy*dy;if(!length)continue;
  const projection=((point.x-x1)*dx+(point.y-y1)*dy)/length;
  const t=Math.max(line.extend==='left'||line.extend==='both'?-Infinity:0,Math.min(line.extend==='right'||line.extend==='both'?Infinity:1,projection));
  const distance=Math.hypot(point.x-(x1+t*dx),point.y-(y1+t*dy));
  if(distance<=10)hits.push({kind:'trend',id:line.id,distance});
 }
 for(const fib of fibos)if(fib.visible!==false&&fib.id)for(const level of fibPrices(fib))horizontalHit(level.price,'fib',fib.id);
 hits.sort((a,b)=>a.distance-b.distance);return hits.length?{kind:hits[0].kind,id:hits[0].id}:null;
}

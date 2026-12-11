import type {DrawingPoint,TrendDrawing} from './drawingTools';
export type TimeSample={time:number;x:number};

export type DrawingGeometry={
 memory:WebAssembly.Memory;
 measure_rows(horizontal:boolean,width:number,full:number,dates:number):number;
 measure_visible(ax:number,ay:number,bx:number,by:number,width:number,height:number):boolean;
 measure_box(horizontal:boolean,ax:number,ay:number,bx:number,by:number,width:number,height:number,textWidth:number,rows:number):number;
 drawing_x(time:number,ta:number,xa:number,tb:number,xb:number,step:number,spacing:number):number;
 drawing_time(x:number,ta:number,xa:number,tb:number,xb:number,step:number,spacing:number):number;
 valid_endpoint(time:number,price:number,otherTime:number):boolean;
 endpoint_hit(x:number,y:number,ax:number,ay:number,bx:number,by:number):number;
 nearer_drawing(distance:number,best:number):boolean;
 level_distance(y:number,level:number):number;
 ray_y(x:number,ax:number,ay:number,bx:number,by:number):number;
 ray_distance(x:number,y:number,ax:number,ay:number,bx:number,by:number,left:boolean,right:boolean):number;
 measure_distance(x:number,y:number,ax:number,ay:number,bx:number,by:number):number;
};

function bracket(samples:TimeSample[],key:keyof TimeSample,value:number){
 let lo=0,hi=samples.length-1;
 while(hi-lo>1){
  const mid=(lo+hi)>>1;
  if(samples[mid][key]<=value)lo=mid;else hi=mid;
 }
 return [samples[lo],samples[hi]];
}

export function projectDrawingTime(geometry:DrawingGeometry,time:number,samples:TimeSample[],step:number,spacing:number):number|null{
 if(!samples.length||!Number.isFinite(time))return null;
 const [a,b]=bracket(samples,'time',time);
 return geometry.drawing_x(time,a.time,a.x,b.time,b.x,step,spacing);
}
export function drawingTimeAtX(geometry:DrawingGeometry,x:number,samples:TimeSample[],step:number,spacing:number):number|null{
 if(!samples.length||!Number.isFinite(x))return null;
 const [a,b]=bracket(samples,'x',x);
 return geometry.drawing_time(x,a.time,a.x,b.time,b.x,step,spacing);
}
export function moveTrendEndpoint(geometry:DrawingGeometry,line:TrendDrawing,index:number,point:DrawingPoint):TrendDrawing{
 if((index!==0&&index!==1)||line.points.length!==2||!geometry.valid_endpoint(point.time,point.price,line.points[1-index].time))return line;
 return {...line,points:line.points.map((p,i)=>i===index?point:p)};
}
export function hitTestTrendEndpoint(geometry:DrawingGeometry,point:{x:number;y:number},line:TrendDrawing,priceToY:(price:number)=>number|null,timeToX:(time:number)=>number|null):number|null{
 const [a,b]=line.points;
 const i=geometry.endpoint_hit(point.x,point.y,a?timeToX(a.time)??NaN:NaN,a?priceToY(a.price)??NaN:NaN,
  b?timeToX(b.time)??NaN:NaN,b?priceToY(b.price)??NaN:NaN);
 return i<0?null:i;
}

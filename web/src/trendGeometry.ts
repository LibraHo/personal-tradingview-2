import type {DrawingPoint,TrendDrawing} from './drawingTools';
export type TimeSample={time:number;x:number};

export type DrawingGeometry={
 memory:WebAssembly.Memory;
 measure_rows(horizontal:boolean,width:number,full:number,dates:number):number;
 measure_commands(ax:number,ay:number,bx:number,by:number,width:number,height:number,horizontal:boolean,selected:boolean,lineWidth:number,lineStyle:number):number;
 measure_box(horizontal:boolean,ax:number,ay:number,bx:number,by:number,width:number,height:number,textWidth:number,rows:number):number;
 drawing_grid_begin(size:number,target:number):number;
 drawing_grid_sample(value:number):number;
 drawing_grid_end():void;
 drawing_x(time:number,ta:number,xa:number,tb:number,xb:number,step:number,spacing:number):number;
 drawing_interpolate(time:number,ta:number,xa:number,tb:number,xb:number):number;
 drawing_time(x:number,ta:number,xa:number,tb:number,xb:number,step:number,spacing:number):number;
 valid_endpoint(time:number,price:number,otherTime:number):boolean;
 endpoint_hit(x:number,y:number,ax:number,ay:number,bx:number,by:number):number;
 nearer_drawing(distance:number,best:number):boolean;
 level_distance(y:number,level:number):number;
 trend_commands(x1:number,y1:number,x2:number,y2:number,width:number,height:number,left:boolean,right:boolean,selected:boolean,lineWidth:number,lineStyle:number):number;
 trend_command_buffer():number;
 ray_y(x:number,ax:number,ay:number,bx:number,by:number):number;
 ray_distance(x:number,y:number,ax:number,ay:number,bx:number,by:number,left:boolean,right:boolean):number;
 measure_distance(x:number,y:number,ax:number,ay:number,bx:number,by:number):number;
};

export function drawingBracket(geometry:DrawingGeometry,size:number,target:number,sample:(index:number)=>number){
 let probe=geometry.drawing_grid_begin(size,target);
 try{
  while(probe>=0)probe=geometry.drawing_grid_sample(sample(probe));
  const low=-1-probe;
  return [low,Math.min(low+1,size-1)] as const;
 }finally{geometry.drawing_grid_end()}
}

export function projectDrawingTime(geometry:DrawingGeometry,time:number,samples:TimeSample[],step:number,spacing:number):number|null{
 if(!samples.length||!Number.isFinite(time))return null;
 const first=samples[0],last=samples[samples.length-1];
 const edge=time<=first.time?first:time>=last.time?last:null;
 if(edge)return geometry.drawing_x(time,edge.time,edge.x,edge.time,edge.x,step,spacing);
 const [i,j]=drawingBracket(geometry,samples.length,time,index=>samples[index].time);
 const a=samples[i],b=samples[j];
 return geometry.drawing_interpolate(time,a.time,a.x,b.time,b.x);
}
export function drawingTimeAtX(geometry:DrawingGeometry,x:number,samples:TimeSample[],step:number,spacing:number):number|null{
 if(!samples.length||!Number.isFinite(x))return null;
 const first=samples[0],last=samples[samples.length-1];
 const edge=x<first.x?first:x>last.x?last:null;
 if(edge)return geometry.drawing_time(x,edge.time,edge.x,edge.time,edge.x,step,spacing);
 const [i,j]=drawingBracket(geometry,samples.length,x,index=>samples[index].x);
 const a=samples[i],b=samples[j];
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

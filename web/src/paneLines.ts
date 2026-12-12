import type {CanvasRenderingTarget2D as Target,BitmapCoordinatesRenderingScope as Scope} from 'fancy-canvas';
import type {plotGeometry} from './plotGeometry';

type Kernel=ReturnType<typeof plotGeometry>;
type Host=Record<string,any>;
const development={
 options:'_internal_options',time:'_internal_timeScale',price:'_internal_defaultPriceScale',marks:'_internal_marks',
 coord:'_internal_coord',crosshair:'_internal_crosshairSource',visible:'_internal_visible',owner:'_private__pane',
 x:'_internal_appliedX',y:'_internal_appliedY',index:'_internal_appliedIndex',ordered:'_internal_orderedSeries',
 marker:'_internal_markerDataAtIndex',first:'_internal_firstValue',scale:'_internal_priceScale',
 toY:'_internal_priceToCoordinate',value:'_internal_value',level:'_internal_price',radius:'_internal_radius',
 border:'_internal_borderColor',width:'_internal_borderWidth',fill:'_internal_backgroundColor',
 background:'_internal_backgroundColorAtYPercentFromTop',height:'_internal_height',toX:'_internal_indexToCoordinate',
};
const production:typeof development={
 options:'N',time:'Et',price:'kn',marks:'zl',coord:'Vl',crosshair:'Vd',visible:'It',owner:'yt',x:'ni',y:'si',
 index:'Bt',ordered:'Vt',marker:'At',first:'Lt',scale:'Ft',toY:'Nt',value:'Wt',level:'Mt',radius:'ft',
 border:'Ht',width:'Ot',fill:'zt',background:'Ut',height:'$t',toX:'jt',
};

function paint(kernel:Kernel,scope:Scope,grid:boolean,vertical:boolean,width:number,color:string,
 style:number,count:number,position:(i:number)=>number) {
 const {context,bitmapSize,horizontalPixelRatio,verticalPixelRatio}=scope;
 const ratio=vertical?horizontalPixelRatio:verticalPixelRatio;
 const input=kernel.pane_line_positions(count);
 const values=new Float64Array(kernel.memory.buffer,input,count);
 for(let i=0;i<count;i++)values[i]=position(i);
 const ptr=kernel.pane_line_stroke(grid,ratio,width,context.lineWidth,vertical?bitmapSize.height:bitmapSize.width,style);
 const length=kernel.pane_line_count();
 if(!length)return;
 const stroke=new Float64Array(kernel.memory.buffer,ptr,length+5);
 const [pixelWidth,dash,gap,start,end]=stroke;
 context.lineWidth=pixelWidth;
 context.strokeStyle=color;
 context.setLineDash(dash?[dash,gap]:[]);
 context.beginPath();
 for(let i=5;i<stroke.length;i++) {
  const pos=stroke[i];
  if(vertical){context.moveTo(pos,start);context.lineTo(pos,end)}
  else{context.moveTo(start,pos);context.lineTo(end,pos)}
 }
 context.stroke();
}

// Read settled axes at paint time. The grid and pointer have separate canvases.
export function paneLines(model:Host,kernel:Kernel,dev:boolean){
 const f=dev?development:production;
 function grid(pane:Host,target:Target){
  const config=model[f.options]().grid;
  const prices=pane[f.price]()[f.marks](),times=model[f.time]()[f.marks]()??[];
  target.useBitmapCoordinateSpace(scope=>{
   if(config.vertLines.visible)paint(kernel,scope,true,true,scope.horizontalPixelRatio,
    config.vertLines.color,config.vertLines.style,times.length,i=>times[i].coord);
   if(config.horzLines.visible)paint(kernel,scope,true,false,scope.horizontalPixelRatio,
    config.horzLines.color,config.horzLines.style,prices.length,i=>prices[i][f.coord]);
  });
 }
 function dots(pane:Host,index:number,target:Target){
  const inputs:number[]=[],fills:string[]=[],borders:string[]=[];
  for(const series of pane[f.ordered]()){
   if(!series[f.visible]())continue;
   const mark=series[f.marker](index);
   if(!mark)continue;
   const first=series[f.first]();
   if(!first)continue;
   const scale=series[f.scale](),y=scale[f.toY](mark[f.level],first[f.value]);
   inputs.push(y,mark[f.radius],mark[f.width]);
   fills.push(mark[f.fill]);
   borders.push(mark[f.border]??model[f.background](y/scale[f.height]()));
  }
  if(!fills.length)return;
  const logicalX=model[f.time]()[f.toX](index);
  target.useBitmapCoordinateSpace(({context:ctx,horizontalPixelRatio,verticalPixelRatio})=>{
   const ptr=kernel.cursor_mark_input(fills.length);
   const points=new Float64Array(kernel.memory.buffer,ptr,inputs.length);
   points.set(inputs);
   const x=kernel.cursor_mark_layout(logicalX,horizontalPixelRatio,verticalPixelRatio);
   function circle(y:number,r:number,ink:string){
    ctx.fillStyle=ink;
    ctx.beginPath();ctx.moveTo(x,y);ctx.arc(x,y,r,0,Math.PI*2);ctx.fill();
   }
   for(let i=0;i<fills.length;i++){
    const y=points[i*3],outer=points[i*3+2];
    if(outer>0)circle(y,outer,borders[i]);
    circle(y,points[i*3+1],fills[i]);
   }
  });
 }
 function cursor(pane:Host,target:Target){
  const point=model[f.crosshair](),options=model[f.options]().crosshair;
  const {vertLine,horzLine}=options;
  const mask=kernel.cursor_layers(point[f.visible](),options.mode===2,point[f.owner]===pane,vertLine.visible,horzLine.visible);
  if(mask&3)target.useBitmapCoordinateSpace(scope=>{
   scope.context.lineCap='butt';
   if(mask&1)paint(kernel,scope,false,true,vertLine.width*scope.horizontalPixelRatio,
    vertLine.color,vertLine.style,1,()=>point[f.x]());
   if(mask&2)paint(kernel,scope,false,false,horzLine.width*scope.verticalPixelRatio,
    horzLine.color,horzLine.style,1,()=>point[f.y]());
  });
  if(mask&4)dots(pane,point[f.index](),target);
 }
 return {grid,cursor};
}

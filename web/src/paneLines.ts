import {installPriceTicks} from './priceAxis';
import {version,type IChartApi} from 'lightweight-charts';
import {plotGeometry} from './plotGeometry';

type Scope = {
 context: CanvasRenderingContext2D;
 bitmapSize: {width:number;height:number};
 horizontalPixelRatio: number;
 verticalPixelRatio: number;
};
type Kernel = ReturnType<typeof plotGeometry>;
type Mark = Record<string,number>;
type GridFrame = Record<string, Mark[]|string|number|boolean>;
type CrosshairFrame = Record<string, number|Record<string,number|string|boolean>>;
type GridRenderer = Record<string, GridFrame|((scope:Scope)=>void)>;
type CrosshairRenderer = Record<string, CrosshairFrame|((scope:Scope)=>void)>;
type GridView = Record<string,GridRenderer>;
type PaneGrid = Record<string,()=>GridView>;
type Pane = Record<string,()=>PaneGrid>;
type Crosshair = Record<string,(pane:Pane)=>Record<string,CrosshairRenderer>[]>;
type Model = Record<string, (()=>Pane[]) | ((index?:number)=>Pane) | (()=>Crosshair)>;

// Version-specific bridge to pane bitmap views. Each chart owns the hooked
// instances. The host still controls pane life cycle, z-order and snapping.
const development = {
 model:'_private__model', panes:'_internal_panes', add:'_private__addPane', grid:'_internal_grid',
 gridView:'_internal_paneView', crosshair:'_internal_crosshairSource', views:'_internal_paneViews',
 renderer:'_private__renderer', draw:'_internal__drawImpl', data:'_private__data',
 vertical:'_internal_vertLine', horizontal:'_internal_horzLine', visible:'_internal_visible',
 width:'_internal_lineWidth', color:'_internal_color', style:'_internal_lineStyle',
 x:'_internal_x', y:'_internal_y', coord:'_internal_coord', timeMarks:'_internal_timeMarks', priceMarks:'_internal_priceMarks',
 vertVisible:'_internal_vertLinesVisible', horzVisible:'_internal_horzLinesVisible',
 vertStyle:'_internal_vertLineStyle', horzStyle:'_internal_horzLineStyle',
 vertColor:'_internal_vertLinesColor', horzColor:'_internal_horzLinesColor',
};
const production:typeof development = {
 model:'sn', panes:'Gn', add:'cf', grid:'wu', gridView:'wr', crosshair:'Vd', views:'jn',
 renderer:'Xt', draw:'et', data:'qt', vertical:'Yt', horizontal:'Kt', visible:'It',
 width:'ct', color:'R', style:'Gt', x:'_t', y:'ut', coord:'Vl', timeMarks:'Il', priceMarks:'Ll',
 vertVisible:'Tl', horzVisible:'Bl', vertStyle:'Dl', horzStyle:'Al', vertColor:'Rl', horzColor:'El',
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

export function installPaneLines(chart:IChartApi,module:WebAssembly.Module) {
 const scale=chart.timeScale();
 const f=development.model in scale?development:production;
 const model=(scale as unknown as Record<string,Model>)[f.model];
 if(version()!=='5.2.1'||typeof model?.[f.add]!=='function')throw Error('Unsupported pane host '+version());
 const kernel=plotGeometry(module);
 const crosshair=model[f.crosshair]() as Crosshair;

 function install(pane:Pane) {
  installPriceTicks(pane,kernel,f===development);
  const grid=pane[f.grid]()[f.gridView]()[f.renderer];
  const cursor=crosshair[f.views](pane)[0][f.renderer];
  if(typeof grid?.[f.draw]!=='function'||typeof cursor?.[f.draw]!=='function')throw Error('Unsupported pane renderer layout');
  grid[f.draw]=(scope:Scope)=>{
   const data=grid[f.data] as GridFrame;
   if(!data)return;
   for(const vertical of [true,false]){
    if(!data[vertical?f.vertVisible:f.horzVisible])continue;
    const marks=data[vertical?f.timeMarks:f.priceMarks] as Mark[];
    paint(kernel,scope,true,vertical,scope.horizontalPixelRatio,String(data[vertical?f.vertColor:f.horzColor]),
     Number(data[vertical?f.vertStyle:f.horzStyle]),marks.length,i=>marks[i][f.coord]);
   }
  };
  cursor[f.draw]=(scope:Scope)=>{
   const data=cursor[f.data] as CrosshairFrame;
   if(!data)return;
   scope.context.lineCap='butt';
   for(const vertical of [true,false]){
    const line=data[vertical?f.vertical:f.horizontal] as Record<string,number|string|boolean>;
    if(!line[f.visible])continue;
    const ratio=vertical?scope.horizontalPixelRatio:scope.verticalPixelRatio;
    paint(kernel,scope,false,vertical,Number(line[f.width])*ratio,String(line[f.color]),
     Number(line[f.style]),1,()=>Number(data[vertical?f.x:f.y]));
   }
  };
  return pane;
 }
 for(const pane of model[f.panes]() as Pane[])install(pane);
 const add=model[f.add] as (index?:number)=>Pane;
 model[f.add]=(index?:number)=>install(add.call(model,index));
}

import {version,type IChartApi} from 'lightweight-charts';
import {plotGeometry} from './plotGeometry';

type Scope = {
 context: CanvasRenderingContext2D;
 bitmapSize: {width:number;height:number};
 horizontalPixelRatio: number;
 verticalPixelRatio: number;
};
type Kernel = ReturnType<typeof plotGeometry>;
type Host = Record<string,any>;
type CrosshairFrame = Record<string, number|Record<string,number|string|boolean>>;
type CrosshairRenderer = Record<string, CrosshairFrame|((scope:Scope)=>void)>;
type Pane = Host;
type Crosshair = Record<string,(pane:Pane)=>Record<string,CrosshairRenderer>[]>;
type Model = Record<string, (()=>Pane[]) | ((index?:number)=>Pane) | (()=>Crosshair)>;

// Each pane reads the current axes at draw time, after layout has settled.
const development = {
 model:'_private__model', panes:'_internal_panes', add:'_private__addPane', grid:'_internal_grid',
 gridView:'_internal_paneView', crosshair:'_internal_crosshairSource', views:'_internal_paneViews',
 renderer:'_private__renderer', draw:'_internal__drawImpl', data:'_private__data',
 vertical:'_internal_vertLine', horizontal:'_internal_horzLine', visible:'_internal_visible',
 width:'_internal_lineWidth', color:'_internal_color', style:'_internal_lineStyle',
 x:'_internal_x', y:'_internal_y', coord:'_internal_coord', options:'_internal_options', time:'_internal_timeScale',
 price:'_internal_defaultPriceScale', marks:'_internal_marks', redraw:'_internal_update', paint:'_internal_draw', view:'_internal_renderer',
};
const production:typeof development = {
 model:'sn', panes:'Gn', add:'cf', grid:'wu', gridView:'wr', crosshair:'Vd', views:'jn',
 renderer:'Xt', draw:'et', data:'qt', vertical:'Yt', horizontal:'Kt', visible:'It',
 width:'ct', color:'R', style:'Gt', x:'_t', y:'ut', coord:'Vl', options:'N', time:'Et', price:'kn', marks:'zl',
 redraw:'Pt', paint:'st', view:'Tt',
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

export function installPaneGrid(pane:Pane,chartModel:Host,kernel:Kernel,dev:boolean){
 const f=dev?development:production;
  const renderer={
   [f.paint](target:{useBitmapCoordinateSpace(fn:(scope:Scope)=>void):void}){
    const config=chartModel[f.options]().grid;
    const prices=pane[f.price]()[f.marks](),times=chartModel[f.time]()[f.marks]()??[];
    target.useBitmapCoordinateSpace(scope=>{
     if(config.vertLines.visible)paint(kernel,scope,true,true,scope.horizontalPixelRatio,
      config.vertLines.color,config.vertLines.style,times.length,i=>times[i].coord);
     if(config.horzLines.visible)paint(kernel,scope,true,false,scope.horizontalPixelRatio,
      config.horzLines.color,config.horzLines.style,prices.length,i=>prices[i][f.coord]);
    });
   }
  };
  const view={[f.view]:()=>renderer,[f.redraw](){}};
  const grid={[f.gridView]:()=>view};
  pane[f.grid]=()=>grid;
}

export function installPaneLines(chart:IChartApi,module:WebAssembly.Module) {
 const scale=chart.timeScale();
 const f=development.model in scale?development:production;
 const model=(scale as unknown as Record<string,Model>)[f.model];
 if(version()!=='5.2.1'||typeof model?.[f.add]!=='function')throw Error('Unsupported pane host '+version());
 const kernel=plotGeometry(module);
 const crosshair=model[f.crosshair]() as Crosshair;

 function install(pane:Pane) {
  const cursor=crosshair[f.views](pane)[0][f.renderer];
  if(typeof cursor?.[f.draw]!=='function')throw Error('Unsupported pane renderer layout');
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

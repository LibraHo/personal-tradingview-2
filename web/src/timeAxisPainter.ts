import type {IChartApi} from 'lightweight-charts';
import type {plotGeometry} from './plotGeometry';

type Kernel = ReturnType<typeof plotGeometry>;
type Mark = {coord:number; label:string; weight:number; needAlignCoordinate:boolean};
type Bitmap = {context:CanvasRenderingContext2D; horizontalPixelRatio:number; verticalPixelRatio:number};
type Target = {
 useBitmapCoordinateSpace(draw:(scope:Bitmap)=>void):void;
 useMediaCoordinateSpace(draw:(scope:{context:CanvasRenderingContext2D})=>void):void;
};
type Host = Record<string,unknown>;
const development = {
 widget:'_private__timeAxisWidget', scale:'_private__timeScale', behavior:'_private__horzScaleBehavior',
 marks:'_internal_marks', draw:'_private__drawTickMarks', options:'_private__getRendererOptions',
 border:'_internal_borderSize', length:'_internal_tickLength', padding:'_internal_paddingTop',
 fontSize:'_internal_fontSize', cache:'_private__widthCache', measure:'_internal_measureText',
 font:'_private__baseFont', bold:'_private__baseBoldFont', text:'_private__textColor', line:'_private__lineColor',
};
const production:typeof development = {
 widget:'vM', scale:'ia', behavior:'Pu', marks:'zl', draw:'Em', options:'Gw',
 border:'S', length:'C', padding:'A', fontSize:'P', cache:'rm', measure:'Ii',
 font:'ym', bold:'iM', text:'H', line:'Qw',
};

// LWC 5.2.1 owns Canvas targets, localized labels and glyph measurement.
// Rust supplies pixel-aligned tick geometry and the text baseline/edge positions.
export function installTimeAxisPainter(chart:IChartApi,kernel:Kernel,dev:boolean) {
 const f=dev?development:production;
 const api=chart.timeScale(),host=api as unknown as Host;
 const widget=host[f.widget] as Host,scale=host[f.scale] as Host;
 const behavior=widget[f.behavior] as {maxTickMarkWeight(marks:Mark[]):number};
 if(typeof widget[f.draw]!=='function'||typeof scale[f.marks]!=='function')throw Error('Unsupported time axis painter');
 const option=(key:string)=>(widget[key] as ()=>string).call(widget);
 widget[f.draw]=(target:Target)=>{
  const marks=(scale[f.marks] as ()=>Mark[]|null).call(scale);
  if(!marks?.length)return;
  const weight=behavior.maxTickMarkWeight(marks);
  const sizes=(widget[f.options] as ()=>Record<string,number>).call(widget);
  const {borderVisible,ticksVisible,allowBoldLabels}=chart.options().timeScale;
  if(borderVisible && ticksVisible)target.useBitmapCoordinateSpace(({context:ctx,horizontalPixelRatio,verticalPixelRatio})=>{
   ctx.strokeStyle=ctx.fillStyle=option(f.line);
   const width=kernel.time_tick_width(horizontalPixelRatio);
   const height=kernel.time_tick_height(sizes[f.length],verticalPixelRatio);
   ctx.beginPath();
   for(let i=marks.length-1;i>=0;i--)ctx.rect(kernel.time_tick_x(marks[i].coord,horizontalPixelRatio),0,width,height);
   ctx.fill();
  });
  target.useMediaCoordinateSpace(({context:ctx})=>{
   const y=kernel.time_label_y(sizes[f.border],sizes[f.length],sizes[f.padding],sizes[f.fontSize]);
   const cache=widget[f.cache] as Record<string,(context:CanvasRenderingContext2D,label:string)=>number>;
   ctx.textAlign='center';
   ctx.textBaseline='middle';
   ctx.fillStyle=option(f.text);
   ctx.font=option(f.font);
   for(const major of [false,true]){
    if(major && allowBoldLabels)ctx.font=option(f.bold);
    for(const mark of marks){
     if((mark.weight>=weight)!==major)continue;
     const x=mark.needAlignCoordinate?kernel.time_label_x(mark.coord,cache[f.measure](ctx,mark.label),api.width()):mark.coord;
     ctx.fillText(mark.label,x,y);
    }
   }
  });
 };
}

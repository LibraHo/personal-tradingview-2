import {bindTextMeasurements} from './textMeasurements';
import type {IChartApi} from 'lightweight-charts';
import type {plotGeometry} from './plotGeometry';

type Kernel = ReturnType<typeof plotGeometry>;
type Mark = {coord:number; label:string; weight:number; needAlignCoordinate:boolean};
type Bitmap = {context:CanvasRenderingContext2D; horizontalPixelRatio:number; verticalPixelRatio:number};
type Target = {
 useBitmapCoordinateSpace(draw:(scope:Bitmap)=>void):void;
 useMediaCoordinateSpace<T>(draw:(scope:{context:CanvasRenderingContext2D})=>T):T;
};
type Host = Record<string,unknown>;
const development = {
 optimal:'_internal_optimalHeight',offset:'_internal_labelBottomOffset',labels:'_private__drawLabels',views:'_internal_timeAxisViews',renderer:'_internal_renderer',data:'_private__data',
 visible:'_internal_visible',label:'_internal_text',coord:'_internal_coordinate',width:'_internal_width',
 ink:'_internal_color',background:'_internal_background',tickVisible:'_internal_tickVisible',
 face:'_internal_font',margin:'_internal_paddingHorizontal',bottom:'_internal_paddingBottom',
 glyphs:'_internal_widthCache',correction:'_internal_yMidCorrection',
 widget:'_private__timeAxisWidget', scale:'_private__timeScale', behavior:'_private__horzScaleBehavior',
 marks:'_internal_marks', draw:'_private__drawTickMarks', options:'_private__getRendererOptions',
 border:'_internal_borderSize', length:'_internal_tickLength', padding:'_internal_paddingTop',
 fontSize:'_internal_fontSize', cache:'_private__widthCache', measure:'_internal_measureText',
 font:'_private__baseFont', bold:'_private__baseBoldFont', text:'_private__textColor', line:'_private__lineColor',
};
const production:typeof development = {
 optimal:'Kw',offset:'Zw',labels:'Jw',views:'dn',renderer:'Tt',data:'qt',visible:'It',label:'ri',coord:'Ei',width:'nn',
 ink:'R',background:'Z',tickVisible:'pi',face:'k',margin:'tn',bottom:'I',glyphs:'Qi',correction:'Di',
 widget:'vM', scale:'ia', behavior:'Pu', marks:'zl', draw:'Em', options:'Gw',
 border:'S', length:'C', padding:'A', fontSize:'P', cache:'rm', measure:'Ii',
 font:'ym', bold:'iM', text:'H', line:'Qw',
};

// The host provides localized labels and glyph measurement.
// Rust supplies pixel-aligned tick geometry and the text baseline/edge positions.
export function installTimeAxisPainter(chart:IChartApi,kernel:Kernel,dev:boolean) {
 const f=dev?development:production;
 const api=chart.timeScale(),host=api as unknown as Host;
 const widget=host[f.widget] as Host,scale=host[f.scale] as Host;
 const behavior=widget[f.behavior] as {maxTickMarkWeight(marks:Mark[]):number};
 if(typeof widget[f.draw]!=='function'||typeof scale[f.marks]!=='function')throw Error('Unsupported time axis painter');
 bindTextMeasurements(widget,widget[f.cache] as Host,kernel,dev);
 const rendererOptions=widget[f.options] as ()=>Host;
 widget[f.options]=()=>{
  const options=rendererOptions.call(widget);
  bindTextMeasurements(widget,options[f.glyphs] as Host,kernel,dev);
  return options;
 };
 const option=(key:string)=>(widget[key] as ()=>string).call(widget);
 widget[f.optimal]=()=>{
  const sizes=(widget[f.options] as ()=>Record<string,number>).call(widget);
  return kernel.time_axis_height(sizes[f.border],sizes[f.length],sizes[f.fontSize],sizes[f.padding],sizes[f.bottom],sizes[f.offset]);
 };
 widget[f.labels]=(sources:Host[],target:Target)=>{
  const sizes=(widget[f.options] as ()=>Host).call(widget);
  for(const source of sources){
   const views=(source[f.views] as ()=>Host[]).call(source);
   for(const view of views){
    const renderer=(view[f.renderer] as ()=>Host).call(view);
    drawTimeBadge(renderer[f.data] as Host|null,sizes,target,kernel,f);
   }
  }
 };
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

function drawTimeBadge(data:Host|null,sizes:Host,target:Target,kernel:Kernel,f:typeof development){
 if(!data||data[f.visible]===false||data[f.label]==='')return;
 const text=data[f.label] as string,font=sizes[f.face] as string;
 const cache=sizes[f.glyphs] as Record<string,(ctx:CanvasRenderingContext2D,s:string,re?:RegExp)=>number>;
 const measured=target.useMediaCoordinateSpace(({context:ctx})=>{
  ctx.font=font;
  return Math.round(cache[f.measure](ctx,text,/[1-9]/g));
 });
 if(measured<=0)return;
 let textX=0,textY=0;
 target.useBitmapCoordinateSpace(({context:ctx,horizontalPixelRatio:rx,verticalPixelRatio:ry})=>{
  const ptr=kernel.time_badge(Number(data[f.coord]),Number(data[f.width]),measured,Number(sizes[f.margin]),
   Number(sizes[f.border]),Number(sizes[f.length]),Number(sizes[f.padding]),Number(sizes[f.fontSize]),Number(sizes[f.bottom]),rx,ry);
  const [left,right,base,radius,tickX,tickWidth,tickHeight,x,y]=new Float64Array(kernel.memory.buffer,ptr,9);
  textX=x;textY=y;
  ctx.fillStyle=data[f.background] as string;
  ctx.beginPath();ctx.moveTo(left,0);ctx.lineTo(left,base-radius);
  ctx.arcTo(left,base,left+radius,base,radius);ctx.lineTo(right-radius,base);
  ctx.arcTo(right,base,right,base-radius,radius);ctx.lineTo(right,0);ctx.fill();
  if(data[f.tickVisible]){
   ctx.fillStyle=data[f.ink] as string;
   ctx.fillRect(tickX,0,tickWidth,tickHeight);
  }
 });
 target.useMediaCoordinateSpace(({context:ctx})=>{
  ctx.font=font;ctx.textAlign='left';ctx.textBaseline='middle';ctx.fillStyle=data[f.ink] as string;
  ctx.translate(textX,textY+cache[f.correction](ctx,'Apr0'));
  ctx.fillText(text,0,0);
 });
}

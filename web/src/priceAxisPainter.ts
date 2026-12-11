import {bindTextMeasurements} from './textMeasurements';
import {installPriceBadges} from './priceBadgePainter';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,unknown>;
type Mark=Record<string,number|string>;
type Bitmap={context:CanvasRenderingContext2D;bitmapSize:{width:number;height:number};horizontalPixelRatio:number;verticalPixelRatio:number};
type Target={
  useBitmapCoordinateSpace(draw:(scope:Bitmap)=>void):void;
  useMediaCoordinateSpace(draw:(scope:{context:CanvasRenderingContext2D})=>void):void;
};
const development={
  border:'_private__drawBorder',draw:'_private__drawTickMarks',size:'_private__size',scale:'_private__priceScale',
  options:'_internal_options',renderer:'_internal_rendererOptions',left:'_private__isLeft',marks:'_internal_marks',
  borderSize:'_internal_borderSize',tick:'_internal_tickLength',padding:'_internal_paddingInner',
  coord:'_internal_coord',label:'_internal_label',font:'_private__baseFont',layout:'_private__layoutOptions',
  cache:'_private__widthCache',correction:'_internal_yMidCorrection',
};
const production:typeof development={
  border:'Vm',draw:'Em',size:'nm',scale:'Ki',options:'N',renderer:'xm',left:'dm',marks:'zl',borderSize:'S',
  tick:'C',padding:'V',coord:'Vl',label:'eo',font:'ym',layout:'Ro',cache:'rm',correction:'Di',
};

export function installPriceAxisPainter(axis:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean){
  installPriceBadges(axis,kernel,dev);
  const f=dev?development:production;
  if(typeof axis[f.border]!=='function'||typeof axis[f.draw]!=='function')throw Error('Unsupported price axis painter');
  bindTextMeasurements(axis, axis[f.cache] as Host, kernel, dev);
  const renderOptions=()=>(axis[f.renderer] as ()=>Record<string,number>).call(axis);
  const options=(scale:Host)=>(scale[f.options] as ()=>{borderVisible:boolean;ticksVisible:boolean;borderColor:string;textColor?:string}).call(scale);
  function frame(count:number){
    const ptr=kernel.price_axis_frame(count);
    return new Float64Array(kernel.memory.buffer,ptr,3+count*2);
  }
  axis[f.border]=({context,bitmapSize,horizontalPixelRatio}:Bitmap)=>{
    const scale=axis[f.scale] as Host|null;
    if(!axis[f.size]||!scale)return;
    const style=options(scale);
    if(!style.borderVisible)return;
    const geometry=frame(0);
    kernel.price_axis_border(Boolean(axis[f.left]),bitmapSize.width,renderOptions()[f.borderSize],horizontalPixelRatio);
    context.fillStyle=style.borderColor;
    context.fillRect(geometry[0],0,geometry[1],bitmapSize.height);
  };
  axis[f.draw]=(target:Target)=>{
    const size=axis[f.size] as {width:number}|null,scale=axis[f.scale] as Host|null;
    if(!size||!scale)return;
    const marks=(scale[f.marks] as ()=>Mark[]).call(scale),style=options(scale),sizes=renderOptions();
    const left=Boolean(axis[f.left]),length=sizes[f.tick];
    if(style.borderVisible&&style.ticksVisible)target.useBitmapCoordinateSpace(({context,horizontalPixelRatio,verticalPixelRatio})=>{
      const pixels=frame(marks.length);
      marks.forEach((mark,i)=>{pixels[3+i*2]=Number(mark[f.coord])});
      kernel.price_axis_strokes(left,size.width,length,horizontalPixelRatio,verticalPixelRatio);
      context.fillStyle=style.borderColor;context.beginPath();
      for(let i=0;i<marks.length;i++)context.rect(pixels[0],pixels[3+i*2],pixels[1],pixels[2]);
      context.fill();
    });
    target.useMediaCoordinateSpace(({context})=>{
      context.font=(axis[f.font] as ()=>string).call(axis);
      context.fillStyle=style.textColor??(axis[f.layout] as {textColor:string}).textColor;
      context.textAlign=left?'right':'left';context.textBaseline='middle';
      const cache=axis[f.cache] as Record<string,(ctx:CanvasRenderingContext2D,text:string)=>number>;
      const pixels=frame(marks.length);
      marks.forEach((mark,i)=>{
        pixels[3+i*2]=Number(mark[f.coord]);
        pixels[4+i*2]=cache[f.correction](context,mark[f.label] as string);
      });
      kernel.price_axis_text(left,size.width,length,sizes[f.padding]);
      for(let i=marks.length-1;i>=0;i--)context.fillText(marks[i][f.label] as string,pixels[0],pixels[3+i*2]);
    });
  };
}

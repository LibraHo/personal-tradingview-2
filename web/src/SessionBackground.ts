import type {ISeriesPrimitive,Time,SeriesAttachedParameter,UTCTimestamp} from 'lightweight-charts';
import type {Bar} from './indicators';

export const sessionColors = {
 pre:'rgba(72,129,219,0.13)', post:'rgba(219,161,72,0.12)', overnight:'rgba(155,105,219,0.14)'
};
const kinds:Record<string,number>={pre:1,post:2,overnight:3};
const colors=['',sessionColors.pre,sessionColors.post,sessionColors.overnight];

type SessionEngine={
 session_begin(spacing:number,width:number,height:number):void;
 session_bar(kind:number,x:number,sameDate:boolean):void;
 session_end():void;
};

/** The host supplies shared timeline coordinates and paints Rust's clipped spans. */
export function createSessionBackground(module:WebAssembly.Module){
 let context:CanvasRenderingContext2D|null=null;
 const engine=new WebAssembly.Instance(module,{canvas:{
  label(){},
  rect(kind:number,x:number,y:number,width:number,height:number){
   if(context){context.fillStyle=colors[kind];context.fillRect(x,y,width,height)}
  }
 }}).exports as unknown as SessionEngine;
 return (bars:Bar[]):ISeriesPrimitive<Time>=>{
  let attached:SeriesAttachedParameter<Time>|null=null;
  const data=bars.map((bar,i)=>({time:bar.time as UTCTimestamp,kind:kinds[bar.session]??0,
    sameDate:i>0 && bar.session_date===bars[i-1].session_date}));
  const view={zOrder:()=>'bottom' as const,renderer:()=>({draw:(target:any)=>{
   if(!attached)return;
   const scale=attached.chart.timeScale();
   target.useMediaCoordinateSpace(({context:ctx,mediaSize}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
    ctx.save();context=ctx;
    try{
     engine.session_begin(scale.options().barSpacing,mediaSize.width,mediaSize.height);
     for(const bar of data){
      const x=bar.kind?scale.timeToCoordinate(bar.time):null;
      engine.session_bar(bar.kind,x??NaN,bar.sameDate);
     }
     engine.session_end();
    }finally{context=null;ctx.restore()}
   });
  }})};
  return {attached:p=>{attached=p;p.requestUpdate()},detached:()=>{attached=null},paneViews:()=>[view]};
 };
}

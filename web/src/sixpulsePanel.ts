import type {ISeriesPrimitive,Time,SeriesAttachedParameter,UTCTimestamp,MouseEventParams} from 'lightweight-charts';
import type {Bar} from './indicators';
import {sixPulseRows} from './sixpulse';
import {selectedColor} from './histogramColors';
import {indicatorEngine} from './indicatorMath';

type PaneEngine=ReturnType<typeof indicatorEngine>&{
 six_motion_buffer(count:number):number;
 six_motion(relative:boolean):void;
 six_pane_fields():number;
 six_pane_samples(count:number,from:number,to:number,spacing:number,width:number,height:number,hover:number,rows:number):number;
 six_pane_indices():number;
 six_pane_glyphs():number;
 six_pane_column(x:number,present:number):number;
};

type CircleOptions={motionCircles?:boolean;approachSolid?:boolean};
type Lines=Record<string,(number|null)[]>;

// Copy flags out of the shared WASM scratch buffer once per data update.
export function sixMotion(bars:Bar[],values:Lines){
 const wasm=indicatorEngine() as PaneEngine;
 const pairs=[['DIFF','DEA'],['K','D'],['RSI1','RSI2'],['LWR1','LWR2'],['','BBI_VALUE'],['MMS','MMM']];
 const flags=new Uint8Array(bars.length);
 const ptr=wasm.six_motion_buffer(bars.length);
 const data=new Float64Array(wasm.memory.buffer,ptr,2*bars.length);
 pairs.forEach(([left,right],j)=>{
  for(let i=0;i<bars.length;i++){
   data[2*i]=(left?values[left]?.[i]:bars[i].close)??NaN;
   data[2*i+1]=values[right]?.[i]??NaN;
  }
  wasm.six_motion(!left);
  for(let i=0;i<bars.length;i++)flags[i]|=data[2*i]<<j;
 });
 return flags;
}

/** Six fixed rows; numeric diagnostics and SCORE never distort the pane scale. */
export function sixPulsePanel(bars:Bar[],values:Record<string,(number|null)[]>,colors?:Record<string,string>,options:CircleOptions={},externalReadout=false):ISeriesPrimitive<Time>{
 let attached:SeriesAttachedParameter<Time>|null=null,hover:number|null=null;
 const motion=options.motionCircles===false?null:sixMotion(bars,values);
 const indices=new Map(bars.map((b,i)=>[b.time,i]));
 const up=selectedColor(colors,'up','#ef5350'),down=selectedColor(colors,'down','#26a69a');
 const palette=['#66758a',up,down];
 const cross=(p:MouseEventParams<Time>)=>{hover=typeof p.time==='number'?(indices.get(p.time)??null):null;attached?.requestUpdate()};
 const view={zOrder:()=>'top' as const,renderer:()=>({draw:(target:any)=>{
  if(!attached)return;const {chart}=attached,scale=chart.timeScale(),range=scale.getVisibleLogicalRange();if(!range)return;
  target.useMediaCoordinateSpace(({context:ctx,mediaSize}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
   const w=mediaSize.width,h=mediaSize.height,spacing=scale.options().barSpacing;
   ctx.save();ctx.beginPath();ctx.rect(0,0,w,h);ctx.clip();
   const wasm=indicatorEngine() as PaneEngine;
   const ptr=wasm.six_pane_fields(),present=63;
   const count=wasm.six_pane_samples(bars.length,range.from,range.to,spacing,w,h,hover??-1,present);
   // Growing the sample buffer may invalidate the original row view.
   const fields=new Float64Array(wasm.memory.buffer,ptr,15);
   const samples=new Uint32Array(wasm.memory.buffer,wasm.six_pane_indices(),count);
   const glyphs=new Float64Array(wasm.memory.buffer,wasm.six_pane_glyphs(),6*5);
   for(const i of samples){
    const x=scale.timeToCoordinate(bars[i].time as UTCTimestamp);
    if(x===null)continue;
    let votes=0;
    for(let j=0;j<sixPulseRows.length;j++){
     const v=values[sixPulseRows[j]][i];
     fields[6+j]=v??0;
     votes|=Number(v!==null)<<j;
    }
    const end=wasm.six_pane_column(x,votes)*5;
    for(let at=0;at<end;at+=5){
     const role=glyphs[at];
     ctx.fillStyle=palette[role];
     if(role===0){
      ctx.fillRect(glyphs[at+1],glyphs[at+2],glyphs[at+3],glyphs[at+4]);
      continue;
     }
     const cx=glyphs[at+1],cy=glyphs[at+2],r=glyphs[at+3],row=glyphs[at+4];
     ctx.beginPath();
     if(motion){
      const hollow=Boolean(motion[i]&(1<<row))!==Boolean(options.approachSolid);
      const line=Math.min(1.6,r*.48);
      ctx.arc(cx,cy,hollow?r-line/2:r,0,Math.PI*2);
      if(hollow){ctx.lineWidth=line;ctx.strokeStyle=palette[role];ctx.stroke()}
      else ctx.fill();
     }else{
      const dy=role===1?-r:r,shoulder=cy-dy*.35,stem=r*.35;
      ctx.moveTo(cx,cy+dy);ctx.lineTo(cx-r,shoulder);ctx.lineTo(cx-stem,shoulder);
      ctx.lineTo(cx-stem,cy-dy);ctx.lineTo(cx+stem,cy-dy);ctx.lineTo(cx+stem,shoulder);
      ctx.lineTo(cx+r,shoulder);ctx.closePath();ctx.fill();
     }
    }
   }
   const {background,textColor}=chart.options().layout;
   ctx.fillStyle='color' in background?background.color:background.topColor;ctx.fillRect(0,0,w,24);ctx.fillRect(0,24,54,fields[14]);
   ctx.font=Math.abs(fields[1]-fields[0])<10?'8px system-ui':'10px system-ui';ctx.textAlign='left';ctx.textBaseline='middle';ctx.fillStyle=textColor;
   sixPulseRows.forEach((name,j)=>{if(fields[12]&(1<<j))ctx.fillText(name,5,fields[j])});
   const score=values.SCORE[fields[13]],caption=score===null||score===undefined?'数据不足':`${score}/6`;
   const legend=motion&&w>285&&score!=null?`  ·  ${options.approachSolid?'●':'○'} 靠近变色线`:'';
   if(!externalReadout)ctx.fillText(`六脉神剑 · ${hover===null?'最新':'光标'}共振 ${caption}${legend}`,7,12);
   ctx.restore();
  });
 }})};
 return {attached:p=>{attached=p;p.chart.subscribeCrosshairMove(cross);p.requestUpdate()},detached:()=>{attached?.chart.unsubscribeCrosshairMove(cross);attached=null},paneViews:()=>[view]};
}

import type {ISeriesPrimitive,Time,SeriesAttachedParameter,UTCTimestamp,MouseEventParams} from 'lightweight-charts';
import type {Bar} from './indicators';
import {sixPulseRows} from './sixpulse';
import {selectedColor} from './histogramColors';
import {indicatorEngine} from './indicatorMath';

type PaneEngine=ReturnType<typeof indicatorEngine>&{
 six_pane_fields():number;
 six_pane_samples(count:number,from:number,to:number,spacing:number,width:number,height:number,hover:number,rows:number):number;
 six_pane_indices():number;
 six_pane_glyphs():number;
 six_pane_column(x:number,present:number):number;
};

/** Six fixed rows; numeric diagnostics and SCORE never distort the pane scale. */
export function sixPulsePanel(bars:Bar[],values:Record<string,(number|null)[]>,colors?:Record<string,string>):ISeriesPrimitive<Time>{
 let attached:SeriesAttachedParameter<Time>|null=null,hover:number|null=null;
 const indices=new Map(bars.map((b,i)=>[b.time,i]));
 const up=selectedColor(colors,'up','#ef5350'),down=selectedColor(colors,'down','#26a69a');
 const palette=['#66758a',up,down];
 const cross=(p:MouseEventParams<Time>)=>{hover=typeof p.time==='number'?(indices.get(p.time)??null):null;attached?.requestUpdate()};
 const view={zOrder:()=>'top' as const,renderer:()=>({draw:(target:any)=>{
  if(!attached)return;const {chart,series}=attached,scale=chart.timeScale(),range=scale.getVisibleLogicalRange();if(!range)return;
  target.useMediaCoordinateSpace(({context:ctx,mediaSize}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
   const w=mediaSize.width,h=mediaSize.height,spacing=scale.options().barSpacing;
   ctx.save();ctx.beginPath();ctx.rect(0,0,w,h);ctx.clip();
   const wasm=indicatorEngine() as PaneEngine;
   const ptr=wasm.six_pane_fields(),rows=new Float64Array(wasm.memory.buffer,ptr,6);
   let present=0;
   for(let j=0;j<sixPulseRows.length;j++){
    const y=series.priceToCoordinate(j+1);
    rows[j]=y??0;
    present|=Number(y!==null)<<j;
   }
   const count=wasm.six_pane_samples(bars.length,range.from,range.to,spacing,w,h,hover??-1,present);
   // Growing the sample buffer may invalidate the original row view.
   const fields=new Float64Array(wasm.memory.buffer,ptr,15);
   const samples=new Uint32Array(wasm.memory.buffer,wasm.six_pane_indices(),count);
   const glyphs=new Float64Array(wasm.memory.buffer,wasm.six_pane_glyphs(),6*15);
   for(const i of samples){
    const x=scale.timeToCoordinate(bars[i].time as UTCTimestamp);
    if(x===null)continue;
    let votes=0;
    for(let j=0;j<sixPulseRows.length;j++){
     const v=values[sixPulseRows[j]][i];
     fields[6+j]=v??0;
     votes|=Number(v!==null)<<j;
    }
    const end=wasm.six_pane_column(x,votes)*15;
    for(let at=0;at<end;at+=15){
     const role=glyphs[at];
     ctx.fillStyle=palette[role];
     if(role===0){
      ctx.fillRect(glyphs[at+1],glyphs[at+2],glyphs[at+3],glyphs[at+4]);
      continue;
     }
     ctx.beginPath();ctx.moveTo(glyphs[at+1],glyphs[at+2]);
     for(let p=at+3;p<at+15;p+=2)ctx.lineTo(glyphs[p],glyphs[p+1]);
     ctx.closePath();ctx.fill();
    }
   }
   const {background,textColor}=chart.options().layout;
   ctx.fillStyle='color' in background?background.color:background.topColor;ctx.fillRect(0,0,w,24);ctx.fillRect(0,24,54,fields[14]);
   ctx.font='11px system-ui';ctx.textAlign='left';ctx.textBaseline='middle';ctx.fillStyle=textColor;
   sixPulseRows.forEach((name,j)=>{if(fields[12]&(1<<j))ctx.fillText(name,5,fields[j])});
   const score=values.SCORE[fields[13]],caption=score===null||score===undefined?'数据不足':`${score}/6`;
   ctx.fillText(`六脉神剑 · ${hover===null?'最新':'光标'}共振 ${caption}`,7,12);
   ctx.restore();
  });
 }})};
 return {attached:p=>{attached=p;p.chart.subscribeCrosshairMove(cross);p.requestUpdate()},detached:()=>{attached?.chart.unsubscribeCrosshairMove(cross);attached=null},paneViews:()=>[view]};
}

import type {Bar} from './indicators';
import type {ISeriesPrimitive,SeriesAttachedParameter,Time,UTCTimestamp} from 'lightweight-charts';

import {workspaceView} from './workspaceModel';
type Gap={start:number;end:number;up:boolean;low:number;high:number;filled:boolean};
type Options={minPercent?:number;lookback?:number;showFilled?:boolean;labels?:boolean;upColor?:string;downColor?:string};
export function priceGaps(bars:Bar[],options:Options={}){
 const count=Math.min(1000,Math.max(2,Math.floor(options.lookback??250)));
 const offset=Math.max(0,bars.length-count-1);
 const rows=bars.slice(offset).map(b=>[b.high,b.low,b.close]);
 return workspaceView<Gap[]>('market_v2',{op:'gaps',rows,count,threshold:options.minPercent,show:options.showFilled})
   .map(g=>({...g,start:g.start+offset,end:g.end+offset}));
}

export function gapOverlay(bars:Bar[],options:Options):ISeriesPrimitive<Time>{
 const gaps=priceGaps(bars,options);
 let host:SeriesAttachedParameter<Time>|undefined;
 const view={zOrder:()=>'bottom' as const,renderer:()=>({draw(target:any){
  if(!host)return;
  const {chart,series}=host,scale=chart.timeScale();
  target.useMediaCoordinateSpace(({context:c,mediaSize:{width,height}}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
   c.save();c.font='11px system-ui';c.textBaseline='middle';
   const labels:number[]=[];
   for(let j=gaps.length-1;j>=0;j--){
    const g=gaps[j];
    const left=scale.timeToCoordinate(bars[g.start-1].time as UTCTimestamp);
    const right=g.filled?scale.timeToCoordinate(bars[g.end].time as UTCTimestamp):width;
    const top=series.priceToCoordinate(g.high),bottom=series.priceToCoordinate(g.low);
    if(left==null||right==null||top==null||bottom==null||left>=width||right<=0||top>height||bottom<0)continue;
    const color=g.up?options.upColor:options.downColor;
    c.fillStyle=c.strokeStyle=color&&/^#[0-9a-f]{6}$/i.test(color)?color:'#939393';
    c.globalAlpha=g.filled?.08:.17;
    c.fillRect(left,top,right-left,Math.max(1,bottom-top));
    c.globalAlpha=g.filled?.3:.7;c.setLineDash(g.filled?[3,3]:[]);
    c.strokeRect(left,top,right-left,Math.max(1,bottom-top));
    const y=(top+bottom)/2;
    if(!g.filled&&options.labels!==false&&labels.length<10&&!labels.some(v=>Math.abs(v-y)<15)){
     const text=(g.up?'↑ 缺口 ':'↓ 缺口 ')+Number(g.low.toPrecision(6))+'–'+Number(g.high.toPrecision(6));
     const x=width-c.measureText(text).width-7;
     if(x>left&&y>=8&&y<height-8){c.globalAlpha=1;c.fillText(text,x,y);labels.push(y)}
    }
   }
   c.restore();
  });
 }})};
 return {attached(p){host=p},detached(){host=undefined},paneViews:()=>[view]};
}

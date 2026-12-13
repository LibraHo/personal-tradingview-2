import type {Bar} from './indicators';
import type {ISeriesPrimitive,SeriesAttachedParameter,Time,UTCTimestamp} from 'lightweight-charts';

type Gap={start:number;end:number;up:boolean;low:number;high:number;filled:boolean};
type Options={minPercent?:number;lookback?:number;showFilled?:boolean;labels?:boolean;upColor?:string;downColor?:string};
export function priceGaps(bars:Bar[],options:Options={}){
 const gaps:Gap[]=[];
 const count=Math.min(1000,Math.max(2,Math.floor(options.lookback??250)));
 const threshold=Math.max(0,options.minPercent??0);
 for(let i=Math.max(1,bars.length-count);i<bars.length;i++){
  const prev=bars[i-1],bar=bars[i];
  if(![prev.high,prev.low,bar.high,bar.low,prev.close].every(Number.isFinite)||prev.close<=0)continue;
  const up=bar.low>prev.high;
  if(!up&&bar.high>=prev.low)continue;
  const low=up?prev.high:bar.high,high=up?bar.low:prev.low;
  if((high-low)*100/prev.close<threshold)continue;
  const gap:Gap={start:i,end:bars.length-1,up,low,high,filled:false};
  for(let j=i+1;j<bars.length;j++){
   const b=bars[j];
   if(up?b.low<=low:b.high>=high){
    gap.filled=true;gap.end=j;gap.low=low;gap.high=high;break;
   }
   if(up)gap.high=Math.min(gap.high,b.low);
   else gap.low=Math.max(gap.low,b.high);
  }
  if(!gap.filled||options.showFilled)gaps.push(gap);
 }
 return gaps;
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

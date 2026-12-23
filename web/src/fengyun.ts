import type {Bar} from './indicators';
import type {ISeriesPrimitive,MouseEventParams,SeriesAttachedParameter,Time,UTCTimestamp} from 'lightweight-charts';
import {indicatorEngine} from './indicatorMath';
import {indicatorDefaultColor,macdHistogramColor,selectedColor} from './histogramColors';

type Values=Record<string,(number|null)[]>;
type Options=Record<string,unknown>;
// Keep the saved hue. Use less white against the light chart background.
function lighter(hex:string,light:boolean){
 const mix=light ? .23 : .55;
 return hex.replace(/[0-9a-f]{2}/gi,channel=>{
  const value=parseInt(channel,16);
  return Math.round(value+(255-value)*mix).toString(16).padStart(2,'0');
 });
}
export function fengyun(bars:Bar[],values:Values,p:Options,light:boolean,saved?:Record<string,string>){
 const wasm=indicatorEngine(),n=bars.length;
 const ptr=wasm.fengyun_input(n),input=new Float64Array(wasm.memory.buffer,ptr,n*5);
 bars.forEach((b,i)=>input.set([b.close,b.volume??NaN,values.macd[i]!,values.signal[i]!,values.hist[i]!],i*5));
 const result=wasm.fengyun_calculate();
 // Other indicators reuse the WASM scratch space, including on another tile.
 const rows=new Float64Array(wasm.memory.buffer,result,n*7).slice();
 const colors=light?{energy:'#33465d',lamp:'#c28100',turn:'#0063ad',cross:'#b15c00'}
  :{energy:'#e2eaf5',lamp:'#ffd14e',turn:'#74a9ff',cross:'#ffc86d'};
 const dif=selectedColor(saved,'macd',indicatorDefaultColor('MACD','macd'));
 const dea=selectedColor(saved,'signal',indicatorDefaultColor('MACD','signal'));
 const fade=p.fadeFallingLines===true;
 const difDown=fade?lighter(dif,light):dif,deaDown=fade?lighter(dea,light):dea;
 const energy=Array.from(bars,(_,i)=>Number.isFinite(rows[i*7])?rows[i*7]:null);
 const showEnergy=p.fyEnergy!==false,showLight=p.fyLight!==false,showFib=p.fyFib!==false;
 const mask=(p.fyLow===false?0:1)|(p.fySecond===false?0:2)|(p.fyTurn===false?0:4);
 const signal=(i:number)=>rows[i*7+2]&mask;
 const lamp=(i:number)=>showLight&&rows[i*7+1]===1;
 const count=(i:number)=>rows[i*7+3];
 const fib=(i:number)=>showFib&&!!rows[i*7+4];
 const color=(key:string,i:number):string=>{
  if(key==='macd')return rows[i*7+5]?dif:difDown;
  if(key==='signal')return rows[i*7+6]?dea:deaDown;
  if(key==='hist')return macdHistogramColor(values.hist[i]!,values.hist[i-1],saved);
  return colors.energy;
 };
 function data(key:string){
  // The line renderer paints each segment using its starting point's color.
  return bars.map((bar,i)=>{
   const time=bar.time as UTCTimestamp,value=key==='量能'?energy[i]:values[key][i];
   if(value===null)return {time};
   // Whitespace bars are skipped by the line renderer. Hide the outgoing
   // segment as well so it cannot bridge a missing volume interval.
   const gap=key==='量能'&&energy[i+1]===null;
   return {time,value,color:gap?'transparent':color(key,Math.min(i+1,n-1))};
  });
 }
 function notes(i:number){
  const text:string[]=[],flags=signal(i);
  if(flags&1)text.push('低位金叉 · 钱袋');
  if(flags&2)text.push('二次金叉');
  if(flags&4)text.push('动能转折');
  if(lamp(i))text.push('量能上升');
  else if((showLight||showEnergy)&&energy[i]==null)text.push('缺成交量');
  if(showFib&&count(i))text.push((values.hist[i]!>0?'正':'负')+'柱 '+count(i)+' 根');
  return text;
 }
 return {colors,fade,data,color,notes,lamp,signal,count,fib,energy:showEnergy?energy:null};
}

type Layer=ReturnType<typeof fengyun>;
function symbol(ctx:CanvasRenderingContext2D,flag:number,x:number,y:number,ink:string,bg:string){
 ctx.save();ctx.translate(x,y);ctx.lineWidth=1.4;
 ctx.strokeStyle=ink;ctx.fillStyle=bg;ctx.lineJoin='round';
 ctx.beginPath();
 if(flag===1){
  ctx.moveTo(-2,-3);ctx.lineTo(-4,-7);ctx.lineTo(4,-7);ctx.lineTo(2,-3);
  ctx.bezierCurveTo(11,6,5,7,0,7);ctx.bezierCurveTo(-5,7,-11,6,-2,-3);
 }else ctx.arc(0,0,7,0,Math.PI*2);
 ctx.closePath();ctx.fill();ctx.stroke();ctx.fillStyle=ink;
 if(flag===4){
  ctx.beginPath();ctx.arc(0,0,4,0.35,Math.PI-.35);ctx.stroke();
  ctx.fillRect(-3,-3,1.7,2);ctx.fillRect(1.3,-3,1.7,2);
 }else{
  ctx.font='bold 10px system-ui';ctx.fillText(flag===1?'$':'2',0,flag===1?2:0);
 }
 ctx.restore();
}


type PaneSignal={index:number;marker:{position:string;text?:string;color:string}};

// All marks on the current MACD share one layout. Leave the original text
// in the crosshair readout even when a dense view only has room for its dot.
export function fengyunMarks(bars:Bar[],v:Values,f:Layer,signals:PaneSignal[]):ISeriesPrimitive<Time>{
 let host:SeriesAttachedParameter<Time>|null=null;
 const labelled=new Set(signals.filter(s=>s.marker.text).map(s=>bars[s.index].time));
 let hover:number|undefined;
 function cross({time}:MouseEventParams<Time>){
  const next=typeof time==='number'&&labelled.has(time)?time:undefined;
  if(next!==hover){hover=next;host?.requestUpdate()}
 }
 const view={zOrder:()=>'top' as const,renderer:()=>({draw(target:import('fancy-canvas').CanvasRenderingTarget2D){
  if(!host)return;
  const {chart,series}=host,scale=chart.timeScale(),range=scale.getVisibleLogicalRange();
  const zero=series.priceToCoordinate(0);
  if(!range||zero===null)return;
  const {background,textColor}=chart.options().layout;
  const bg='color' in background?background.color:background.topColor;
  target.useMediaCoordinateSpace(({context:ctx,mediaSize:{height,width}})=>{
   const spacing=scale.options().barSpacing;
   const start=Math.max(0,Math.floor(range.from)-1),end=Math.min(bars.length-1,Math.ceil(range.to)+1);
   const top=Math.min(32,height*.28),bottom=height-9;
   if(bottom<top)return;
   const occupied=new Map<number,{x:number;y:number;half:number}[]>();
   function place(x:number,y:number,half:number,dir:number,attempts:number){
    const left=Math.floor((x-half)/32),right=Math.floor((x+half)/32);
    for(let step=0;step<attempts;step++){
     const cy=Math.max(top,Math.min(bottom,y+dir*step*16));
     let busy=false;
     for(let j=left;j<=right&&!busy;j++){
      busy=!!occupied.get(j)?.some(b=>Math.abs(x-b.x)<half+b.half&&Math.abs(cy-b.y)<15);
     }
     if(busy)continue;
     const box={x,y:cy,half};
     for(let j=left;j<=right;j++){
      const stack=occupied.get(j)??[];
      stack.push(box);occupied.set(j,stack);
     }
     return cy;
    }
    return null;
   }
   const xAt=(i:number)=>scale.timeToCoordinate(bars[i].time as UTCTimestamp);
   const edge=(i:number,dir:number)=>series.priceToCoordinate(
    (dir<0?Math.max:Math.min)(v.hist[i]!,v.macd[i]!,v.signal[i]!,f.energy?.[i]??0,0)
   );
   function dot(x:number,y:number,r:number,color:string){
    ctx.beginPath();ctx.arc(x,y,r,0,Math.PI*2);
    ctx.lineWidth=2;ctx.strokeStyle=bg;ctx.stroke();ctx.fillStyle=color;ctx.fill();
   }
   function text(x:number,y:number,label:string,color:string){
    ctx.lineWidth=3;ctx.strokeStyle=bg;ctx.strokeText(label,x,y);
    ctx.fillStyle=color;ctx.fillText(label,x,y);
   }
   ctx.save();ctx.lineJoin='round';ctx.textAlign='center';ctx.textBaseline='middle';
   for(let i=end;i>=start;i--){
    const flags=f.signal(i);
    if(!flags&&!f.lamp(i))continue;
    const x=xAt(i);
    if(x===null)continue;
    if(f.lamp(i))dot(x,zero,Math.max(1,Math.min(2.6,spacing*.33)),f.colors.lamp);
    for(const bit of [1,2,4]){
     if(!(flags&bit))continue;
     const dir=bit===2?-1:1,y=edge(i,dir);
     if(y===null)continue;
     const cy=place(x,y+dir*12,8,dir,3);
     if(cy!==null)symbol(ctx,bit,x,cy,bit===4?f.colors.turn:f.colors.cross,bg);
    }
   }
   const labels:{x:number;y:number;dir:number;label:string;color:string;priority:number}[]=[];
   for(const {index:i,marker} of signals){
    if(i<start||i>end)continue;
    const dir=marker.position==='aboveBar'?-1:1,x=xAt(i),y=edge(i,dir);
    if(x===null||x<0||x>width||y===null)continue;
    const cy=place(x,y+dir*7,4,dir,3);
    if(cy===null)continue;
    dot(x,cy,3,marker.color);
    if(marker.text){
     const priority=bars[i].time===hover?2:marker.text.includes('钝化')?0:1;
     labels.push({x,y:cy,dir,label:marker.text,color:marker.color,priority});
    }
   }
   labels.sort((a,b)=>b.priority-a.priority);
   ctx.font='500 11px system-ui';
   for(const {x,y,dir,label,color} of labels){
    const half=ctx.measureText(label).width/2+3;
    const cx=Math.max(half,Math.min(width-half,x));
    const cy=place(cx,y+dir*15,half,dir,3);
    if(cy!==null)text(cx,cy,label,color);
   }
   ctx.font='600 10px system-ui';
   for(let i=end;i>=start;i--){
    if(!f.fib(i)||(spacing<10&&f.count(i)<(spacing<5?5:3)))continue;
    const x=xAt(i),hist=v.hist[i]!,y=series.priceToCoordinate(hist);
    if(x===null||y===null)continue;
    const dir=hist>0?-1:1;
    const cy=place(x,y+dir*9,f.count(i)<10?5:8,dir,1);
    if(cy!==null)text(x,cy,String(f.count(i)),textColor);
   }
   ctx.restore();
  });
 }})};
 return {
  attached:p=>{host=p;if(labelled.size)p.chart.subscribeCrosshairMove(cross)},
  detached:()=>{if(labelled.size)host?.chart.unsubscribeCrosshairMove(cross);host=null},
  paneViews:()=>[view],
  autoscaleInfo:()=>({priceRange:null,margins:labelled.size?{above:30,below:32}:{above:14,below:14}}),
 };
}

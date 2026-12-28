import {drawLanes,macdBands,type Caption,type ComparisonCaption,type SignalPoint} from './macdLanes';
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
 return {colors,fade,data,color,notes,lamp,signal,count,fib,showFib,hasIcons:!!mask,energy:showEnergy?energy:null};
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


type PaneSignal={index:number;text:string;marker:{position:string;text?:string;color:string}};

// A quote update may replace primitives while the mouse is stationary.
const panePointers=new WeakMap<HTMLElement,{clientX:number;clientY:number;pointerType:string;buttons:number;expires:number}>();

// All marks on the current MACD share one layout. Leave the original text
// in the crosshair readout even when a dense view only has room for its dot.
export function fengyunMarks(bars:Bar[],v:Values,f:Layer,signals:PaneSignal[],pane:number,layered=false,comparison?:ComparisonCaption):ISeriesPrimitive<Time>{
 let host:SeriesAttachedParameter<Time>|null=null;
 const lanes={upper:signals.some(s=>s.marker.position==='aboveBar'),lower:!!comparison||signals.some(s=>s.marker.position!=='aboveBar'),numbers:f.showFib,icons:f.hasIcons};
 function bands(height:number){
  const margins=host!.series.priceScale().options().scaleMargins;
  return macdBands(height,margins.top,margins.bottom,lanes,host!.chart.timeScale().options().barSpacing<5);
 }
 const labelled=new Set(signals.filter(s=>s.marker.text).map(s=>bars[s.index].time));
 type Dot=SignalPoint;
 let dots:Dot[]=[],tip:HTMLDivElement|undefined,timer=0,restore=true;
 function hide(){
  window.clearTimeout(timer);
  tip?.remove();tip=undefined;
 }
 function leave(e:Event){
  // Lifting a finger dispatches pointerleave immediately after pointerup.
  if(e.type==='pointerleave'&&(e as PointerEvent).pointerType==='touch')return;
  if(host)panePointers.delete(host.chart.chartElement());
  hide();
 }
 function point(e:PointerEvent){
  if(!host)return;
  const expires=e.pointerType==='touch'?performance.now()+2100:0;
  if(expires||!e.buttons){
   panePointers.set(host.chart.chartElement(),{clientX:e.clientX,clientY:e.clientY,pointerType:e.pointerType,buttons:e.buttons,expires});
  }else panePointers.delete(host.chart.chartElement());
  reveal(e,expires);
 }
 function reveal(e:Pick<PointerEvent,'clientX'|'clientY'|'pointerType'|'buttons'|'target'>,expires:number){
  if(!host||!dots.length||e.buttons&&e.pointerType!=='touch'){hide();return}
  const {chart}=host;
  const root=chart.panes()[pane]?.getHTMLElement();
  if(!root||!root.contains(e.target as Node)){hide();return}
  const rect=root.getBoundingClientRect();
  const left=rect.left+chart.priceScale('left').width();
  const x=e.clientX-left,y=e.clientY-rect.top;
  let nearest:Dot|undefined,distance=e.pointerType==='touch'?18:10;
  for(const d of dots){
   const onLabel=d.left!==undefined&&d.right!==undefined&&d.labelY!==undefined&&x>=d.left&&x<=d.right&&Math.abs(d.labelY-y)<=6;
   const r=onLabel?0:Math.hypot(d.x-x,d.y-y);
   if(r<=distance){distance=r;nearest=d}
  }
  if(!nearest){hide();return}
  if(!tip){
   tip=document.createElement('div');tip.className='macd-signal-tip';
   tip.setAttribute('role','tooltip');document.body.append(tip);
  }
  tip.textContent=Array.from(new Set(dots.filter(d=>d.x===nearest.x&&d.y===nearest.y).map(d=>d.text))).join(' · ');
  tip.style.borderLeftColor=nearest.color;
  const w=tip.offsetWidth,h=tip.offsetHeight;
  tip.style.left=Math.max(4,Math.min(innerWidth-w-4,left+nearest.x-w/2))+'px';
  tip.style.top=Math.max(4,Math.min(innerHeight-h-4,rect.top+nearest.y-(nearest.y>h+10?h+10:-10)))+'px';
  window.clearTimeout(timer);
  if(expires)timer=window.setTimeout(hide,Math.max(0,expires-performance.now()));
 }
 let hover:number|undefined;
 function cross({time}:MouseEventParams<Time>){
  const next=typeof time==='number'&&labelled.has(time)?time:undefined;
  if(next!==hover){hover=next;host?.requestUpdate()}
 }
 const view={zOrder:()=>'top' as const,renderer:()=>({draw(target:import('fancy-canvas').CanvasRenderingTarget2D){
  dots=[];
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
   if(layered){
    const labels:[Caption[],Caption[]]=[[],[]],icons=[],counts=[];
    if(comparison?.current)labels[1].push(comparison.current);
    for(const {index:i,marker,text:hint} of signals){
     if(i<start||i>end)continue;
     const x=xAt(i);if(x===null||x<0||x>width)continue;
     labels[marker.position==='aboveBar'?0:1].push({x,color:marker.color,label:marker.text??'',hint:hint||marker.text||'MACD'});
    }
    for(let i=start;i<=end;i++){
     const flags=f.signal(i),lamp=f.lamp(i),fib=f.fib(i);
     if(!flags&&!lamp&&!fib)continue;
     const x=xAt(i);if(x===null||x<0||x>width)continue;
     if(lamp){
      ctx.beginPath();ctx.arc(x,zero,Math.max(.8,Math.min(1.75,spacing*.24)),0,Math.PI*2);
      ctx.fillStyle=f.colors.lamp;ctx.fill();dots.push({x,y:zero,text:'量能上升',color:f.colors.lamp});
     }
     for(const bit of [1,2,4]){
      if(flags&bit)icons.push({x,flag:bit,color:bit===4?f.colors.turn:f.colors.cross,hint:bit===1?'低位金叉 · 钱袋':bit===2?'二次金叉':'动能转折'});
     }
     if(fib&&(spacing>=10||f.count(i)>=(spacing<5?5:3))){
      counts.push({x,label:String(f.count(i)),hint:(v.hist[i]!>0?'正':'负')+'柱 '+f.count(i)+' 根'});
     }
    }
    drawLanes({ctx,width,bands:bands(height),muted:textColor,labels,icons,counts,dots,symbol:(bit,color)=>symbol(ctx,bit,0,0,color,bg)});
   }else{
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
    for(const {index:i,marker,text:description} of signals){
     if(i<start||i>end)continue;
     const dir=marker.position==='aboveBar'?-1:1,x=xAt(i),y=edge(i,dir);
     if(x===null||x<0||x>width||y===null)continue;
     const cy=place(x,y+dir*7,4,dir,3);
     if(cy===null)continue;
     dot(x,cy,3,marker.color);
     dots.push({x,y:cy,text:description||marker.text||'MACD',color:marker.color});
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
     let tx=cx;
     let cy=place(tx,y+dir*15,half,dir,3);
     // At the pane edge use the nearest free side, then the other vertical direction.
     if(cy===null){
      for(const side of (x<width/2?[1,-1]:[-1,1])){
       const shifted=x+side*(half+8);
       if(shifted-half<0||shifted+half>width)continue;
       cy=place(shifted,y,half,dir,1);
       if(cy!==null){tx=shifted;break}
      }
     }
     if(cy===null)cy=place(tx,y-dir*15,half,-dir,3);
     if(cy!==null){
      if(tx!==cx){
       const side=Math.sign(tx-x);
       ctx.strokeStyle=color;ctx.lineWidth=1;ctx.beginPath();ctx.moveTo(x+4*side,y);
       ctx.lineTo(tx-half*side,cy);ctx.stroke();
      }
      text(tx,cy,label,color);
     }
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
   }
   ctx.restore();
   if(restore&&dots.length){
    restore=false;
    const pos=panePointers.get(chart.chartElement());
    if(pos&&(!pos.expires||pos.expires>performance.now()))reveal({...pos,target:document.elementFromPoint(pos.clientX,pos.clientY)},pos.expires);
   }
  });
 }})};
 return {
  attached:p=>{
   host=p;if(!layered&&labelled.size)p.chart.subscribeCrosshairMove(cross);
   const el=p.chart.chartElement();
   el.addEventListener('pointermove',point,true);el.addEventListener('pointerdown',point,true);
   el.addEventListener('pointerleave',leave);el.addEventListener('pointercancel',leave);
   el.addEventListener('wheel',leave);
  },
  detached:()=>{
   if(!layered&&labelled.size)host?.chart.unsubscribeCrosshairMove(cross);
   const el=host?.chart.chartElement();
   el?.removeEventListener('pointermove',point,true);el?.removeEventListener('pointerdown',point,true);
   el?.removeEventListener('pointerleave',leave);el?.removeEventListener('pointercancel',leave);
   el?.removeEventListener('wheel',leave);
   hide();dots=[];host=null;
  },
  paneViews:()=>[view],
  autoscaleInfo:()=>{
   if(!host||!layered)return {priceRange:null,margins:labelled.size?{above:30,below:32}:{above:14,below:14}};
   const {above,below}=bands(host.chart.panes()[pane]?.getHeight()||0);
   return {priceRange:null,margins:{above,below}};
  },
 };
}

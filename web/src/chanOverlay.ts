import type {ISeriesPrimitive,SeriesAttachedParameter,Time,UTCTimestamp} from 'lightweight-charts';
import type {CanvasRenderingTarget2D} from 'fancy-canvas';
import type {Evidence} from './StructurePanel';

type Settings=Record<string,unknown>;
function comparisons(data:Evidence,opts:Settings){
 return data.stale?[]:(data.divergence?.history??[]).filter(d=>
  (d.state==='candidate'||(d.state==='pending'&&opts.pendingDiv===true))&&
  (d.trend?opts.trendDiv:opts.rangeDiv)!==false);
}

export function chanComparison(get:()=>Evidence|undefined,opts:Settings):ISeriesPrimitive<Time>{
 let host:SeriesAttachedParameter<Time>|undefined;
 const view={zOrder:()=>'bottom' as const,renderer:()=>({draw(target:CanvasRenderingTarget2D){
  const data=get();
  if(!host||!data)return;
  const d=comparisons(data,opts).sort((a,b)=>a.pivot-b.pivot).at(-1);
  if(!d)return;
  const scale=host.chart.timeScale();
  target.useMediaCoordinateSpace(({context:c,mediaSize})=>{
   c.save();
   for(const [a,b,color] of [[d.from,d.to,'#8793a833'],[d.start,d.pivot,'#dd548833']] as const){
    const left=scale.timeToCoordinate(a as UTCTimestamp),right=scale.timeToCoordinate(b as UTCTimestamp);
    if(left===null||right===null||right<=left)continue;
    c.fillStyle=color;c.fillRect(left,0,right-left,mediaSize.height);
    if(b===d.pivot&&right-left>38){
     c.fillStyle='#ce4980';c.font='11px system-ui';
     c.fillText((d.state==='pending'?'待 ':'')+Math.round(d.ratio*100)+'%',left+3,mediaSize.height-6);
    }
   }
   c.restore();
  });
 }})};
 return {attached(p){host=p},detached(){host=undefined},paneViews:()=>[view]};
}

export function chanOverlay(data:Evidence,showFractals=true,opts:Settings={}):ISeriesPrimitive<Time>&{update:(settings:Settings)=>void}{
 let host:SeriesAttachedParameter<Time>|undefined;
 const view={zOrder:()=>'normal' as const,renderer:()=>({draw(target:CanvasRenderingTarget2D){
  if(!host)return;
  const {chart,series}=host;
  const x=(t:number)=>chart.timeScale().timeToCoordinate(t as UTCTimestamp);
  const y=(p:number)=>series.priceToCoordinate(p);
  target.useMediaCoordinateSpace(({context:c})=>{
   c.save();
   c.strokeStyle='#9270cf';c.lineWidth=1;
   if(opts.centers!==false)for(const zone of data.platforms){
    // Platform bounds index the returned stroke endpoints, including clipped windows.
    const start=data.strokes[zone.start],end=data.strokes[zone.end];
    if(!start||!end)continue;
    const left=x(zone.band_start??zone.origin_time??start[0])??x(start[0]);
    const right=x(end[0]),top=y(zone.high),bottom=y(zone.low);
    if(left===null||right===null||top===null||bottom===null||right<=left)continue;
    c.fillStyle='rgba(140,100,218,.18)';
    c.fillRect(left,top,right-left,bottom-top);
    c.strokeRect(left,top,right-left,bottom-top);
   }
   if(opts.merged){
    c.lineWidth=1;
    // Media pixels, like timeToCoordinate. Re-read after every zoom.
    const half=(chart.timeScale().options?.().barSpacing??2)/2;
    for(const [a,b,hi,lo,dir] of data.inclusion?.groups??[]){
     const l=x(a),r=x(b),t=y(hi),u=y(lo);
     if(l===null||r===null||t===null||u===null||r<=l)continue;
     c.strokeStyle=dir===1?String(opts.upColor??'#d34b61'):dir===-1?String(opts.downColor??'#13967c'):'#8793a8';
     c.strokeRect(l-half,Math.min(t,u)-1,r-l+2*half,Math.abs(u-t)+2);
    }
   }
   c.strokeStyle='#638ac3';c.lineWidth=1.25;
   if(opts.pens!==false)for(const [path,dash] of [[data.strokes,[]],[data.tail??[],[3,4]]] as const){
    c.setLineDash([...dash]);c.beginPath();let active=false;
    for(const [time,price] of path){
     const px=x(time),py=y(price);
     if(px===null||py===null){active=false;continue}
     if(active)c.lineTo(px,py);else c.moveTo(px,py);
     active=true;
    }
    c.stroke();
   }
   if(opts.segments){
    c.strokeStyle='#d98a21';c.lineWidth=2;
    for(const seg of data.segments??[]){
     const a=data.strokes[seg.start],b=data.strokes[seg.end];
     if(!a||!b)continue;
     const l=x(a[0]),r=x(b[0]),t=y(a[1]),u=y(b[1]);
     if(l===null||r===null||t===null||u===null)continue;
     c.setLineDash(seg.confirmed==null?[5,4]:[]);
     c.beginPath();c.moveTo(l,t);c.lineTo(r,u);c.stroke();
    }
   }
   c.setLineDash([]);
   if(showFractals){
    for(const [i,[time,price]] of data.strokes.entries()){
     const adjacent=data.strokes[i===0?1:i-1];
     const px=x(time),py=y(price);
     if(!adjacent||px===null||py===null)continue;
     const peak=price>adjacent[1];
     c.fillStyle=peak?'#d34b61':'#13967c';
     c.beginPath();c.arc(px,py,2.5,0,2*Math.PI);c.fill();
    }
   }
   c.font='11px system-ui';c.textAlign='center';
   const labels=comparisons(data,opts);
   const marked=new Set(labels.map(d=>d.pivot));
   for(const [time,price,peak,pending] of data.inclusion?.turns??[]){
    if(!(peak?opts.topFx:opts.bottomFx)||marked.has(time))continue;
    const px=x(time),py=y(price);
    if(px===null||py===null)continue;
    c.fillStyle=peak?'#d34b61':'#13967c';
    c.fillText(pending?'○':peak?'顶':'底',px,py+(peak?-7:15));
   }
   for(const d of labels){
    const px=x(d.pivot),py=y(d.price);
    if(px===null||py===null)continue;
    c.fillStyle=d.state==='pending'?'#8793a8':'#ae5189';
    c.fillText('背驰',px,py+(d.side==='top'?-8:17));
   }
   c.restore();
  });
 }})};
 return {update(settings){opts=settings;showFractals=opts.fractals!==false;host?.requestUpdate()},attached(p){host=p},detached(){host=undefined},paneViews:()=>[view]};
}

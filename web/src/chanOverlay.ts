import type {MouseEventParams,ISeriesPrimitive,SeriesAttachedParameter,Time,UTCTimestamp} from 'lightweight-charts';
import type {CanvasRenderingTarget2D} from 'fancy-canvas';
import {chanMode,selectedLevels} from './chanView';
import type {Evidence} from './StructurePanel';

type Settings=Record<string,unknown>;
function comparisons(data:Evidence,opts:Settings){
 if(chanMode(opts)!=='reference'){
  const a=data.analysis;
  if(!a||data.stale||a.data_quality?.stale||opts.lockedDiv===false)return [];
  return a.divergences.map(d=>({...d,pivot:d.time,state:'confirmed' as const}));
 }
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

export function chanOverlay(data:Evidence,showFractals=true,opts:Settings={},us=false):ISeriesPrimitive<Time>&{update:(settings:Settings)=>void}{
 const clock=new Intl.DateTimeFormat('zh-CN',{timeZone:us?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});
 let host:SeriesAttachedParameter<Time>|undefined;
 type Hit={left:number;right:number;top:number;bottom:number;id:string};
 let hits:Hit[]=[],hover='';
 function cross({point,paneIndex}:MouseEventParams<Time>){
  const next=point&&!paneIndex?hits.find(b=>point.x>=b.left&&point.x<=b.right&&point.y>=b.top&&point.y<=b.bottom)?.id??'':'';
  if(next!==hover){hover=next;host?.requestUpdate()}
 }
 const view={zOrder:()=>'normal' as const,renderer:()=>({draw(target:CanvasRenderingTarget2D){
  if(!host)return;
  const {chart,series}=host;
  const x=(t:number)=>chart.timeScale().timeToCoordinate(t as UTCTimestamp);
  const y=(p:number)=>series.priceToCoordinate(p);
  target.useMediaCoordinateSpace(({context:c,mediaSize})=>{
   c.save();
   const mode=chanMode(opts);
   c.font='11px system-ui';c.textAlign='center';
   hits=[];
   let detail:(()=>void)|undefined;
   // Keep the hit area fixed while the readout is open.
   const occupied:{x:number;y:number;w:number;h:number}[]=[];
   function signal(t:number,p:number,name:string,invalid:boolean,tag:string,boundary?:number,known?:number){
    const l=x(t),u=y(p);
    if(l===null||u===null||l<0||l>mediaSize.width||u<0||u>mediaSize.height)return;
    const buy=name.endsWith('买'),dir=buy?1:-1;
    const color=invalid?'#8793a8':buy?'#ef5366':'#10ab92';
    const label=name+(invalid?'×':tag==='锁笔'?'':'?');
    const w=c.measureText(label).width+4,h=14;
    const cx=Math.max(w/2,Math.min(mediaSize.width-w/2,l));
    const cy=(offset:number)=>Math.max(h/2,Math.min(mediaSize.height-h/2,u+offset*(12+h/2)));
    let mid=cy(dir);
    for(const offset of [dir,2*dir,3*dir,-dir,-2*dir]){
     mid=cy(offset);
     if(Math.abs(mid-u)>h/2+8&&!occupied.some(b=>Math.abs(b.x-cx)<(b.w+w)/2+3&&Math.abs(b.y-mid)<(b.h+h)/2+3))break;
    }
    occupied.push({x:cx,y:mid,w,h});
    const side=mid>u?1:-1;
    c.fillStyle=c.strokeStyle=color;c.lineWidth=1.5;
    c.beginPath();c.moveTo(l,u);c.lineTo(l-4,u+side*7);c.lineTo(l+4,u+side*7);c.fill();
    c.beginPath();c.moveTo(l,u+side*6);c.lineTo(l,u+side*11);c.lineTo(cx,mid-side*h/2);c.stroke();
    c.textBaseline='middle';c.fillText(label,cx,mid);
    const id=[t,p,name,tag,invalid].join('/');
    hits.push({left:cx-w/2-3,right:cx+w/2+3,top:Math.min(u-3,mid-h/2-3),bottom:Math.max(u+3,mid+h/2+3),id});
    if(hover===id)detail=()=>{
     const rows=[name+'·'+(invalid?'失效':tag)+' '+p.toFixed(2)];
     if((name.includes('三买')||name.includes('三卖'))&&boundary!=null)
      rows.push((buy?'上沿 ':'下沿 ')+boundary.toFixed(2));
     if(known!=null)rows.push('确认 '+clock.format(known*1000));
     const width=Math.max(...rows.map(r=>c.measureText(r).width))+14,height=rows.length*16+8;
     const left=cx+w/2+8+width<mediaSize.width?cx+w/2+8:Math.max(0,cx-w/2-8-width);
     const top=Math.max(0,Math.min(mediaSize.height-height,mid-height/2));
     c.fillStyle='#192435ee';c.fillRect(left,top,width,height);
     c.fillStyle='#fff';c.textAlign='left';
     rows.forEach((row,i)=>c.fillText(row,left+7,top+12+i*16));
    };
   }
   if(mode!=='reference'){
    // Locked edges have their own raw anchors. Never index a reference path here.
    const a=data.analysis;
    if(!a){c.restore();return}
    const levels=mode==='confirmed'?[{level:0,centers:a.centers}]:selectedLevels(a,opts.centerLevel);
    if(opts.centers!==false)for(const {level,centers} of levels){
     const color=['#9270cf','#009790','#ca8026','#6974de'][level]??'#ae5189';
     c.strokeStyle=color;c.lineWidth=1;
     for(const z of centers){
      const l=x(z.origin_time),r=x(z.last_bar),t=y(z.high),b=y(z.low);
      if(l===null||r===null||t===null||b===null||r<=l)continue;
      c.fillStyle=color+'28';c.fillRect(l,t,r-l,b-t);c.strokeRect(l,t,r-l,b-t);
      if(mode==='recursive'&&r-l>24){c.fillStyle=color;c.fillText(level?'L'+level:'笔',Math.max(l,0)+11,t-3)}
     }
    }
    const dots=new Map<number,number>();
    for(const [legs,draw,color,width] of [[a.pens,opts.pens!==false,'#638ac3',1.25],[a.segments,opts.segments===true,'#d98a21',2]] as const){
     c.strokeStyle=color;c.lineWidth=width;
     for(const leg of legs){
      if(legs===a.pens&&showFractals){dots.set(leg.from,leg.p0);dots.set(leg.to,leg.p1)}
      if(!draw)continue;
      const l=x(leg.from),r=x(leg.to),t=y(leg.p0),b=y(leg.p1);
      if(l===null||r===null||t===null||b===null)continue;
      c.beginPath();c.moveTo(l,t);c.lineTo(r,b);c.stroke();
     }
    }
    const labels=comparisons(data,opts);
    const marked=new Set(labels.map(d=>d.pivot));
    for(const f of a.fractals){
     const px=x(f.time),py=y(f.price);
     if(px===null||py===null)continue;
     c.fillStyle=f.top?'#d34b61':'#13967c';
     if(dots.get(f.time)===f.price){c.beginPath();c.arc(px,py,2.5,0,2*Math.PI);c.fill()}
     if((f.top?opts.topFx:opts.bottomFx)&&!marked.has(f.time))c.fillText(f.top?'顶':'底',px,py+(f.top?-7:15));
    }
    for(const d of labels){
     const px=x(d.pivot),py=y(d.price);
     if(px===null||py===null)continue;
     c.fillStyle='#ae5189';c.fillText('背驰',px,py+(d.side==='top'?-8:17));
    }
    if(!data.stale&&!a.data_quality?.stale){
     // A single retest can simultaneously qualify as a second and third point.
     const groups=new Map<string,typeof a.signals>();
     for(const p of a.signals){
      if(!(p.state==='confirmed'?opts.signals:p.state==='invalid'&&opts.invalidSignals))continue;
      const key=[p.time,p.price,p.known_bar,p.state,p.kind.slice(-1)].join('/');
      const group=groups.get(key)??[];
      group.push(p);groups.set(key,group);
     }
     for(const group of groups.values()){
      const p=group.find(s=>s.kind==='三买'||s.kind==='三卖')??group[0];
      const name=[...new Set(group.map(s=>s.kind))].join('/');
      signal(p.time,p.price,name,p.state==='invalid','锁笔',p.invalidation,p.known_bar);
     }
    }
    detail?.();c.restore();return;
   }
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
   if(!data.stale&&(opts.signals||opts.invalidSignals)){
    for(const p of [...data.candidates,...(data.observations??[])]){
     const point=data.strokes[p.index];
     if(!point)continue;
     if(p.state==='invalid'?opts.invalidSignals:opts.signals&&(p.state==='candidate'||p.state==='pending'||p.state==null))
      signal(point[0],point[1],p.kind,p.state==='invalid',p.state==='pending'?'待':'候选',p.boundary);
    }
   }
   detail?.();c.restore();
  });
 }})};
 return {update(settings){opts=settings;showFractals=opts.fractals!==false;hover='';host?.requestUpdate()},
  attached(p){host=p;p.chart.subscribeCrosshairMove?.(cross)},
  detached(){host?.chart.unsubscribeCrosshairMove?.(cross);host=undefined;hits=[];hover=''},paneViews:()=>[view]};
}

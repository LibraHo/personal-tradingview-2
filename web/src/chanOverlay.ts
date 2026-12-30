import type {MouseEventParams,ISeriesPrimitive,SeriesAttachedParameter,Time,UTCTimestamp} from 'lightweight-charts';
import {distanceToPen,type Pen,type XY} from './penComparison';
import type {ComparisonCaption} from './macdLanes';
import type {CanvasRenderingTarget2D} from 'fancy-canvas';
import {chanMode,pendingPath,pendingBand,penBandEnd,skippedExtremes,spacingEvidence,type ChanCandle,showDivergence,selectedLevels,sensitivity,type ChanPreview,type PenDivergence,type SwingCandidate} from './chanView';
import type {Evidence} from './StructurePanel';

export type ChanPoint={
 spacing?:ReturnType<typeof spacingEvidence>;
 name:string;time:number;price:number;top:boolean;status:string;known?:number;boundary?:number;
 invalidAt?:number|null;opposite?:number|null;ratio?:number;trend?:boolean;preview?:ChanPreview;
 penDiv?:PenDivergence; swing?:SwingCandidate;parentTime?:number;endpoint?:boolean;leg?:import('./chanView').LockedLeg;penKnown?:number;fractal?:number;firstSeen?:number;source?:string;
};
type Settings=Record<string,unknown>;
function comparisons(data:Evidence,opts:Settings){
 if(chanMode(opts)!=='reference'){
  const a=data.analysis;
  if(!a||data.stale||a.data_quality?.stale)return [];
  return a.divergences.filter(d=>showDivergence(opts,d.trend)).map(d=>({...d,pivot:d.time,state:'confirmed' as const}));
 }
 return data.stale?[]:(data.divergence?.history??[]).filter(d=>
  (d.state==='candidate'||(d.state==='pending'&&opts.pendingDiv===true))&&
  showDivergence(opts,d.trend));
}

export function chanComparison(get:()=>Evidence|undefined,opts:Settings,caption?:ComparisonCaption):ISeriesPrimitive<Time>{
 let host:SeriesAttachedParameter<Time>|undefined;
 const view={zOrder:()=>'bottom' as const,renderer:()=>({draw(target:CanvasRenderingTarget2D){
  if(caption)caption.current=null;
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
     const label=(d.state==='pending'?'待 ':'')+Math.round(d.ratio*100)+'%';
     if(caption){
      if(right>0&&left<mediaSize.width){
       const x=(Math.max(0,left)+Math.min(mediaSize.width,right))/2;
       caption.current={x,label,hint:'缠论背驰对照 · 面积比 '+label,color:'#da538a'};
      }
     }else{
      c.fillStyle='#ce4980';c.font='11px system-ui';
      c.fillText(label,left+3,mediaSize.height-6);
     }
    }
   }
   c.restore();
  });
 }})};
 return {attached(p){host=p},detached(){host=undefined},paneViews:()=>[view]};
}

export function chanOverlay(data:Evidence,showFractals=true,opts:Settings={},us=false,until?:number,newer?:Evidence):ISeriesPrimitive<Time>&{setCandles:(bars:readonly ChanCandle[])=>void;pickPen:(point:XY)=>Pen|null;update:(settings:Settings)=>void;inspect:(point:{x:number;y:number})=>ChanPoint[]}{
 const clock=new Intl.DateTimeFormat('zh-CN',{timeZone:us?'America/New_York':'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});
 let host:SeriesAttachedParameter<Time>|undefined;
 type Hit={hint?:string;left:number;right:number;top:number;bottom:number;id:string;info:ChanPoint};
 let hits:Hit[]=[],hover='';
 const skipped=data.analysis?skippedExtremes(data.analysis):new Map<number,number>();
 let rightEdge=Infinity;
 let bars:readonly ChanCandle[]=[];
 let pending:ReturnType<typeof pendingPath>=[];
 function refreshPath(){
  pending=until===undefined&&!newer&&!data.stale&&data.analysis&&chanMode(opts)!=='reference'&&
   opts.pens!==false&&opts.pendingPath!==false?pendingPath(data.analysis,bars):[];
 }
 function setCandles(next:readonly ChanCandle[]){
  const had=pending.length;
  bars=next;refreshPath();
  if(had||pending.length)host?.requestUpdate();
 }
 function pickPen(point:XY){
  if(!host||opts.pens===false||point.x>rightEdge)return null;
  const {series,chart}=host;
  const x=(t:number)=>chart.timeScale().timeToCoordinate(t as UTCTimestamp);
  let best:Pen|null=null,distance=10;
  function check(pen:Pen){
   const l=x(pen.from),r=x(pen.to);
   if(l===null||r===null||point.x<l-10||point.x>r+10||r>rightEdge+0.5)return;
   const t=series.priceToCoordinate(pen.p0),b=series.priceToCoordinate(pen.p1);
   if(t===null||b===null)return;
   const d=distanceToPen(point,l,t,r,b);
   if(d<distance){distance=d;best=pen}
  }
  if(chanMode(opts)==='reference'){
   for(const path of [data.strokes,data.tail??[]]){
    for(let i=1;i<path.length;i++){
     const [from,p0]=path[i-1],[to,p1]=path[i];
     check({from,p0,to,p1,source:path===data.strokes?'参考':'暂定'});
    }
   }
  }else for(const {from,to,p0,p1} of data.analysis?.pens??[])check({from,to,p0,p1,source:'锁定'});
  return best as Pen|null;
 }
 function inspect({x,y}:{x:number;y:number}){
  const hit=hits.find(h=>x>=h.left&&x<=h.right&&y>=h.top&&y<=h.bottom);
  if(!hit)return [];
  const same=hits.filter(h=>h.info.time===hit.info.time&&h.info.price===hit.info.price);
  const signals=same.filter(h=>!h.info.endpoint);
  return (signals.length?signals:same).map(({info})=>{
   const f=data.analysis?.fractals.find(v=>v.time===info.time&&v.top===info.top&&v.price===info.price);
   const pen=data.analysis?.pens.find(v=>v.to===info.time&&v.p1===info.price&&(v.p1>v.p0)===info.top);
   const spacing=info.endpoint&&f&&data.analysis&&skipped.get(f.time)===f.price
    ?spacingEvidence(data.analysis,bars,f):undefined;
   return {...info,spacing,leg:info.source==='锁定笔'?pen:undefined,fractal:f?.known_bar??info.preview?.fractal_at??undefined,firstSeen:f?.first_seen_at,penKnown:pen?.known_bar};
  });
 }
 function cross({point,paneIndex}:MouseEventParams<Time>){
  const next=point&&!paneIndex?hits.find(b=>(b.hint||!b.info.endpoint)&&point.x>=b.left&&point.x<=b.right&&point.y>=b.top&&point.y<=b.bottom)?.id??'':'';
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
   // Extend to the next window's first endpoint only if the two paths agree.
   const joint=mode==='reference'?newer?.strokes[0]:newer?.analysis?.pens[0];
   const shared=joint&&(Array.isArray(joint)
    ?data.strokes.some(([t,p])=>t===joint[0]&&p===joint[1])?joint[0]:null
    :data.analysis?.pens.some(p=>p.to===joint.from&&p.p1===joint.p0)?joint.from:null);
   const endTime=shared??until;
   rightEdge=Infinity;
   if(endTime!==undefined){
    const edge=x(endTime);
    if(edge!==null){rightEdge=edge;c.beginPath();c.rect(0,0,Math.max(0,edge),mediaSize.height);c.clip()}
   }
   c.font='11px system-ui';c.textAlign='center';
   hits=[];
   let detail:(()=>void)|undefined;
   // Keep the hit area fixed while the readout is open.
   const showSignals=opts.signals!==false;
   const occupied:{x:number;y:number;w:number;h:number}[]=[];
   const grouped=new Map<string,ChanPoint[]>();
   function signal(t:number,p:number,name:string,invalid:boolean,tag:string,boundary?:number,known?:number,extra:Partial<ChanPoint>={}){
    if((opts.pointSide==='sell'&&name.endsWith('买'))||(opts.pointSide==='buy'&&name.endsWith('卖')))return;
    const top=name.endsWith('卖')||name.endsWith('顶背');
    const key=[t,p,top,name.endsWith('背')].join('/');
    const group=grouped.get(key)??[];
    if(extra.preview&&(group.some(v=>v.name===name)||hits.some(h=>h.info.time===t&&h.info.price===p&&h.info.name.startsWith(name))))return;
    const info={time:t,price:p,top,name,status:invalid?'失效':tag,known,boundary,source:mode==='reference'?'参考笔':'锁定笔',...extra};
    if(group.some(v=>v.name===name&&v.source===info.source&&v.status===info.status&&v.boundary===boundary))return;
    group.push(info);grouped.set(key,group);
   }
   function drawGroup(group:ChanPoint[]){
    const order=['趋','盘','笔','一','二','类','三'];
    group.sort((a,b)=>order.indexOf(a.name[0])-order.indexOf(b.name[0]));
    const {time:t,price:p,top}=group[0];
    const l=x(t),u=y(p);
    if(l===null||u===null||l<0||l>mediaSize.width||u<0||u>mediaSize.height)return;
    const div=group[0].name.endsWith('背'),buy=!top,dir=buy?1:-1;
    const invalid=group.every(v=>v.status==='失效');
    const lead=group[0];
    const color=invalid?'#8793a8':!div?(buy?'#ef5366':'#10ab92'):
     lead.penDiv?'#ffc247':lead.trend?'#ff646b':'#bd90ff';
    const names=[...new Set(group.map(v=>v.name))];
    const label=div?names.map(name=>{
     const pending=group.filter(v=>v.name===name).every(v=>v.penDiv?.pending||v.status==='待确认'||v.status==='预警');
     return name+(pending?'?':'');
    }).join('/'):names.map(name=>{
     const states=group.filter(v=>v.name===name).map(v=>v.status);
     return name+(states.includes('锁笔')?'':states.every(s=>s==='失效')?'×':'?');
    }).join('/');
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
    const id=[t,p,label].join('/');
    for(const info of group)hits.push({left:cx-w/2-3,right:cx+w/2+3,top:Math.min(u-3,mid-h/2-3),bottom:Math.max(u+3,mid+h/2+3),id,info});
    if(hover===id)detail=()=>{
     const rows=group.length>1?[label+' '+p.toFixed(2),'点击查看各点依据']:[group[0].name+'·'+group[0].status+' '+p.toFixed(2)];
     const {name,boundary,known}=group[0];
     if(group.length===1&&(name==='三买'||name==='三卖')&&boundary!=null)
      rows.push((buy?'上沿 ':'下沿 ')+boundary.toFixed(2));
     if(group.length===1&&known!=null)rows.push('确认 '+clock.format(known*1000));
     const width=Math.max(...rows.map(r=>c.measureText(r).width))+14,height=rows.length*16+8;
     const left=cx+w/2+8+width<mediaSize.width?cx+w/2+8:Math.max(0,cx-w/2-8-width);
     const top=Math.max(0,Math.min(mediaSize.height-height,mid-height/2));
     c.fillStyle='#192435ee';c.fillRect(left,top,width,height);
     c.fillStyle='#fff';c.textAlign='left';
     rows.forEach((row,i)=>c.fillText(row,left+7,top+12+i*16));
    };
   }
   function endpoint(time:number,price:number,top:boolean,px:number,py:number){
    hits.push({left:px-5,right:px+5,top:py-5,bottom:py+5,id:'pivot'+time,
     info:{time,price,top,endpoint:true,name:top?'顶分型':'底分型',source:mode==='reference'?'参考笔':'锁定笔',status:'笔端点'}});
   }
   const level=sensitivity(opts);
   const localPens=opts.penDiv===false||(level==='strict'&&opts.penDiv!==true)||data.stale||data.analysis?.data_quality?.stale
    ?[]:((mode==='reference'?data:data.analysis)?.pen_divergences??[]).filter(d=>
      d.votes>=(level==='early'?1:2)&&(!d.pending||level!=='strict'));
   for(const d of localPens){
    signal(d.time,d.price,d.side==='top'?'笔顶背':'笔底背',false,d.known_bar!=null?'锁笔':d.pending?'待反向笔':'参考笔端',
     undefined,d.known_bar??undefined,{penDiv:d});
   }
   function divergence(d:ReturnType<typeof comparisons>[number]){
    const name=(d.trend?'趋':'盘')+(d.side==='top'?'顶背':'底背');
    signal(d.pivot,d.price,name,false,d.state==='confirmed'?'锁笔':d.state==='pending'?'待确认':'参考候选',
     undefined,'known_bar' in d?d.known_bar:undefined,
     {ratio:d.ratio,trend:d.trend,opposite:'opposite' in d?d.opposite:undefined});
   }
   // A finer locked path can contain an entire reversal inside one reference pen.
   // Only overlay points whose supporting turn exists on the displayed path.
   function matchesPath(p:{kind:string;time:number;price:number;parent_time?:number|null},live=false){
    if(mode!=='reference')return true;
    const path=data.strokes;
    let i=path.findIndex(([t,price])=>t===p.time&&price===p.price);
    if(i<0&&live&&path.length&&p.time>path[path.length-1][0])i=path.length;
    if(i<0)return false;
    const buy=p.kind.endsWith('买');
    const prior=path[i-1];
    if(!prior)return !p.kind.startsWith('二')&&!!path[1]&&(buy?p.price<path[1][1]:p.price>path[1][1]);
    if(buy?p.price>=prior[1]:p.price<=prior[1])return false;
    if(!p.kind.startsWith('二'))return true;
    const origin=path[i-2];
    if(!origin||origin[0]!==p.parent_time||(buy?p.price<=origin[1]:p.price>=origin[1]))return false;
    if(live)return true;
    const leg=data.analysis?.pens.find(v=>v.to===p.time&&v.p1===p.price);
    return leg?.from===prior[0]&&leg.p0===prior[1];
   }
   function finish(){
    const a=data.analysis;
    if(a&&!data.stale&&!a.data_quality?.stale){
     const supplement=level!=='strict'&&!a.data_quality?.issues?.length;
     for(const p of a.signals){
      if(p.state==='confirmed'?!showSignals:p.state!=='invalid'||!opts.invalidSignals)continue;
      if(mode==='reference'&&(!supplement||!['一买','一卖','二买','二卖'].includes(p.kind)||!matchesPath(p)))continue;
      signal(p.time,p.price,p.kind,p.state==='invalid','锁笔',p.invalidation,p.known_bar,
       {invalidAt:p.invalidated_at,source:'锁定笔',parentTime:p.parent_time??undefined});
     }
     if(supplement){
      for(const p of a.swing_candidates??[]){
       if(level==='balanced'&&p.sensitivity==='early')continue;
       if(!matchesPath(p))continue;
       const invalid=p.invalid_at!=null;
       if(invalid?!opts.invalidSignals:!showSignals)continue;
       signal(p.time,p.price,p.kind,invalid,'候选',p.boundary,undefined,
        {swing:p,source:'中枢核心迁移',parentTime:p.parent_time,invalidAt:p.invalid_at});
      }
      for(const p of a.previews??[]){
       if(level==='balanced'&&p.sensitivity==='early')continue;
       const div=p.kind.endsWith('背');
       if(p.kind.startsWith('二')){
        const parent=a.signals.find(v=>v.kind==='一'+p.kind.slice(-1)&&v.price===p.boundary&&v.time<p.time&&v.state==='confirmed');
        if(!matchesPath({...p,parent_time:parent?.time},true))continue;
       }else if(p.kind.startsWith('一')&&!matchesPath(p,true))continue;
       const trend=p.metrics?.trend===true;
       if(div?!showDivergence(opts,trend):!showSignals)continue;
       const name=div?(trend?'趋':'盘')+p.kind:p.kind;
       signal(p.time,p.price,name,false,'预警',p.boundary,undefined,{preview:p,trend,source:'新笔预警'});
      }
      // A reference chart may use different pens. Add the matching locked
      // third point only when the same side, time and price have a second.
      if(mode==='reference')for(const p of a.signals){
       if(!p.kind.startsWith('三')||p.state!=='confirmed'||!showSignals)continue;
       const group=grouped.get([p.time,p.price,p.kind.endsWith('卖'),false].join('/'));
       if(group?.some(v=>v.name==='二'+p.kind.slice(-1)&&v.status!=='失效'))
        signal(p.time,p.price,p.kind,false,'锁笔',p.invalidation,p.known_bar,{source:'锁定笔'});
      }
     }
    }
    for(const group of grouped.values())drawGroup(group);
    if(endTime!==undefined)hits=hits.filter(h=>h.info.time<endTime);
    const marker=!hover?undefined:hits.find(h=>h.id===hover&&h.hint);
    if(marker?.hint){
     const w=c.measureText(marker.hint).width+14;
     const left=Math.max(0,Math.min(mediaSize.width-w,marker.left+7-w/2));
     const top=marker.top>=26?marker.top-26:marker.bottom+4;
     c.fillStyle='#192435ee';c.fillRect(left,top,w,22);
     c.fillStyle='#fff';c.textAlign='left';c.textBaseline='middle';
     c.fillText(marker.hint,left+7,top+11);
    }
    detail?.();c.restore();
   }
   // The incoming stroke is historical context, never a fourth seed leg.
   function drawEntry(time:number|null|undefined,left:number,top:number,bottom:number,color:string){
    if(time==null)return;
    const at=x(time);
    if(at===null||at>=left)return;
    c.save();c.setLineDash([4,3]);c.strokeStyle=color+'aa';c.fillStyle=color+'12';
    c.fillRect(at,top,left-at,bottom-top);
    c.strokeRect(at,top,left-at,bottom-top);c.restore();
   }
   const a=data.analysis;
   if(a){
    const levels=mode==='recursive'
     ?opts.centers===false?[]:selectedLevels(a,opts.centerLevel)
     :[...(mode==='confirmed'&&opts.centers!==false?[{level:0,centers:a.centers}]:[]),
       ...(opts.segmentCenters===true?selectedLevels(a,1):[])];
    for(const {level,centers} of levels){
     const color=['#9270cf','#009790','#ca8026','#6974de'][level]??'#ae5189';
     c.strokeStyle=color;c.lineWidth=1;
     for(const z of centers){
      const end=level===0?penBandEnd(z,a.pens):z.last_bar;
      const l=x(z.origin_time),r=x(end),t=y(z.high),b=y(z.low);
      if(l===null||r===null||t===null||b===null||r<=l)continue;
      drawEntry(z.entry_start,l,t,b,color);
      // The original three legs fix the core. Additional legs extend its
      // duration, never its price range. Keep the outline continuous.
      const seed=level===0&&z.formed_bar>z.origin_time&&z.formed_bar<end?x(z.formed_bar):null;
      if(seed!==null&&seed>l&&seed<r){
       c.fillStyle=color+'38';c.fillRect(l,t,seed-l,b-t);
       c.fillStyle=color+'12';c.fillRect(seed,t,r-seed,b-t);
       c.fillStyle=color+'98';c.fillRect(seed,t,1,b-t);
      }else{c.fillStyle=color+'28';c.fillRect(l,t,r-l,b-t)}
      c.strokeRect(l,t,r-l,b-t);
      if((mode==='recursive'||level===1)&&r-l>24){c.fillStyle=color;c.fillText(level===1&&r-l>66?'线段中枢':level?'L'+level:'笔',Math.max(l,0)+(level===1&&r-l>66?29:11),t-3)}
     }
    }
    if(pending.length&&levels.some(layer=>layer.level===0)){
     const band=pendingBand(a,pending);
     if(band){
      const l=x(band.from),r=x(band.to),t=y(band.high),b=y(band.low);
      if(l!==null&&r!==null&&t!==null&&b!==null&&r>l&&b>t){
       c.save();c.setLineDash([5,4]);c.strokeStyle='#9670cd';c.lineWidth=1;
       c.strokeRect(l,t,r-l,b-t);
       if(r-Math.max(0,l)>56){
        c.fillStyle='#9670cd';c.fillText('待确认',Math.max(0,l)+20,t-4);
       }
       c.restore();
      }
     }
    }
   }
   function drawSegments(){
    if(!opts.segments||!a?.segments?.length)return;
    c.setLineDash([]);c.strokeStyle='#d98a21';c.lineWidth=2;
    for(const leg of a.segments){
     const r=x(leg.to),t=y(leg.p0),b=y(leg.p1);
     if(r===null||t===null||b===null)continue;
     let l:number|null=x(leg.from);
     if(l===null){
      // A long confirmed leg may start before the loaded candles. Convert
      // the exact pen spans to chart pixels, never interpolate wall time
      // across holidays or stitch together disconnected chains.
      const step=chart.timeScale().options?.().barSpacing;
      if(!step)continue;
      let start=leg.from,span=0;
      for(const pen of a.pens){
       if(pen.from!==start)continue;
       if(!pen.raw_gap||pen.to>leg.to)break;
       span+=pen.raw_gap;start=pen.to;
       if(start===leg.to)break;
      }
      if(start!==leg.to)continue;
      l=r-span*step;
     }
     if(l>=r)continue;
     c.beginPath();c.moveTo(l,t);c.lineTo(r,b);c.stroke();
    }
   }
   if(mode!=='reference'){
    if(!a){c.restore();return}
    const dots=new Map<number,number>();
    c.strokeStyle='#638ac3';c.lineWidth=1.25;
    for(const leg of a.pens){
     if(showFractals){dots.set(leg.from,leg.p0);dots.set(leg.to,leg.p1)}
     if(opts.pens===false)continue;
     const l=x(leg.from),r=x(leg.to),t=y(leg.p0),b=y(leg.p1);
     if(l===null||r===null||t===null||b===null)continue;
     c.beginPath();c.moveTo(l,t);c.lineTo(r,b);c.stroke();
    }
    if(pending.length){
     c.save();
     for(let i=1;i<pending.length;i++){
      const prev=pending[i-1],end=pending[i];
      const l=x(prev.time),r=x(end.time),t=y(prev.price),b=y(end.price);
      if(l===null||r===null||t===null||b===null||r<=l)continue;
      const live=i===2||end.time!==a.tail?.time;
      c.lineWidth=1.8;c.strokeStyle=live?'#399fce':'#547fd1';c.setLineDash(live?[2,3]:[6,4]);
      c.beginPath();c.moveTo(l,t);c.lineTo(r,b);c.stroke();
      c.setLineDash([]);c.beginPath();c.arc(r,b,3.5,0,Math.PI*2);c.stroke();
      hits.push({left:r-6,right:r+6,top:b-6,bottom:b+6,id:'pending'+end.time,
       info:{...end,endpoint:true,name:live?'发展中走势':'待确认笔',source:'虚线预览',status:live?'极值可能变化':'尚未锁定'}});
     }
     c.restore();
    }
    drawSegments();
    const labels=comparisons(data,opts);
    const marked=new Set([...labels.map(d=>d.pivot),...localPens.map(d=>d.time)]);
    for(const f of a.fractals){
     const px=x(f.time),py=y(f.price);
     if(px===null||py===null)continue;
     c.fillStyle=f.top?'#d34b61':'#13967c';
     if(dots.get(f.time)===f.price){c.beginPath();c.arc(px,py,2.5,0,2*Math.PI);c.fill();endpoint(f.time,f.price,f.top,px,py)}
     if(opts.pens!==false&&opts.skippedExtremes!==false&&skipped.get(f.time)===f.price){
      const fxVisible=(f.top?opts.topFx:opts.bottomFx)&&!marked.has(f.time);
      const cy=py+(f.top?-1:1)*(fxVisible?23:7);
      c.save();c.strokeStyle='#ba8126';c.lineWidth=1.5;
      c.beginPath();c.moveTo(px,cy-4);c.lineTo(px+4,cy);c.lineTo(px,cy+4);c.lineTo(px-4,cy);c.lineTo(px,cy-4);c.stroke();c.restore();
      const name=f.top?'笔内高点':'笔内低点',status='分型间距不足，未成笔';
      hits.push({left:px-7,right:px+7,top:cy-7,bottom:cy+7,id:'skip'+f.time,
       hint:name+' '+f.price+' · '+status,info:{time:f.time,price:f.price,top:f.top,endpoint:true,
        name,source:f.top?'顶分型':'底分型',status}});
     }
     if((f.top?opts.topFx:opts.bottomFx)&&!marked.has(f.time)){
      const labelY=py+(f.top?-7:15);
      c.fillText(f.top?'顶':'底',px,labelY);
      if(dots.get(f.time)!==f.price)hits.push({left:px-6,right:px+6,top:Math.min(py,labelY)-6,bottom:Math.max(py,labelY)+6,
       id:'fx'+f.time,info:{time:f.time,price:f.price,top:f.top,endpoint:true,name:f.top?'顶分型':'底分型',
        source:'新笔分型',status:'分型成立 · 不是锁笔信号'}});
     }
    }
    for(const d of labels)divergence(d);
    finish();return;
   }
   c.strokeStyle='#9270cf';c.lineWidth=1;
   if(opts.centers!==false)for(const zone of data.platforms){
    // Platform bounds index the returned stroke endpoints, including clipped windows.
    const start=data.strokes[zone.start],end=data.strokes[zone.end];
    if(!start||!end)continue;
    const left=x(zone.band_start??zone.origin_time??start[0])??x(start[0]);
    const right=x(end[0]),top=y(zone.high),bottom=y(zone.low);
    if(left===null||right===null||top===null||bottom===null||right<=left)continue;
    drawEntry(zone.entry_start,left,top,bottom,'#9270cf');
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
   if(opts.referenceSegments===true){
    c.strokeStyle='#ad742e';c.lineWidth=1.5;
    for(const seg of data.segments??[]){
     const a=data.strokes[seg.start],b=data.strokes[seg.end];
     if(!a||!b)continue;
     const l=x(a[0]),r=x(b[0]),t=y(a[1]),u=y(b[1]);
     if(l===null||r===null||t===null||u===null)continue;
     c.setLineDash(seg.confirmed==null?[3,5]:[9,4]);
     c.beginPath();c.moveTo(l,t);c.lineTo(r,u);c.stroke();
    }
   }
   drawSegments();
   c.setLineDash([]);
   if(showFractals){
    for(const [i,[time,price]] of data.strokes.entries()){
     const adjacent=data.strokes[i===0?1:i-1];
     const px=x(time),py=y(price);
     if(!adjacent||px===null||py===null)continue;
     const peak=price>adjacent[1];
     c.fillStyle=peak?'#d34b61':'#13967c';
     c.beginPath();c.arc(px,py,2.5,0,2*Math.PI);c.fill();endpoint(time,price,peak,px,py);
    }
   }
   c.font='11px system-ui';c.textAlign='center';
   const labels=comparisons(data,opts);
   const marked=new Set([...labels.map(d=>d.pivot),...localPens.map(d=>d.time)]);
   for(const [time,price,peak,pending] of data.inclusion?.turns??[]){
    if(!(peak?opts.topFx:opts.bottomFx)||marked.has(time))continue;
    const px=x(time),py=y(price);
    if(px===null||py===null)continue;
    c.fillStyle=peak?'#d34b61':'#13967c';
    c.fillText(pending?'○':peak?'顶':'底',px,py+(peak?-7:15));
   }
   for(const d of labels)divergence(d);
   if(!data.stale&&(showSignals||opts.invalidSignals)){
    for(const p of [...(data.candidates??[]),...(data.observations??[])]){
     const point=data.strokes[p.index];
     if(!point)continue;
     if(p.state==='invalid'?opts.invalidSignals:showSignals&&(p.state==='candidate'||p.state==='pending'||p.state==null))
      signal(point[0],point[1],p.kind,p.state==='invalid',p.state==='pending'?'待':'候选',p.boundary??p.invalidation,undefined,{opposite:p.opposite_time,invalidAt:p.invalid_at,parentTime:p.first_time});
    }
   }
   finish();
  });
 }})};
 return {inspect,pickPen,setCandles,update(settings){hits=[];opts=settings;refreshPath();showFractals=opts.fractals!==false;hover='';host?.requestUpdate()},
  attached(p){
   host=p;p.chart.subscribeCrosshairMove?.(cross);
   // Async archive reads may finish after the last chart frame, including after hours.
   p.requestUpdate?.();
  },
  detached(){host?.chart.unsubscribeCrosshairMove?.(cross);host=undefined;hits=[];hover=''},paneViews:()=>[view]};
}

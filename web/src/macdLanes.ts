// Browser-only placement. Widths come from the active canvas font in CSS pixels.
// Neither the series samples nor the WASM signal times are adjusted here.
type Item={x:number;width:number};
export function packLane<T extends Item>(items:T[],width:number){
 if(!items.length||width<=0)return [];
 const sorted=items.slice().sort((a,b)=>a.x-b.x);
 const inset=Math.min(3,width*.02),available=width-inset*2;
 const scale=Math.min(1,available/sorted.reduce((sum,item)=>sum+item.width,0));
 // Merge colliding runs around their mean anchor. A second clamp keeps the
 // first and last label fully visible even when their bars sit on an edge.
 const blocks:{first:number;last:number;center:number}[]=[];
 let offset=0;
 const result=sorted.map((item,i)=>{
  const span=item.width*scale,mid=offset+span/2;
  offset+=span;
  const run={first:i,last:i,center:item.x-mid};
  while(blocks.length&&blocks[blocks.length-1].center>run.center){
   const prior=blocks.pop()!;
   const a=prior.last-prior.first+1,b=i-run.first+1;
   run.center=(prior.center*a+run.center*b)/(a+b);
   run.first=prior.first;
  }
  blocks.push(run);
  return {item,cx:mid,span};
 });
 for(const {first,last,center} of blocks){
  const shift=inset+Math.max(0,Math.min(available-offset,center-inset));
  for(let i=first;i<=last;i++)result[i].cx+=shift;
 }
 return result;
}

export type LaneOptions={upper:boolean;lower:boolean;numbers:boolean;icons:boolean};
export function macdBands(height:number,top:number,bottom:number,flags:LaneOptions,dense=false){
 const topEdge=Math.max(0,top*height),room=Math.max(0,height-topEdge);
 const band=dense?43:26;
 const wanted=(flags.upper?band:0)+(flags.lower?band:0)+(flags.numbers?15:0)+(flags.icons?21:0);
 const scale=wanted?Math.min(1,room*.685/wanted):1;
 const upper=flags.upper?band*scale:0,lower=flags.lower?band*scale:0;
 const nums=flags.numbers?15*scale:0,icons=flags.icons?21*scale:0;
 return {
  scale,dense,upperText:topEdge+6*scale,upperDot:topEdge+(dense?16:18)*scale,
  numbers:topEdge+upper+nums*.5,
  icons:height-lower-icons*.5,
  lowerText:height-(dense?7:9)*scale,lowerDot:height-(dense?17:21)*scale,
  above:upper+nums+2*scale,below:Math.max(0,lower+icons+2*scale-bottom*height),
 };
}

export type SignalPoint={x:number;y:number;text:string;color:string;left?:number;right?:number;labelY?:number};
export type Caption={x:number;label:string;hint:string;color:string};
// Filled by the comparison background pass and consumed by the foreground of the same pane.
export type ComparisonCaption={current:Caption|null};
type Glyph={x:number;flag:number;color:string;hint:string};
type Count={x:number;label:string;hint:string};
type Draw={
 ctx:CanvasRenderingContext2D;width:number;bands:ReturnType<typeof macdBands>;muted:string;
 labels:[Caption[],Caption[]];icons:Glyph[];counts:Count[];dots:SignalPoint[];
 symbol:(flag:number,color:string)=>void;
};

export function drawLanes({ctx,width,bands,muted,labels,icons,counts,dots,symbol}:Draw){
 const {scale}=bands;
 const font=' "Microsoft YaHei","PingFang SC",sans-serif';
 ctx.save();ctx.textAlign='center';ctx.textBaseline='middle';
 const guide=(x:number,y:number,x2:number,y2:number,color:string)=>{
  ctx.save();ctx.lineWidth=1;ctx.globalAlpha=.56;ctx.strokeStyle=color;
  ctx.beginPath();ctx.moveTo(x,y);ctx.lineTo(x2,y2);ctx.stroke();ctx.restore();
 };
 for(const [side,list] of labels.entries()){
  ctx.font='500 '+Math.max(8,11*scale)+'px'+font;
  const entries=list.slice().sort((a,b)=>a.x-b.x).map(d=>({...d,width:d.label?ctx.measureText(d.label).width+9:9}));
  // At a wide time range, alternate crowded runs between two separate baselines.
  // Keep every leader within its own row, including simultaneous signals.
  const rows=[[] as typeof entries,[] as typeof entries];
  const edges=[-Infinity,-Infinity];
  for(const entry of entries){
   const slot=bands.dense&&entry.x-entry.width/2<edges[0]&&edges[1]<edges[0]?1:0;
   rows[slot].push(entry);
   edges[slot]=Math.max(edges[slot]+entry.width,entry.x+entry.width/2);
  }
  rows.forEach((items,index)=>{
   const dy=index*(side?-21:21)*scale;
   const row=(side?bands.lowerText:bands.upperText)+dy,anchor=(side?bands.lowerDot:bands.upperDot)+dy;
   const layouts=packLane(items.filter(d=>d.label),width);
   for(const {item,cx,span} of layouts){
    const target=Math.max(1,span-5);
    const end=row+(side?-1:1)*6*scale;
    guide(item.x,anchor,cx,end,item.color);
    ctx.fillStyle=item.color;ctx.fillText(item.label,cx,row,target);
    dots.push({x:item.x,y:anchor,text:item.hint,color:item.color,left:cx-target/2,right:cx+target/2,labelY:row});
   }
   for(const item of items){
    const radius=(bands.dense?2.4:3)*scale;
    ctx.beginPath();ctx.arc(item.x,anchor,radius,0,2*Math.PI);
    ctx.fillStyle=item.color;ctx.fill();
    if(!item.label)dots.push({x:item.x,y:anchor,text:item.hint,color:item.color});
   }
  });
 }
 const placed=packLane(icons.map(d=>({...d,width:19*scale})),width);
 for(const {item,cx,span} of placed){
  const y=bands.icons;
  const ratio=Math.min(scale,span/18);
  if(Math.abs(cx-item.x)>2)guide(item.x,y-10*scale,cx,y-6*scale,item.color);
  ctx.save();ctx.translate(cx,y);ctx.scale(ratio,ratio);
  symbol(item.flag,item.color);ctx.restore();
  dots.push({x:cx,y,text:item.hint,color:item.color});
 }
 ctx.fillStyle=muted;ctx.font='600 '+Math.max(8,10*scale)+'px'+font;
 for(const {item,cx,span} of packLane(counts.map(d=>({...d,width:ctx.measureText(d.label).width+4})),width)){
  if(Math.abs(cx-item.x)>3)guide(item.x,bands.numbers+8*scale,cx,bands.numbers+5*scale,muted);
  ctx.fillText(item.label,cx,bands.numbers,Math.max(1,span-2));
  dots.push({x:cx,y:bands.numbers,text:item.hint,color:muted});
 }
 ctx.restore();
}

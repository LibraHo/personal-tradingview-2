// Include both edges of a free selection. For anchored pens follow Chan Momentum (start, end].
export type Candle={time:number;high:number;low:number;close:number};
export type Anchor={time:number;price:number};
export type Pen={from:number;to:number;p0:number;p1:number;source:'参考'|'锁定'|'暂定'|'手选'|'框选'};
export type XY={x:number;y:number};
type Lines={macd:readonly number[];hist:readonly number[]};

export function distanceToPen(p:XY,x:number,y:number,u:number,v:number){
 const dx=u-x,dy=v-y;
 const t=Math.max(0,Math.min(1,((p.x-x)*dx+(p.y-y)*dy)/(dx*dx+dy*dy||1)));
 return Math.hypot(p.x-x-t*dx,p.y-y-t*dy);
}
export function manualPen(a:Anchor,b:Anchor):Pen{
 const [start,end]=a.time<b.time?[a,b]:[b,a];
 return {from:start.time,to:end.time,p0:start.price,p1:end.price,source:'手选'};
}
export function choosePen(pens:Pen[],pen:Pen):Pen[]|string{
 if(pen.from>=pen.to||pen.p0===pen.p1)return '请选择不同时间、不同价格的端点';
 if(pens.length!==1)return [pen];
 const [a,c]=pens[0].from<pen.from?[pens[0],pen]:[pen,pens[0]];
 if((a.p1>a.p0)!==(c.p1>c.p0))return '请选择另一条同向笔';
 if(a.to>=c.from)return '两段应分开，不能重复或重叠';
 return [a,c];
}
export function freeRange(bars:readonly Candle[],left:number,right:number):Pen|null{
 const lo=Math.min(left,right),hi=Math.max(left,right);
 const first=bars.find(b=>b.time>=lo);
 if(!first||first.time>hi)return null;
 let last=first;
 for(const b of bars){
  if(b.time>hi)break;
  last=b;
 }
 return {source:'框选',from:first.time,to:last.time,p0:first.close,p1:last.close};
}
export function measurePen(bars:readonly Candle[],lines:Lines,pen:Pen,side?:1|-1){
 const start=bars.findIndex(b=>b.time===pen.from),end=bars.findIndex(b=>b.time===pen.to);
 const range=pen.source==='框选';
 if(start<0||end<start||(!range&&end===start))return null;
 const sign=range?(side??(pen.p1>=pen.p0?1:-1)):pen.p1>pen.p0?1:-1;
 let positive=0,negative=0,high=-Infinity,low=Infinity;
 let area=0,peak=0,dif=-Infinity;
 for(let i=range?start:start+1;i<=end;i++){
  positive+=Math.max(0,lines.hist[i]);negative+=Math.max(0,-lines.hist[i]);
  high=Math.max(high,bars[i].high);low=Math.min(low,bars[i].low);
  const h=Math.max(0,lines.hist[i]*sign);
  area+=h;peak=Math.max(peak,h);
  dif=Math.max(dif,lines.macd[i]*sign);
 }
 if(!Number.isFinite(area)||!Number.isFinite(dif))return null;
 const steps=end-start;
 const p0=range?bars[start].close:pen.p0,p1=range?bars[end].close:pen.p1;
 return {...pen,p0,p1,sign,count:steps+Number(range),area,peak,positive,negative,high,low,dif:dif*sign,warm:start>=34,
  slope:!steps||p0===0?null:100*(p1-p0)/Math.abs(p0)/steps};
}
export type Strength=NonNullable<ReturnType<typeof measurePen>>;
export function compareStrength(a:Strength,c:Strength){
 const extreme=a.source==='框选'?(a.sign>0?c.high>a.high:c.low<a.low):(c.p1-a.p1)*a.sign>0;
 const votes=a.warm&&c.warm&&a.area>0?
  Number(c.area<a.area)+Number(c.peak<a.peak)+Number((c.dif-a.dif)*a.sign<0):null;
 return {extreme,votes};
}

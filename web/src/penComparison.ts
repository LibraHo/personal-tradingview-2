// UI measurements use the same (start, end] convention as Chan Momentum.
export type Candle={time:number;high:number;low:number;close:number};
export type Anchor={time:number;price:number};
export type Pen={from:number;to:number;p0:number;p1:number;source:'参考'|'锁定'|'暂定'|'手选'};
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
export function measurePen(bars:readonly Candle[],lines:Lines,pen:Pen){
 const start=bars.findIndex(b=>b.time===pen.from),end=bars.findIndex(b=>b.time===pen.to);
 if(start<0||end<=start)return null;
 const sign=pen.p1>pen.p0?1:-1;
 let area=0,peak=0,dif=-Infinity;
 for(let i=start+1;i<=end;i++){
  const h=Math.max(0,lines.hist[i]*sign);
  area+=h;peak=Math.max(peak,h);
  dif=Math.max(dif,lines.macd[i]*sign);
 }
 if(!Number.isFinite(area)||!Number.isFinite(dif))return null;
 const count=end-start;
 return {...pen,sign,count,area,peak,dif:dif*sign,warm:start>=34,
  slope:pen.p0===0?null:100*(pen.p1-pen.p0)/Math.abs(pen.p0)/count};
}
export type Strength=NonNullable<ReturnType<typeof measurePen>>;
export function compareStrength(a:Strength,c:Strength){
 const extreme=(c.p1-a.p1)*a.sign>0;
 const votes=a.warm&&c.warm&&a.area>0?
  Number(c.area<a.area)+Number(c.peak<a.peak)+Number((c.dif-a.dif)*a.sign<0):null;
 return {extreme,votes};
}

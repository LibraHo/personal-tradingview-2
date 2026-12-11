import type {IChartApi} from 'lightweight-charts';

export type CursorEngine={
 cursor_assign(slot:number,value:number):void;cursor_value(slot:number):number;
 cursor_origin(x:number,y:number):void;cursor_show():void;cursor_clear(last:number):void;
 cursor_changed(x:number,y:number,index:number,price:number,samePane:boolean):boolean;
 cursor_bound(best:number,candidate:number,left:boolean):number;
 cursor_side(x:number,leftX:number,rightX:number,hasLeft:boolean,hasRight:boolean):number;
};

type Host=Record<string,any>;
const development={
 model:'_private__model',cross:'_internal_crosshairSource',x:'_private__x',y:'_private__y',price:'_private__price',
 index:'_private__index',ox:'_private__originX',oy:'_private__originY',visible:'_private__visible',subscribed:'_private__subscribed',
 origin:'_internal_saveOriginCoord',clearOrigin:'_internal_clearOriginCoord',position:'_internal_setPosition',clear:'_internal_clearPosition',
 snap:'_internal_snapToVisibleSeriesIfNeeded',pane:'_private__pane',update:'_internal_updateAllViews',options:'_private__options',
 scale:'_internal_defaultPriceScale',empty:'_internal_isEmpty',first:'_internal_firstValue',toY:'_internal_priceToCoordinate',
 time:'_internal_timeScale',toX:'_internal_indexToCoordinate',series:'_internal_serieses',visibleSeries:'_internal_visibleSerieses',
 bars:'_internal_bars',last:'_internal_lastIndex',search:'_internal_search',rowIndex:'_internal_index',
};
const production:typeof development={
 model:'sn',cross:'Vd',x:'bn',y:'Sn',price:'fn',index:'pn',ox:'xn',oy:'Cn',visible:'vn',subscribed:'wn',origin:'In',
 clearOrigin:'Vn',position:'An',clear:'zn',snap:'Fn',pane:'yt',update:'Nn',options:'yn',scale:'kn',empty:'Zi',first:'Lt',toY:'Nt',
 time:'Et',toX:'jt',series:'Jn',visibleSeries:'Wn',bars:'Un',last:'Qn',search:'Hn',rowIndex:'$n',
};

export function installCrosshairPosition(chart:IChartApi,engine:CursorEngine,dev:boolean){
 const f=dev?development:production;
 const model=(chart.timeScale() as unknown as Host)[f.model],cursor=model[f.cross]();
 if(typeof cursor[f.position]!=='function'||typeof cursor[f.snap]!=='function')throw Error('Unsupported chart crosshair host');
 // Existing price/time label callbacks capture these fields. Expose the same
 // properties while keeping the authoritative state in the chart's WASM instance.
 [f.x,f.y,f.price,f.index,f.ox,f.oy,f.visible,f.subscribed].forEach((key,slot)=>{
  engine.cursor_assign(slot,Number(cursor[key]));
  Object.defineProperty(cursor,key,{enumerable:true,configurable:true,
   get:slot<6?()=>engine.cursor_value(slot):()=>!!engine.cursor_value(slot),
   set:(v:number|boolean)=>engine.cursor_assign(slot,Number(v))});
 });
 cursor[f.origin]=(x:number,y:number)=>engine.cursor_origin(x,y);
 cursor[f.clearOrigin]=()=>engine.cursor_origin(NaN,NaN);
 cursor[f.position]=(index:number,price:number,pane:Host|null)=>{
  engine.cursor_show();
  const oldX=cursor[f.x],oldY=cursor[f.y],oldPrice=cursor[f.price],oldIndex=cursor[f.index],oldPane=cursor[f.pane];
  const scale=pane&&!pane[f.scale]()[f.empty]()?pane[f.scale]():null;
  cursor[f.index]=index;cursor[f.x]=isNaN(index)?NaN:model[f.time]()[f.toX](index);
  cursor[f.pane]=pane;
  const anchor=scale===null?null:scale[f.first]();
  if(anchor!==null){cursor[f.price]=price;cursor[f.y]=scale[f.toY](price,anchor)}
  else {cursor[f.price]=NaN;cursor[f.y]=NaN}
  if(engine.cursor_changed(oldX,oldY,oldIndex,oldPrice,oldPane===cursor[f.pane]))cursor[f.update]();
 };
 cursor[f.clear]=()=>{
  cursor[f.visible]=false;
  let last:number|null=null;
  for(const source of model[f.series]()){
   const i=source[f.bars]()[f.last]();
   if(i!==null)last=last===null?i:Math.max(last,i);
  }
  engine.cursor_clear(last??NaN);cursor[f.pane]=null;cursor[f.update]();
 };
 cursor[f.snap]=(index:number)=>{
  if(!cursor[f.options].doNotSnapToHiddenSeriesIndices)return index;
  const scale=model[f.time]();
  let left=NaN,right=NaN;
  for(const source of model[f.visibleSeries]()){
   const a=source[f.bars]()[f.search](index,-1);
   if(a){if(a[f.rowIndex]===index)return index;left=engine.cursor_bound(left,a[f.rowIndex],true)}
   const b=source[f.bars]()[f.search](index,1);
   if(b){if(b[f.rowIndex]===index)return index;right=engine.cursor_bound(right,b[f.rowIndex],false)}
  }
  const hasLeft=!Number.isNaN(left),hasRight=!Number.isNaN(right);
  if(!hasLeft&&!hasRight)return index;
  const x=scale[f.toX](index),lx=hasLeft?scale[f.toX](left):NaN,rx=hasRight?scale[f.toX](right):NaN;
  const side=engine.cursor_side(x,lx,rx,hasLeft,hasRight);
  return side===0?left:side===1?right:undefined;
 };
}

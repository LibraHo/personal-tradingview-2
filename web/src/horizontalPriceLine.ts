type Host=Record<string,any>;
export type PriceLineKernel={
 memory:WebAssembly.Memory;
 horizontal_price_input(kind:number,enabled:boolean,mode:number,global:boolean):number;
 price_line_hit(y:number,center:number,width:number):number;
 price_line_pixel(y:number,scale:number,height:number):number;
 price_line_stroke(y:number,width:number,style:number):number;
};
type Bitmap={context:CanvasRenderingContext2D;bitmapSize:{width:number;height:number};horizontalPixelRatio:number;verticalPixelRatio:number};
const development={
 render:'_internal_renderer',paint:'_internal_draw',update:'_internal_update',mode:'_internal_mode',readLast:'_internal_lastValueData',
 lastEmpty:'_internal_noData',coordinate:'_internal_coordinate',levels:'_private__customPriceLines',lines:'_internal_priceLines',
 remove:'_internal_removePriceLine',apply:'_internal_applyOptions',redraw:'_internal_updateSource',light:'_internal_lightUpdate',
 last:'_private__priceLineView',base:'_private__baseHorizontalLineView',renderer:'_internal__lineRenderer',
 data:'_private__data',hit:'_internal_hitTest',draw:'_internal__drawImpl',show:'_internal_visible',y:'_internal_y',
 width:'_internal_lineWidth',color:'_internal_color',style:'_internal_lineStyle',id:'_internal_externalId',
 hitData:'_internal_hitTestData',distance:'_internal_distance',priority:'_internal_priority',kind:'_internal_itemType',
 create:'_internal_createPriceLine',view:'_internal_paneView',code:'_internal_yCoord',options:'_internal_options',
 model:'_internal_model',time:'_internal_timeScale',price:'_internal_priceScale',empty:'_internal_isEmpty',
 first:'_internal_firstValue',value:'_internal_value',coord:'_internal_priceToCoordinate',
};
const production:typeof development={
 render:'Tt',paint:'st',update:'Pt',mode:'_e',readLast:'Ae',lastEmpty:'Le',coordinate:'Ei',levels:'oa',lines:'La',
 remove:'Aa',apply:'vr',redraw:'Ta',light:'mr',
 last:'dr',base:'_a',renderer:'he',data:'qt',hit:'Qs',draw:'et',show:'It',y:'ut',width:'ct',color:'R',style:'Gt',id:'te',
 hitData:'ie',distance:'ne',priority:'se',kind:'ee',create:'Ea',view:'wr',code:'ur',options:'N',model:'Qt',
 time:'Et',price:'Ft',empty:'Zi',first:'Lt',value:'Wt',coord:'Nt',
};

const enum Kind {Base,Last,Level}
export function installHorizontalPriceLines(source:Host,kernel:PriceLineKernel,dev:boolean,bindLabel:(level:Host)=>void){
 const f=dev?development:production;
 const model=source[f.model]();
 function lineView(kind:Kind,line?:Host):Host{
  const values:Host={[f.show]:false,[f.y]:0,[f.color]:'rgba(0, 0, 0, 0)',[f.width]:1,[f.style]:0};
  const renderer:Host={[f.data]:values,[f.paint]:(target:Host)=>target.useBitmapCoordinateSpace(renderer[f.draw])};
  let dirty=true;
  function refresh(){
   values[f.show]=false;
   const opts=(line??source)[f.options]();
   const enabled=kind===Kind.Base?opts.baseLineVisible:kind===Kind.Last?opts.priceLineVisible:opts.lineVisible;
   const scale=source[f.price](),mode=kind===Kind.Base?scale[f.mode]()[f.mode]:0;
   const input=kernel.horizontal_price_input(kind,enabled,mode,opts.priceLineSource===0);
   if(input===0)return;
   if(input===1){
    const first=source[f.first]();
    if(first===null)return;
    values[f.y]=scale[f.coord](first[f.value],first[f.value]);
    values[f.color]=opts.baseLineColor;values[f.width]=opts.baseLineWidth;values[f.style]=opts.baseLineStyle;
   }else if(input===4){
    const y=line![f.code]();
    if(y===null)return;
    values[f.y]=y;values[f.id]=opts.id;
    values[f.color]=opts.color;values[f.width]=opts.lineWidth;values[f.style]=opts.lineStyle;
   }else{
    const last=source[f.readLast](input===2);
    if(last[f.lastEmpty])return;
    values[f.y]=last[f.coordinate];
    values[f.color]=opts.priceLineColor||last[f.color];values[f.width]=opts.priceLineWidth;values[f.style]=opts.priceLineStyle;
   }
   values[f.show]=true;
  }
  renderer[f.hit]=(_x:number,y:number)=>{
   const data=renderer[f.data];
   if(!data?.[f.show])return null;
   const distance=kernel.price_line_hit(y,data[f.y],data[f.width]);
   if(distance<0)return null;
   return {[f.hitData]:data,[f.distance]:distance,[f.priority]:2,[f.kind]:'price-line',[f.id]:data[f.id]};
  };
  renderer[f.draw]=({context,bitmapSize,horizontalPixelRatio,verticalPixelRatio}:Bitmap)=>{
   const data=renderer[f.data];
   if(data===null||data[f.show]===false)return;
   const pixel=kernel.price_line_pixel(data[f.y],verticalPixelRatio,bitmapSize.height);
   if(pixel===-Infinity)return;
   context.lineCap='butt';context.strokeStyle=data[f.color];
   context.lineWidth=Math.floor(data[f.width]*horizontalPixelRatio);
   // Canvas retains its previous width for invalid assignments such as zero.
   const ptr=kernel.price_line_stroke(pixel,context.lineWidth,typeof data[f.style]==='number'?data[f.style]:0);
   const [y,dash,gap]=new Float64Array(kernel.memory.buffer,ptr,3);
   context.setLineDash(dash?[dash,gap]:[]);context.beginPath();
   context.moveTo(0,y);context.lineTo(bitmapSize.width,y);context.stroke();
  };
  return {
   [f.renderer]:renderer,
   [f.update](){dirty=true},
   [f.render](){
    if(!source[f.show]())return null;
    if(dirty){refresh();dirty=false}
    return renderer;
   },
  };
 }
 source[f.last]=lineView(Kind.Last);
 source[f.base]=lineView(Kind.Base);
 const levels:Host[]=source[f.levels];
 source[f.lines]=()=>levels;
 source[f.remove]=(level:Host)=>{
  const index=levels.indexOf(level);
  if(index>=0)levels.splice(index,1);
  model[f.redraw](source);
 };
 source[f.create]=(options:Host)=>{
  const line:Host={[f.options]:()=>options};
  const view=lineView(Kind.Level,line);
  line[f.view]=()=>view;
  line[f.update]=view[f.update];
  line[f.apply]=(patch:Host)=>{
   for(const [key,value] of Object.entries(patch)){
    if(value!==undefined&&!['__proto__','constructor','prototype'].includes(key))options[key]=value;
   }
   view[f.update]();model[f.light]();
  };
  line[f.code]=()=>{
   const prices=source[f.price](),times=model[f.time]();
   if(times[f.empty]()||prices[f.empty]())return null;
   const first=source[f.first]();
   return first===null?null:prices[f.coord](options.price,first[f.value]);
  };
  bindLabel(line);
  levels.push(line);
  model[f.redraw](source);
  return line;
 };
}

type Host=Record<string,any>;
export type PriceLineKernel={
 memory:WebAssembly.Memory;
 price_line_hit(y:number,center:number,width:number):number;
 price_line_pixel(y:number,scale:number,height:number):number;
 price_line_stroke(y:number,width:number,style:number):number;
};
type Bitmap={context:CanvasRenderingContext2D;bitmapSize:{width:number;height:number};horizontalPixelRatio:number;verticalPixelRatio:number};
const development={
 last:'_private__priceLineView',base:'_private__baseHorizontalLineView',renderer:'_internal__lineRenderer',
 data:'_private__data',hit:'_internal_hitTest',draw:'_internal__drawImpl',show:'_internal_visible',y:'_internal_y',
 width:'_internal_lineWidth',color:'_internal_color',style:'_internal_lineStyle',id:'_internal_externalId',
 hitData:'_internal_hitTestData',distance:'_internal_distance',priority:'_internal_priority',kind:'_internal_itemType',
 create:'_internal_createPriceLine',view:'_internal_paneView',code:'_internal_yCoord',options:'_internal_options',
 model:'_internal_model',time:'_internal_timeScale',price:'_internal_priceScale',empty:'_internal_isEmpty',
 first:'_internal_firstValue',value:'_internal_value',coord:'_internal_priceToCoordinate',
};
const production:typeof development={
 last:'dr',base:'_a',renderer:'he',data:'qt',hit:'Qs',draw:'et',show:'It',y:'ut',width:'ct',color:'R',style:'Gt',id:'te',
 hitData:'ie',distance:'ne',priority:'se',kind:'ee',create:'Ea',view:'wr',code:'ur',options:'N',model:'Qt',
 time:'Et',price:'Ft',empty:'Zi',first:'Lt',value:'Wt',coord:'Nt',
};

export function installHorizontalPriceLines(source:Host,kernel:PriceLineKernel,dev:boolean){
 const f=dev?development:production;
 function attach(view:Host){
  const renderer=view[f.renderer];
  if(typeof renderer?.[f.draw]!=='function')throw Error('Unsupported horizontal line renderer');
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
 }
 attach(source[f.last]);attach(source[f.base]);
 const create=source[f.create].bind(source);
 source[f.create]=(options:Host)=>{
  const line=create(options);
  attach(line[f.view]());
  line[f.code]=()=>{
   const prices=source[f.price](),times=source[f.model]()[f.time]();
   if(times[f.empty]()||prices[f.empty]())return null;
   const first=source[f.first]();
   return first===null?null:prices[f.coord](line[f.options]().price,first[f.value]);
  };
  return line;
 };
}

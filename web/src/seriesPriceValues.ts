// Lightweight Charts supplies pane scales and user formatters. The chart kernel
// selects both price rows on the same revision of the series' sparse timeline.
type Host=Record<string,any>;
export type PriceValuesKernel={
 memory:WebAssembly.Memory;
 series_price_rows(id:number,left:number,right:number,global:boolean):number;
};
const development={
 model:'_internal_model',time:'_internal_timeScale',scale:'_internal_priceScale',empty:'_internal_isEmpty',range:'_internal_visibleStrictRange',
 left:'_internal_left',right:'_internal_right',firstBar:'_internal_firstBar',first:'_internal_firstValue',last:'_internal_lastValueData',
 stamp:'_internal_time',point:'_internal_timePoint',index:'_internal_index',value:'_internal_value',colorer:'_internal_barColorer',
 style:'_internal_barStyle',barColor:'_internal_barColor',coord:'_internal_priceToCoordinate',format:'_internal_formatPrice',
 absolute:'_internal_formatPriceAbsolute',percent:'_internal_formatPricePercentage',noData:'_internal_noData',
 price:'_internal_price',text:'_internal_text',formatted:'_internal_formattedPriceAbsolute',percentage:'_internal_formattedPricePercentage',
 color:'_internal_color',coordinate:'_internal_coordinate',
};
const production:typeof development={
 model:'Qt',time:'Et',scale:'Ft',empty:'Zi',range:'Ee',left:'Na',right:'bi',firstBar:'za',first:'Lt',last:'Ae',
 stamp:'wt',point:'Oa',index:'$n',value:'Wt',colorer:'Sa',style:'Sh',barColor:'sh',coord:'Nt',format:'Ji',absolute:'xa',percent:'Ca',
 noData:'Le',price:'Mt',text:'ri',formatted:'qe',percentage:'Ye',color:'R',coordinate:'Ei',
};

export function installSeriesPriceValues(source:Host, kernel:PriceValuesKernel, id:number, dev:boolean,
 getRows:()=>Host[], refresh:()=>void, lookup:(index:number,mode:number)=>Host|null){
 const f=dev?development:production;
 source[f.firstBar]=()=>{
  const range=source[f.model]()[f.time]()[f.range]();
  return range===null?null:lookup(range[f.left](),1);
 };
 source[f.first]=()=>{
  const bar=source[f.firstBar]();
  return bar===null?null:{[f.value]:bar[f.value][3],[f.point]:bar[f.stamp]};
 };
 source[f.last]=(global:boolean)=>{
  const scale=source[f.scale](), time=source[f.model]()[f.time]();
  const rows=getRows();
  if(time[f.empty]()||scale[f.empty]()||!rows.length)return {[f.noData]:true};
  const range=time[f.range]();
  if(range===null)return {[f.noData]:true};
  refresh();
  const pointer=kernel.series_price_rows(id,range[f.left](),global?0:range[f.right](),global);
  if(!pointer)return {[f.noData]:true};
  const [first,last]=new Uint32Array(kernel.memory.buffer,pointer,2);
  const base=rows[first][f.value][3], raw=rows[last],index=raw[f.index];
  const row=global?raw:{...raw,[f.index]:index};
  const price=row[f.value][3];
  const style=source[f.colorer]()[f.style](index,{[f.value]:row});
  const coordinate=scale[f.coord](price,base);
  return {[f.noData]:false,[f.price]:price,[f.text]:scale[f.format](price,base),
   [f.formatted]:scale[f.absolute](price),[f.percentage]:scale[f.percent](price,base),
   [f.color]:style[f.barColor],[f.coordinate]:coordinate,[f.index]:index};
 };
}

// Number#toFixed and String use the browser's ECMAScript binary64-to-decimal conversion.
export type FormatKernel = {
 memory: WebAssembly.Memory;
 format_decimal_length(scale:number,movement:number):number;
 format_price_parts(price:number,base:number):number;
 format_price_carry(whole:number,fraction:number,base:number):number;
 format_volume_parts(value:number,scale:number):number;
};

type PriceFormat = {
 type:string; precision:number; minMove:number;
 formatter:(value:number)=>string; tickmarksFormatter?:(values:number[])=>string[];
};
type Host = Record<string,unknown>;

function padded(value:number,length:number) {
 if(!Number.isFinite(value))return 'n/a';
 if(length>16)throw new TypeError('invalid length');
 return length?('0000000000000000'+value).slice(-length):String(value);
}

const ticks={formatTickmarks(this:{format:(v:number)=>string},prices:number[]){return prices.map(v=>this.format(v))}};

function seriesFormatter(options:PriceFormat,wasm:FormatKernel) {
 const pair=(ptr:number)=>new Float64Array(wasm.memory.buffer,ptr,2);
 if(options.type==='custom'){
  const format=options.formatter;
  return {format,formatTickmarks:options.tickmarksFormatter??((prices:number[])=>prices.map(format))};
 }
 const {precision}=options;

 if(options.type==='volume'){
  const scale=Math.pow(10,precision);
  return {...ticks,format(price:number){
   const [v,unit]=pair(wasm.format_volume_parts(price,scale));
   const text=v>=1e-15&&v<1?v.toFixed(precision).replace(/\.?0+$/,''):String(v);
   return (price<0?'-':'')+text.replace(/(\.[1-9]*)0+$/,'$1')+['','K','M','B'][unit];
  }};
 }
 const percent=options.type==='percent';
 const scale=percent?precision:Math.pow(10,precision);
 const movement=percent?1:(options.minMove*scale||1);
 return decimalFormatter(scale,movement,percent,wasm);
}

export function axisFormatter(percent:boolean,wasm:FormatKernel) {
 return decimalFormatter(100,1,percent,wasm);
}

function decimalFormatter(scale:number,movement:number,percent:boolean,wasm:FormatKernel) {
 const pair=(ptr:number)=>new Float64Array(wasm.memory.buffer,ptr,2);
 if(!Number.isInteger(scale))scale=100;
 if(scale<0)throw new TypeError('invalid base');
 const length=wasm.format_decimal_length(scale,movement);
 const base=scale/movement;
 return {...ticks,format(price:number){
  let [whole,fraction]=pair(wasm.format_price_parts(price,base));
  let decimal='';
  if(base>1){
   [whole,fraction]=pair(wasm.format_price_carry(whole,Number(fraction.toFixed(length)),base));
   decimal='.'+padded(Number(fraction.toFixed(length))*movement,length);
  }else if(length){decimal='.'+padded(0,length)}
  return (price<0?'−':'')+whole.toFixed(0)+decimal+(percent?'%':'');
 }};
}

export function installSeriesFormatter(source:Host,wasm:FormatKernel,dev:boolean) {
 const fields=dev?['_private__recreateFormatter','_private__options','_private__formatter','_internal__priceScale','_internal_updateFormatter']
                 :['Ma','yn','el','hn','vl'];
 const [recreate,options,formatter,axis,update]=fields;
 const refresh=()=>{
  source[formatter]=seriesFormatter((source[options] as {priceFormat:PriceFormat}).priceFormat,wasm);
  const scale=source[axis] as Record<string,()=>void>|null;
  if(scale!==null)scale[update]();
 };
 source[recreate]=refresh;
 refresh();
}

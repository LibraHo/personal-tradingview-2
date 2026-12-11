// Bind user callbacks to their original price unit and preserve the original
// batch argument when a locale supplies a tickmarks formatter.
import type {plotGeometry} from './plotGeometry';

type Formatter={format:(value:number)=>string;formatTickmarks:(values:number[])=>string[]};
type Localizer={
 priceFormatter?:(value:number)=>string;
 percentageFormatter?:(value:number)=>string;
 tickmarksPriceFormatter?:(values:number[])=>string[];
 tickmarksPercentageFormatter?:(values:number[])=>string[];
};

export function installAxisFormatting(scale:Record<string,unknown>,kernel:ReturnType<typeof plotGeometry>,
 percentage:Formatter,dev:boolean){
 const f=dev?{mode:'_internal_options',locale:'_private__localizationOptions',current:'_internal_formatter',
  source:'_private__formatterSource',price:'_internal_formatPrice',logical:'_internal_formatLogical',
  batch:'_internal_formatLogicalTickmarks',absolute:'_internal_formatPriceAbsolute',percent:'_internal_formatPricePercentage'}:
  {mode:'N',locale:'Do',current:'sl',source:'So',price:'Ji',logical:'ro',batch:'so',absolute:'xa',percent:'Ca'};
 const current=()=>(scale[f.current] as ()=>Formatter).call(scale);
 const style=(badge:number)=>kernel.format_axis_style((scale[f.mode] as ()=>{mode:number}).call(scale).mode,badge);
 const scalar=(value:number,unit:number)=>{
  if(unit===2)return current().format(value);
  let fallback:Formatter|undefined;
  if(unit===3){
   const selected=scale[f.source] as Record<string,()=>Formatter>|null;
   if(selected===null)throw Error('Value is null');
   fallback=selected[f.current]();
  }
  if(unit===4)fallback=percentage;
  const locale=scale[f.locale] as Localizer;
  const callback=unit===1||unit===4?locale.percentageFormatter:locale.priceFormatter;
  if(callback!==undefined)return callback(value);
  return (fallback??current()).format(value);
 };
 const price=(value:number,base:number,badge:number)=>{
  const unit=style(badge);
  return scalar(kernel.format_axis_relative(value,base,unit),unit);
 };
 scale[f.price]=(value:number,first:number)=>price(value,first,0);
 scale[f.logical]=(value:number)=>scalar(value,style(0));
 scale[f.absolute]=(value:number)=>scalar(value,style(1));
 scale[f.percent]=(value:number,first:number)=>price(value,first,2);
 scale[f.batch]=(values:number[])=>{
  const unit=style(0);
  if(unit===2)return current().formatTickmarks(values);
  const locale=scale[f.locale] as Localizer;
  const single=unit===1?locale.percentageFormatter:locale.priceFormatter;
  const batch=unit===1?locale.tickmarksPercentageFormatter:locale.tickmarksPriceFormatter;
  if(batch!=null)return batch(values);
  return single?values.map(single):current().formatTickmarks(values);
 };
}

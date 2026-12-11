import type {plotGeometry} from './plotGeometry';

type Kernel=ReturnType<typeof plotGeometry>;
type Raw={minValue:number;maxValue:number};
const development={
 low:'_private__minValue', high:'_private__maxValue', min:'_internal_minValue', max:'_internal_maxValue',
 equals:'_internal_equals',clone:'_internal_clone',length:'_internal_length',empty:'_internal_isEmpty',
 merge:'_internal_merge',scale:'_internal_scaleAroundCenter',shift:'_internal_shift',raw:'_internal_toRaw',from:'_internal_fromRaw',
};
const production:typeof development={
 low:'Ke',high:'Ge',min:'Je',max:'Qe',equals:'Ze',clone:'Xe',length:'tr',empty:'Zi',merge:'Ss',scale:'ir',shift:'nr',raw:'sr',from:'er',
};

export function priceRangeType(kernel:Kernel,dev:boolean){
 const f=dev?development:production;
 // The two numeric properties are also read by range objects supplied by series plugins.
 return class PriceRange {
  [key:string]:unknown;
  constructor(low:number,high:number){this[f.low]=low;this[f.high]=high}
  [f.equals](other:PriceRange|null){return other!==null&&this[f.low]===other[f.low]&&this[f.high]===other[f.high]}
  [f.clone](){return new PriceRange(this[f.low] as number,this[f.high] as number)}
  [f.min](){return this[f.low]}
  [f.max](){return this[f.high]}
  [f.length](){return (this[f.high] as number)-(this[f.low] as number)}
  [f.empty](){return Boolean(kernel.price_range_empty(this[f.low] as number,this[f.high] as number))}
  [f.merge](other:Record<string,()=>number>|null){
   if(other===null)return this;
   return new PriceRange(kernel.price_range_merge(this[f.low] as number,other[f.min](),true),
    kernel.price_range_merge(this[f.high] as number,other[f.max](),false));
  }
  [f.scale](factor:number){
   if(typeof factor!=='number')return;
   const low=this[f.low] as number,high=this[f.high] as number;
   this[f.high]=kernel.price_range_scale(high,low,high,factor);
   this[f.low]=kernel.price_range_scale(low,low,high,factor);
  }
  [f.shift](delta:number){
   if(typeof delta!=='number')return;
   this[f.high]=kernel.price_range_shift(this[f.high] as number,delta);
   this[f.low]=kernel.price_range_shift(this[f.low] as number,delta);
  }
  [f.raw](){return {minValue:this[f.low],maxValue:this[f.high]}}
  static [f.from](raw:Raw|null){return raw===null?null:new PriceRange(raw.minValue,raw.maxValue)}
 };
}

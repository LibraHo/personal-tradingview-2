import {logPrice} from './priceCoordinates';
import {priceRangeType} from './priceRange';
import type {plotGeometry} from './plotGeometry';

type Kernel=ReturnType<typeof plotGeometry>;
type Host=Record<string,any>;
const development={
 widget:'_private__chartWidget',id:'_private__priceScaleId',pane:'_private__paneIndex',lookup:'_private__priceScale',
 model:'_internal_model',find:'_internal_findPriceScale',scale:'_internal_priceScale',apply:'_internal_applyPriceScaleOptions',
 options:'_internal_options',width:'_internal_getPriceAxisWidth',custom:'_internal_setCustomPriceRange',range:'_internal_priceRange',
 log:'_internal_isLog',move:'_internal_minMove',formula:'_internal_getLogFormula',digits:'_internal_logicalOffset',
 offset:'_internal_coordOffset',min:'_internal_minValue',max:'_internal_maxValue',
};
const production:typeof development={
 widget:'hv',id:'Ug',pane:'$g',lookup:'Ki',model:'Qt',find:'Id',scale:'Ft',apply:'Dd',
 options:'N',width:'DM',custom:'Go',range:'ar',log:'ho',move:'S_',formula:'lo',digits:'Ol',offset:'Nl',min:'Je',max:'Qe',
};

export function installPriceScaleApi(chart:Host,kernel:Kernel,dev:boolean){
 const f=dev?development:production,Range=priceRangeType(kernel,dev);
 class ScaleApi {
  [key:string]:any;
  constructor(widget:Host,id:string,pane:number|null){
   this[f.widget]=widget;this[f.id]=id;this[f.pane]=pane??0;
  }
  [f.lookup](){
   const found=this[f.widget][f.model]()[f.find](this[f.id],this[f.pane]);
   if(found===null)throw Error('Value is null');
   return found[f.scale];
  }
  applyOptions(options:unknown){this[f.widget][f.model]()[f.apply](this[f.id],options,this[f.pane])}
  options(){return this[f.lookup]()[f.options]()}
  width(){return this[f.id]==='left'||this[f.id]==='right'?this[f.widget][f.width](this[f.id]):0}
  setAutoScale(on:boolean){this.applyOptions({autoScale:on})}
  setVisibleRange(range:{from:number;to:number}){
   this.setAutoScale(false);
   this[f.lookup]()[f.custom](new Range(range.from,range.to));
  }
  getVisibleRange(){
   const range=this[f.lookup]()[f.range]();
   if(range===null)return null;
   if(!this[f.lookup]()[f.log]())return {from:range[f.min](),to:range[f.max]()};
   const move=this[f.lookup]()[f.move](),digits=kernel.visible_range_precision(move);
   const formula=this[f.lookup]()[f.formula]();
   const convert=(value:number)=>logPrice(value,formula[f.digits],formula[f.offset],true);
   const min=convert(range[f.min]()),max=convert(range[f.max]());
   const price=(n:number)=>Number(kernel.visible_range_tick(n,move).toFixed(digits));
   return {from:price(min),to:price(max)};
  }
 }
 const create=(widget:Host,id:string,pane:number)=>new ScaleApi(widget,id,pane);
 chart.priceScale=(id:string,pane=0)=>create(chart[f.widget],id,pane);
 return create;
}

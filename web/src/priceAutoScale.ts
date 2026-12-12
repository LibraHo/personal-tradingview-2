import {priceRangeType} from './priceRange';
import {logPrice} from './priceCoordinates';
import type {plotGeometry} from './plotGeometry';

const development={
  mode:'_internal_mode',change:'_internal_setMode',auto:'_internal_autoScale',inverted:'_internal_isInverted',
  valid:'_internal_isValid',refresh:'_internal_updateFormatter',builder:'_private__markBuilder',rebuild:'_internal_rebuildTickMarks',
  changed:'_private__modeChanged',fire:'_internal_fire',
  update:'_private__recalculatePriceRangeImpl', stored:'_private__priceRange', set:'_internal_setPriceRange',
  custom:'_internal_isCustomPriceRange', options:'_private__options', invalid:'_private__invalidatedForRange',
  bars:'_internal_visibleBars', left:'_internal_left',right:'_internal_right',sources:'_internal_sourcesForAutoScale',
  visible:'_internal_visible',first:'_internal_firstValue',value:'_internal_value',info:'_internal_autoscaleInfo',
  range:'_internal_priceRange',low:'_internal_minValue',high:'_internal_maxValue',margins:'_internal_margins',
  edges:'_internal_hasVisibleEdgeMarks',pad:'_internal_getEdgeMarksPadding',above:'_private__marginAbove',below:'_private__marginBelow',
  marks:'_private__marksCache',invalidate:'_private__invalidateInternalHeightCache',step:'_internal_minMove',
  formula:'_private__logFormula',digits:'_internal_logicalOffset',offset:'_internal_coordOffset',snapshot:'_private__priceRangeSnapshot',
};
const production:typeof development={
  mode:'_e',change:'Ao',auto:'hs',inverted:'Fo',valid:'do',refresh:'vl',builder:'Vo',rebuild:'Kl',changed:'Mo',fire:'p',
  update:'x_',stored:'rr',set:'Wo',custom:'Oo',options:'yn',invalid:'co',bars:'fo',left:'Na',right:'bi',sources:'g_',
  visible:'It',first:'Lt',value:'Wt',info:'la',range:'ar',low:'Je',high:'Qe',margins:'lr',edges:'Xl',pad:'Ql',
  above:'vo',below:'mo',marks:'Co',invalidate:'Lo',step:'S_',formula:'ko',digits:'Ol',offset:'Nl',snapshot:'uo',
};
type Host=Record<string,unknown>;
type Range=Record<string,()=>number>;
type Formula=Record<string,number>;
const rangeTypes=new WeakMap<ReturnType<typeof plotGeometry>,ReturnType<typeof priceRangeType>>();
function call<T>(host:Host,key:string,...args:unknown[]):T {
  return (host[key] as (...args:unknown[])=>T).apply(host,args);
}

export function installAutoScale(scale:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean) {
  const f=dev?development:production;
  const Type=rangeTypes.get(kernel)??priceRangeType(kernel,dev);
  rangeTypes.set(kernel,Type);
  type ScaleOptions={mode:number;autoScale:boolean;invertScale:boolean};
  const options=()=>scale[f.options] as ScaleOptions;
  scale[f.mode]=()=>({[f.auto]:options().autoScale,[f.inverted]:options().invertScale,[f.mode]:options().mode});
  scale[f.change]=(request:Record<string,number|boolean|undefined>)=>{
    const old=call<Record<string,number|boolean>>(scale,f.mode);
    const previous=old[f.mode] as number;
    const requested=request[f.mode] as number|undefined;
    const action=kernel.price_mode_actions(previous,requested??NaN,requested!==undefined);
    if(request[f.auto]!==undefined)options().autoScale=request[f.auto] as boolean;
    if(action&1){
      options().mode=requested!;
      if(action&2)options().autoScale=true;
      (scale[f.invalid] as Host)[f.valid]=false;
    }
    const bounds=(inverse:boolean)=>{
      const range=scale[f.stored] as Range|null;
      if(range===null)return null;
      const formula=scale[f.formula] as Formula;
      const convert=(value:number)=>logPrice(value,formula[f.digits],formula[f.offset],inverse);
      return [convert(range[f.low]()),convert(range[f.high]())] as const;
    };
    if(action&(4|8)){
      const inverse=Boolean(action&4);
      if(inverse&&!bounds(true)?.every(Number.isFinite))options().autoScale=true;
      else{
        const converted=bounds(inverse);
        if(converted)call(scale,f.set,new Type(...converted));
      }
    }
    const changed=previous!==options().mode;
    for(const unit of [2,3]){
      if(kernel.price_mode_refresh(changed,previous,options().mode,unit))call(scale,f.refresh);
    }
    if(request[f.inverted]!==undefined && old[f.inverted]!==request[f.inverted]){
      options().invertScale=request[f.inverted] as boolean;
      scale[f.marks]=null;
      call(scale[f.builder] as Host,f.rebuild);
    }
    call(scale[f.changed] as Host,f.fire,old,call(scale,f.mode));
  };
  scale[f.update]=()=>{
    const options=scale[f.options] as {mode:number;autoScale:boolean};
    if(call(scale,f.custom) && !options.autoScale)return;
    const bars=(scale[f.invalid] as Host)[f.bars] as Host|null;
    if(bars===null)return;
    let formula=scale[f.formula] as Formula;
    const convert=(value:number,inverse:boolean)=>logPrice(value,formula[f.digits],formula[f.offset],inverse);
    const inputs:number[]=[];
    for(const source of call<Host[]>(scale,f.sources)){
      if(!call(source,f.visible))continue;
      const first=call<Host|null>(source,f.first);
      if(first===null)continue;
      const info=call<Host|null>(source,f.info,call(bars,f.left),call(bars,f.right));
      const range=info && call<Range|null>(info,f.range);
      if(!range)continue;
      const low=range[f.low](),high=range[f.high]();
      const margins=call<{above:number;below:number}|null>(info!,f.margins);
      inputs.push(options.mode===1?convert(low,false):low,options.mode===1?convert(high,false):high,
        Number(first[f.value]),margins===null?0:margins.above,margins===null?0:margins.below);
    }
    const edges=call<boolean>(scale,f.edges);
    const upper=edges?call<number>(scale,f.pad):0,lower=edges?call<number>(scale,f.pad):0;
    const ptr=kernel.autoscale_sources(inputs.length/5);
    const memory=new Float64Array(kernel.memory.buffer,ptr,inputs.length+4);
    memory.set(inputs,4);
    kernel.autoscale_bounds(options.mode,upper,lower);
    let [low,high]=memory;
    const above=memory[2],below=memory[3];
    if(above!==scale[f.above] || below!==scale[f.below]){
      scale[f.above]=above;scale[f.below]=below;scale[f.marks]=null;call(scale,f.invalidate);
    }
    const defaultFormula=()=>({[f.digits]:4,[f.offset]:.0001});
    if(!inputs.length){
      if(scale[f.stored]===null){call(scale,f.set,new Type(-.5,.5));scale[f.formula]=defaultFormula()}
      return;
    }
    if(low===high){
      const extend=5*call<number>(scale,f.step);
      if(options.mode===1){low=convert(low,true);high=convert(high,true)}
      low-=extend;high+=extend;
      if(options.mode===1){low=convert(low,false);high=convert(high,false)}
    }
    if(options.mode===1){
      const rawLow=convert(low,true),rawHigh=convert(high,true),diff=Math.abs(rawHigh-rawLow);
      const digits=kernel.autoscale_log_digits(diff,Math.log10(diff));
      const next={[f.digits]:digits,[f.offset]:1/Math.pow(10,digits)};
      if(next[f.digits]!==formula[f.digits]||next[f.offset]!==formula[f.offset]){
        const snapshot=scale[f.snapshot] as Range|null;
        const raw=snapshot && [convert(snapshot[f.low](),true),convert(snapshot[f.high](),true)];
        scale[f.formula]=formula=next;
        low=convert(rawLow,false);high=convert(rawHigh,false);
        if(raw)scale[f.snapshot]=new Type(convert(raw[0],false),convert(raw[1],false));
      }
    }
    call(scale,f.set,new Type(low,high));
  };
}

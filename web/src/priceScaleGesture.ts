import type {plotGeometry} from './plotGeometry';

type Scale = Record<string, unknown>;
type Range = Record<string, () => number>;
type RangeClass = new (low:number, high:number) => Range;
const development = {
  mode:'_private__options', scale:'_internal_scaleTo', pan:'_internal_scrollTo',
  startZoom:'_private__scaleStartPoint', startPan:'_private__scrollStartPoint',
  snapshot:'_private__priceRangeSnapshot', current:'_internal_priceRange', span:'_internal_length',
  low:'_internal_minValue', high:'_internal_maxValue', height:'_private__height', inner:'_internal_internalHeight',
  setMode:'_internal_setMode', auto:'_internal_autoScale', setRange:'_internal_setPriceRange', marks:'_private__marksCache',
};
const production:typeof development = {
  mode:'yn',scale:'c_',pan:'p_',startZoom:'yo',startPan:'Po',snapshot:'uo',current:'ar',span:'tr',
  low:'Je',high:'Qe',height:'oo',inner:'jo',setMode:'Ao',auto:'hs',setRange:'Wo',marks:'Co',
};

export function installPriceGestures(scale:Scale, kernel:ReturnType<typeof plotGeometry>, dev:boolean) {
  const f=dev?development:production;
  const options=()=>scale[f.mode] as {mode:number;autoScale:boolean;invertScale:boolean};
  function apply(snapshot:Range, low:number, high:number, force?:boolean) {
    const RangeType=snapshot.constructor as RangeClass;
    const set=scale[f.setRange] as (next:Range, force?:boolean)=>void;
    set.call(scale,new RangeType(low,high),force);
  }
  scale[f.scale]=(y:number)=>{
    const {mode}=options(),start=scale[f.startZoom] as number|null;
    if(mode===2 || mode===3 || start===null)return;
    (scale[f.setMode] as (o:object)=>void).call(scale,{[f.auto]:false});
    const snapshot=scale[f.snapshot] as Range,low=snapshot[f.low](),high=snapshot[f.high]();
    const bound=(price:number)=>kernel.pane_price_zoom(price,low,high,Number(scale[f.height]),start,y);
    apply(snapshot,bound(low),bound(high));
  };
  scale[f.pan]=(y:number)=>{
    const {autoScale,invertScale}=options(),start=scale[f.startPan] as number|null;
    if(autoScale || start===null)return;
    const current=(scale[f.current] as ()=>Range).call(scale),span=current[f.span]();
    const inner=(scale[f.inner] as ()=>number).call(scale);
    const snapshot=scale[f.snapshot] as Range;
    const bound=(price:number)=>kernel.pane_price_pan(price,span,inner,start,y,invertScale);
    apply(snapshot,bound(snapshot[f.low]()),bound(snapshot[f.high]()),true);
    scale[f.marks]=null;
  };
}

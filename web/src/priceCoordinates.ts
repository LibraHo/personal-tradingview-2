import type {plotGeometry} from './plotGeometry';

const development={
 options:'_private__options',empty:'_internal_isEmpty',range:'_internal_priceRange',
 min:'_internal_minValue',span:'_internal_length',inner:'_internal_internalHeight',
 bottom:'_private__bottomMarginPx',height:'_internal_height',log:'_private__logFormula',
 digits:'_internal_logicalOffset',offset:'_internal_coordOffset',project:'_internal_priceToCoordinate',
 logicalY:'_private__logicalToCoordinate',atY:'_private__coordinateToLogical',
 absolute:'_internal_logicalToPrice'
};
const production:typeof development={
 options:'yn',empty:'Zi',range:'ar',min:'Je',span:'tr',inner:'jo',bottom:'Yo',height:'$t',
 log:'ko',digits:'Ol',offset:'Nl',project:'Nt',logicalY:'Eo',atY:'Bo',absolute:'r_'
};

type Scale=Record<string,unknown>;
type AxisRange=Record<string,()=>number>;

export function installPriceCoordinates(scale:Scale,kernel:ReturnType<typeof plotGeometry>,dev:boolean){
 const f=dev?development:production;
 const read=(name:string)=>(scale[name] as ()=>number).call(scale);
 const range=()=>(scale[f.range] as ()=>AxisRange).call(scale);
 const options=()=>scale[f.options] as {mode:number;invertScale:boolean};
 // Use the browser's transcendental functions on the log scale. WASM libm
 // and JavaScript Math.pow can return adjacent doubles at the same pointer.
 const logValue=(value:number,inverse:boolean)=>{
  const formula=scale[f.log] as Record<string,number>;
  return logPrice(value,formula[f.digits],formula[f.offset],inverse);
 };
 const project=(price:number,base:number,raw:boolean)=>{
  if(read(f.empty))return 0;
  const r=range(),o=options();
  const logical=o.mode===1&&price?logValue(price,false):price;
  return kernel.axis_project(logical,base,o.mode,raw,r[f.min](),r[f.span](),read(f.inner),read(f.bottom),
   read(f.height),o.invertScale);
 };
 const logicalY=(price:number,base:number)=>project(price,base,false);
 const atY=(y:number)=>{
  if(read(f.empty))return 0;
  const r=range(),o=options();
  const logical=kernel.axis_unproject(y,r[f.min](),r[f.span](),read(f.inner),read(f.bottom),read(f.height),o.invertScale);
  return o.mode===1?logValue(logical,true):logical;
 };
 scale[f.project]=(price:number,base:number)=>project(price,base,true);
 scale[f.absolute]=(logical:number,base:number)=>kernel.axis_absolute(logical,base,options().mode);
 scale[f.logicalY]=logicalY;
 scale[f.atY]=atY;
 return {logicalY,atY,fromLog:(value:number)=>logValue(value,true)};
}

export function logPrice(price:number,digits:number,offset:number,inverse:boolean) {
  const magnitude=Math.abs(price);
  if(magnitude<1e-15)return 0;
  const value=inverse?Math.pow(10,magnitude-digits)-offset:Math.log10(magnitude+offset)+digits;
  return price<0?-value:value;
}

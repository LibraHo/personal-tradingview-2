import {colorField,colorNames,seriesTypes} from './seriesHistory';

type Host = Record<string,any>;
export type StyleKernel = {
 memory:WebAssembly.Memory;
 series_style_rules(kind:number):number;
 series_style_count(kind:number):number;
 series_style_direction(kind:number,open:number,close:number,baseline:number):boolean;
};
const names=[...colorNames,'barColor','barBorderColor','barWickColor','upColor','downColor',
 'borderUpColor','borderDownColor','wickUpColor','wickDownColor'];
const paintFields=['sh','eh','rh'];

function checked(value:number){
 if(value===undefined)throw Error('Value is undefined');
 if(value===null)throw Error('Value is null');
 return value;
}

export function installSeriesStyles(source:Host,kernel:StyleKernel,dev:boolean,lookup:(index:number)=>Host|null,candle=false){
 const kind=candle?3:seriesTypes.indexOf(source[dev?'_internal_seriesType':'bh']());
 const fields=colorNames.map(name=>colorField(name,dev)).concat(
  dev?['barColor','barBorderColor','barWickColor'].map(name=>'_internal_'+name):paintFields);
 const count=kernel.series_style_count(kind);
 const bytes=new Uint8Array(kernel.memory.buffer,kernel.series_style_rules(kind),4*count);
 const rules=Array.from({length:count},(_,i)=>({
  output:fields[bytes[i*4]], override:fields[bytes[i*4+1]],
  up:names[bytes[i*4+2]], down:names[bytes[i*4+3]],
 }));
 const value=dev?'_internal_value':'Wt', options=dev?'_internal_options':'N';
 const directional=kind===2||kind===3, baseline=kind===5;
 const colorer={
  [dev?'_internal_barStyle':'Sh'](index:number,known?:Host){
   const style=source[options]();
   const row=known===undefined?lookup(index):known[value];
   if(row===null)throw Error('Value is null');
   const up=candle?kernel.series_style_direction(kind,row[dev?'_internal_data':'ue'].open,row[value][3],0):directional
    ?kernel.series_style_direction(kind,checked(row[value][0]),checked(row[value][3]),0)
    :!baseline||kernel.series_style_direction(kind,0,row[value][3],style.baseValue.price);
   const result:Host={};
   for(const rule of rules){
    const override=rule.override===undefined?undefined:row[rule.override];
    result[rule.output]=override??style[up?rule.up:rule.down];
   }
   return result;
  },
 };
 source[dev?'_internal_barColorer':'Sa']=()=>colorer;
}

import type {BusinessDay,ChartOptions,IHorzScaleBehavior,InternalHorzScaleItem,InternalHorzScaleItemKey,TickMarkType,Time} from 'lightweight-charts';
import type {plotGeometry} from './plotGeometry';

type Kernel=ReturnType<typeof plotGeometry>;
type Axis=IHorzScaleBehavior<Time>;
const converted=Symbol();
type Point={stamp:number;day?:BusinessDay;[converted]?:true};
const point=(item:InternalHorzScaleItem)=>item as unknown as Point;
function internal(item:Point){
 item[converted]=true;
 return item as unknown as InternalHorzScaleItem;
}

function parsedDay(value:string):BusinessDay{
 const date=new Date(value);
 if((import.meta.env.DEV&&!/^\d{4}-\d{2}-\d{2}$/.test(value))||Number.isNaN(date.getTime()))
  throw Error('Invalid date string='+value+', expected format=yyyy-mm-dd');
 return {day:date.getUTCDate(),month:date.getUTCMonth()+1,year:date.getUTCFullYear()};
}
const tickFormats:Intl.DateTimeFormatOptions[]=[
 {year:'numeric'},{month:'short'},{day:'numeric'},
 {hour12:false,hour:'2-digit',minute:'2-digit'},{hour12:false,hour:'2-digit',minute:'2-digit',second:'2-digit'},
];

export function chartCalendar(kernel:Kernel):Omit<Axis,'fillWeightsForPoints'|'maxTickMarkWeight'>{
 let options:ChartOptions,format:string,locale:string,clock:number;
 function seconds(day:BusinessDay){
  const y=Number(day.year),m=day.month-1,d=Number(day.day);
  if(Math.max(Math.abs(y),Math.abs(m),Math.abs(d))>1e8)return Date.UTC(y,m,d)/1000;
  return kernel.chart_business_day(y,m,d);
 }
 function dayPoint(value:Time){
  const day=typeof value==='string'?parsedDay(value):value;
  if(Number.isFinite(day))throw Error('time must be of type BusinessDay');
  return internal({stamp:seconds(day as BusinessDay),day:day as BusinessDay});
 }
 function numeric(value:Time){
  if(!Number.isFinite(value))throw Error('time must be of type isUTCTimestamp');
  return internal({stamp:value as number});
 }
 const convert=(v:Time)=>Number.isFinite(v)?numeric(v):dayPoint(v);
 return {
  options:()=>options,
  setOptions(next){options=next;this.updateFormatter(next.localization)},
  updateFormatter(next){
   if(!options)return;
   format=next.dateFormat??'yyyy-MM-dd';locale=next.locale??'default';
   clock=options.timeScale.timeVisible?(options.timeScale.secondsVisible?2:1):0;
  },
  preprocessData(data){
   for(const row of Array.isArray(data)?data:[data])if(typeof row.time==='string')row.time=parsedDay(row.time);
  },
  createConverterToInternalObj(rows){
   if(!rows.length)throw Error('Value is null');
   return Number.isFinite(rows[0].time)?numeric:dayPoint;
  },
  convertHorzItemToInternal:convert,
  key(value){
   return (typeof value==='object' && converted in value ? point(value as InternalHorzScaleItem).stamp : point(convert(value as Time)).stamp) as InternalHorzScaleItemKey;
  },
  cacheKey(item){
   const t=point(item);return new Date((t.day===undefined?t.stamp:seconds(t.day))*1000).getTime();
  },
  formatHorzItem(item){
   const stamp=point(item).stamp,date=new Date(stamp*1000);
   const month=new Date(date.getUTCFullYear(),date.getUTCMonth(),1);
   const long=month.toLocaleString(locale,{month:'long'}),short=month.toLocaleString(locale,{month:'short'});
   const inputs=format+long+short,ptr=kernel.chart_date_input(inputs.length);
   const buffer=new Uint16Array(kernel.memory.buffer,ptr,inputs.length);
   for(let i=0;i<inputs.length;i++)buffer[i]=inputs.charCodeAt(i);
   const out=kernel.chart_date_label(stamp,format.length,long.length,clock);
   const units=new Uint16Array(kernel.memory.buffer,out,kernel.chart_date_size());
   let result='';for(let i=0;i<units.length;i+=4096)result+=String.fromCharCode(...units.subarray(i,i+4096));
   return result;
  },
  formatTickmark(tick,localization){
   const time=options.timeScale,kind=kernel.chart_tick_type(Number.isInteger(tick.weight)?tick.weight:-1,time.timeVisible,time.secondsVisible);
   if(time.tickMarkFormatter!==undefined){
    const label=time.tickMarkFormatter(tick.originalTime as Time,(kind<0?undefined:kind) as TickMarkType,localization.locale);
    if(label!==null)return label;
   }
   const t=point(tick.time),date=new Date((t.day===undefined?t.stamp:seconds(t.day))*1000);
   const local=new Date(date.getUTCFullYear(),date.getUTCMonth(),date.getUTCDate(),date.getUTCHours(),date.getUTCMinutes(),date.getUTCSeconds(),date.getUTCMilliseconds());
   return local.toLocaleString(localization.locale,tickFormats[kind]??{});
  },
 };
}

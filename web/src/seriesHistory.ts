import type {Time} from 'lightweight-charts';

type Fields=Record<string,unknown>;
type Slot<T>={time:T;timeWeight:number;originalTime:Time;pointData:Fields};
export type HistoryEngine={
 memory:WebAssembly.Memory;
 series_color_fields(kind:number):number;
 series_custom_values(size:number):number;
 series_custom_extrema():number;
 group_snapshot(size:number):number;
 group_begin(size:number,changed:boolean):void;
 group_finish(resync:boolean):number;
 group_position(time:number):number;
 group_end():void;
 group_order():number;
 group_check_update(historical:boolean,exists:boolean,time:number,last:number):number;
 group_edit(historical:boolean,known:boolean,hasLast:boolean,last:number,time:number,priced:boolean):number;
 group_search(size:number,target:number):number;
 group_probe(value:number):number;
 group_update_info(first:number,last:number,oldFirst:number,oldLast:number):boolean;
};
const devFields={
 update:'_internal_updateSeriesData',last:'_private__seriesLastTimePoint',conflated:'_internal_isConflationEnabled',
 chunk:'_internal_updateLastConflatedChunk',set:'_internal_setSeriesData',replace:'_private__replaceTimeScalePoints',sorted:'_private__sortedTimePoints',
 rows:'_private__seriesRowsBySeries',groups:'_private__pointDataByTimePoint',mapping:'_internal_mapping',
 index:'_internal_index',time:'_internal_time',pointTime:'_internal_timePoint',original:'_internal_originalTime',
 behavior:'_private__horzScaleBehavior',type:'_internal_seriesType',values:'_internal_customSeriesPlotValuesBuilder',
 whitespace:'_internal_customSeriesWhitespaceCheck',custom:'_internal_customValues',data:'_internal_data',
 value:'_internal_value',response:'_private__getUpdateResponse',
 historical:'_internal_historicalUpdate',append:'_internal_lastBarUpdatedOrNewBarsAddedToTheRight',
};
const prodFields:typeof devFields={
 update:'pg',last:'ag',conflated:'Fa',chunk:'Rr',set:'og',replace:'cg',sorted:'lg',rows:'hg',groups:'rg',mapping:'ng',index:'$n',time:'wt',pointTime:'Oa',
 original:'Qr',behavior:'Pu',type:'bh',values:'ul',whitespace:'cl',custom:'ig',data:'ue',value:'Wt',
 response:'dg',historical:'fg',append:'Va',
};
export const seriesTypes=['Line','Histogram','Bar','Candlestick','Area','Baseline','Custom'];
export const colorNames=['color','borderColor','wickColor','lineColor','topColor','bottomColor',
 'topLineColor','bottomLineColor','topFillColor1','topFillColor2','bottomFillColor1','bottomFillColor2'];
const prodColors:Record<string,string>={color:'R',borderColor:'Ht',wickColor:'hh',lineColor:'vt',topColor:'ah',bottomColor:'oh',
 topLineColor:'_h',bottomLineColor:'uh',topFillColor1:'dh',topFillColor2:'fh',bottomFillColor1:'ph',bottomFillColor2:'mh'};

export function colorField(name:string,dev:boolean){
 return dev?'_internal_'+name:prodColors[name];
}

function styles(kind:string,engine:Pick<HistoryEngine,'series_color_fields'>,dev:boolean) {
 const mask=engine.series_color_fields(seriesTypes.indexOf(kind));
 return colorNames.flatMap((name,i)=>(mask&(1<<i))?[[name,colorField(name,dev)]]:[]);
}

export function publicSeriesRow(kind:string,engine:Pick<HistoryEngine,'series_color_fields'>,dev:boolean) {
 const f=dev?devFields:prodFields;
 const style=styles(kind,engine,dev);
 return (row:Fields)=>{
  const time=row[f.original];
  if(kind==='Custom')return {...row[f.data] as Fields,time};
  const values=row[f.value] as number[];
  const data:Fields=kind==='Candlestick'||kind==='Bar'
   ? {open:values[0],high:values[1],low:values[2],close:values[3],time}
   : {value:values[3],time};
  if(row[f.custom]!==undefined)data.customValues=row[f.custom];
  for(const [name,key] of style)if(row[key]!==undefined)data[name]=row[key];
  return data;
 };
}

export function installSeriesHistory<T>(layer:Fields,engine:HistoryEngine,key:(t:T)=>number,dev:boolean){
 const f=dev?devFields:prodFields;
 const behavior=layer[f.behavior] as {createConverterToInternalObj(items:Fields[]):(t:unknown)=>T;preprocessData(item:Fields):void;fillWeightsForPoints(slots:Slot<T>[],start:number):void};
 const members=(group:Fields)=>group[f.mapping] as Map<Fields,Fields>;
 function originalTime(group:Fields):Time{
  for(const r of members(group).values())if(r[f.original]!==undefined)return r[f.original] as Time;
  throw Error('Value is undefined');
 }
 const bySeries=layer[f.rows] as Map<Fields,Fields[]>,groups=layer[f.groups] as Map<number,Fields>;
 const lastTime=layer[f.last] as Map<Fields,T>;
 function rowFactory(series:Fields){
   const kind=(series[f.type] as ()=>string).call(series);
   const style=styles(kind,engine,dev);
   const values=(series[f.values] as ()=>((r:Fields)=>number[])|undefined).call(series);
   const empty=(series[f.whitespace] as ()=>((r:Fields)=>boolean)|undefined).call(series);
   return (time:T,index:unknown,item:Fields,original:unknown)=>{
    const row:Fields={[f.time]:time,[f.index]:index,[f.original]:original};
    if(!(empty?empty(item):item.open===undefined&&item.value===undefined)){
     if(kind==='Custom'){
      if(!values)throw Error('Value is undefined');
      const prices=values(item),last=prices[prices.length-1];
      const ptr=engine.series_custom_values(prices.length);
      new Float64Array(engine.memory.buffer,ptr,prices.length).set(prices);
      const result=engine.series_custom_extrema(),range=new Float64Array(engine.memory.buffer,result,2);
      row[f.value]=[last,range[0],range[1],last];
      const {time:_time,color,...data}=item;
      row[f.data]=data;row[colorField('color',dev)]=color;
     }else{
      const v=item.value;
      row[f.value]=kind==='Bar'||kind==='Candlestick'?[item.open,item.high,item.low,item.close]:[v,v,v,v];
      for(const [name,target] of style)if(item[name]!==undefined)row[target]=item[name];
     }
    }
    if(item.customValues!==undefined)row[f.custom]=item.customValues;
    return row;
   };
 }
 function position<R>(rows:R[],value:number,at:(row:R)=>number){
  let probe=engine.group_search(rows.length,value);
  while(probe>=0)probe=engine.group_probe(at(rows[probe]));
  return ~probe;
 }
 function snapshot(){
  const list=Array.from(groups.values());
  const ptr=engine.group_snapshot(list.length);
  const data=new Float64Array(engine.memory.buffer,ptr,list.length*2);
  let i=0;
  for(const [stamp,group] of groups){
   data[i++]=stamp;
   data[i++]=members(group).size;
  }
  return list;
 }
 let changes=0;
 layer[f.set]=(series:Fields,items:Fields[])=>{
  const version=++changes;
  const previous=bySeries.get(series);
  let detached=false;
  if(previous){
   if(bySeries.size===1){groups.clear();detached=true}
   else for(const group of groups.values())if(members(group).delete(series))detached=true;
  }
  const rows:Fields[]=[];
  let lastPoint:T|undefined;
  let list=snapshot();
  engine.group_begin(items.length,detached);
  let firstChanged=-1;
  try{
   if(items.length){
    // String-date conversion may mutate the input. Preserve its public representation first.
    const originals=items.map(r=>r.time),convert=behavior.createConverterToInternalObj(items);
    const makeRow=rowFactory(series);
    for(let i=0;i<items.length;i++){
     const item=items[i],time=convert(item.time),stamp=key(time);
     const p=engine.group_position(stamp);
     let group=version===changes?list[p]:groups.get(stamp);
     if(!group){
      group={[f.index]:0,[f.mapping]:new Map(),[f.pointTime]:time};
      list[p]=group;groups.set(stamp,group);
     }
     const row=makeRow(time,group[f.index],item,originals[i]);
     if(version!==changes){
      // A nested set can drop a provisional group before its first row is attached.
      group=groups.get(stamp)??group;
      groups.set(stamp,group);
      row[f.index]=group[f.index];
     }
     members(group).set(series,row);
     if(row[f.value]!==undefined)rows.push(row);
     lastPoint=time;
    }
   }
   if(lastPoint!==undefined){bySeries.set(series,rows);lastTime.set(series,lastPoint)}
   else{bySeries.delete(series);lastTime.delete(series)}
   // User-defined plot callbacks can update this chart synchronously. Replay
   // the actual membership only when another operation intervened.
   const resync=version!==changes;
   if(resync)list=snapshot();
   const count=engine.group_finish(resync);
   if(count>=0){
    const ptr=engine.group_order();
    const order=new Uint32Array(engine.memory.buffer,ptr,list.length);
    for(let i=count;i<order.length;i++)groups.delete(key(list[order[i]][f.pointTime] as T));
    const slots=Array.from(order.subarray(0,count),i=>{
     const group=list[i];
     return {timeWeight:0,time:group[f.pointTime] as T,pointData:group,originalTime:originalTime(group)};
    });
    firstChanged=(layer[f.replace] as (s:Slot<T>[])=>number).call(layer,slots);
   }
  }finally{engine.group_end()}
  const current=bySeries.get(series);
  const at=(row:Fields)=>key(row[f.time] as T);
  const info=current?.length&&previous?.length?{[f.historical]:false,[f.append]:!!engine.group_update_info(
    at(current[0]),at(current[current.length-1]),at(previous[0]),at(previous[previous.length-1]))}:undefined;
  return (layer[f.response] as (s:Fields,start:number,info?:Fields)=>unknown).call(layer,series,firstChanged,info);
 };
 layer[f.update]=(series:Fields,item:Fields,historical:boolean)=>{
  changes++;
  const conflated=()=>!!(series[f.conflated] as ()=>boolean).call(series);
  if(historical&&conflated())throw Error('Historical updates are not supported when conflation is enabled. Conflation requires data to be processed in order.');
  if(item[f.original]===undefined)item[f.original]=item.time;
  behavior.preprocessData(item);
  const time=behavior.createConverterToInternalObj([item])(item.time),stamp=key(time);
  const last=lastTime.get(series),lastKey=last===undefined?NaN:key(last);
  let group=groups.get(stamp);
  const fresh=group===undefined;
  const reason=engine.group_check_update(historical,!fresh,stamp,lastKey);
  if(reason===2)throw Error(`Cannot update oldest data, last time=${last}, new time=${time}`);
  if(reason===3)throw Error('Cannot update non-existing data point when historicalUpdate is true');
  if(!group){group={[f.index]:0,[f.mapping]:new Map(),[f.pointTime]:time};groups.set(stamp,group)}
  const row=rowFactory(series)(time,group[f.index],item,item[f.original]),priced=row[f.value]!==undefined;
  members(group).set(series,row);
  if(reason===1&&conflated()&&priced)(series[f.chunk] as (r:Fields)=>void).call(series,row);
  const previous=bySeries.get(series),rows=previous??[],end=rows.at(-1);
  const edit=engine.group_edit(historical,!!previous,!!end,end?key(end[f.time] as T):NaN,stamp,priced);
  switch(edit){
   case 1:rows.push(row);break;
   case 2:rows[rows.length-1]=row;break;
   case 3:rows.pop();break;
   case 4:case 5:{
    const i=position(rows,group[f.index] as number,r=>r[f.index] as number);
    if(edit===4)rows[i]=row;else rows.splice(i,1);
    break;
   }
  }
  if(!historical){
   if(!previous)bySeries.set(series,rows);
   lastTime.set(series,time);
  }
  let start=-1;
  if(fresh){
   const slots=layer[f.sorted] as Slot<T>[];
   start=position(slots,stamp,s=>key(s.time));
   slots.splice(start,0,{timeWeight:0,time,pointData:group,originalTime:row[f.original] as Time});
   for(let index=start;index<slots.length;index++){
    const p=slots[index].pointData;p[f.index]=index;
    for(const r of members(p).values())r[f.index]=index;
   }
   behavior.fillWeightsForPoints(slots,start);
  }
  return (layer[f.response] as (s:Fields,start:number,info:Fields)=>unknown).call(layer,series,start,{[f.append]:priced,[f.historical]:historical});
 };
 return ()=>{changes++};
}

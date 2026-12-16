export const channelOffset=(id:string)=>Number(id.match(/(?:^|[.@])parallel\.([-0-9_e+]+)\./)?.[1].replace('_','.')||0);
export const zoneNames={center:'中枢',band:'震荡区间',channel:'水平通道'};
export type ZoneKind=keyof typeof zoneNames;
export function zoneKind(id:string){
 return id.match(/(?:^|[.@])zone-(center|band|channel)-/)?.[1] as ZoneKind|undefined;
}
const origins:Record<string,string>={ai_trend:'AI 拟合',strokes:'缠论',levels:'AI 支撑压力',range:'AI 震荡带',patterns:'AI 形态',fibonacci:'AI 斐波那契'};
export function drawingName(id:string){
 if(channelOffset(id))return '平行通道';
 const text=textNote(id);
 if(text)return '文字 · '+text;
 const tail=id.match(/chan-tail-(\w+)-\d+-(\d+)-/);
 if(tail)return '缠论 · '+tail[1]+' · 未确认走势 '+tail[2];
 const zone=zoneKind(id);
 const match=id.match(/(?:^|[.@-])ai-(strokes|levels|range|patterns|fibonacci|ai_trend)-(\w+)-(\d+)-(up|down|line)-/);
 if(!match)return zone?zoneNames[zone]:undefined;
 const [,source,period,index,dir]=match;
 const detail=zone?zoneNames[zone]:source==='strokes'?(dir==='up'?'上行笔':'下行笔')+' '+index:'#'+index;
 const signal=strokeLabels(id)?.[1];
 return origins[source]+' · '+period+' · '+detail+(signal?' · '+signal:'');
}

export function textNote(id:string){
 const code=id.match(/(?:^|[.@])note-([a-zA-Z0-9_-]+)\./)?.[1];
 if(!code)return '';
 try{return new TextDecoder().decode(Uint8Array.from(atob(code.replaceAll('-','+').replaceAll('_','/')),s=>s.charCodeAt(0)))}
 catch{return ''}
}
export function noteId(id:string,text:string){
 const bytes=new TextEncoder().encode(text.trim());
 if(!bytes.length||bytes.length>60)return null;
 const code=btoa(String.fromCharCode(...bytes)).replaceAll('+','-').replaceAll('/','_').replace(/=+$/,'');
 const base=id.replace(/note-[a-zA-Z0-9_-]+\./,'');
 const origin=base.lastIndexOf('@')+1;
 const start=origin+(base.slice(origin).match(/^grp\.[a-z0-9-]+\./)?.[0].length??0);
 return base.slice(0,start)+'note-'+code+'.'+base.slice(start);
}
export function strokeLabels(id:string,show=true){
 const match=id.match(/ai-strokes-\w+-(\d+)-(up|down)-([BS123]+|n)-([BS123]+|n)-/);
 if(!match)return null;
 const event=id.match(/-evt(td|bd|tdp|bdp|br|dn)-/)?.[1];
 const events:Record<string,string>={td:'顶背驰候选',bd:'底背驰候选',tdp:'顶背待确认',bdp:'底背待确认',br:'',dn:''};
 return [show&&match[1]==='1'&&match[3]!=='n'?match[3]:'',[!show||match[4]==='n'?'':match[4],event?events[event]:''].filter(Boolean).join(' · ')];
}

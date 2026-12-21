import {workspaceView} from './workspaceModel';

type Market='US'|'CN';
type Group={id:string;name:string;symbols:string[];origin?:Market};
export type Page='desk'|'paper'|'chart'|'radar'|'emotion'|'scanner'|'api'|'review'|'flow';
type Recovery={activeMarket:Market;US:number;CN:number;remote:Market[]};
type Transition={page:Page;changeMarket:boolean;clearScan:boolean;clearBoard:boolean};
type Panel={showReview:boolean;showApi:boolean;showScanner:boolean;showRadar:boolean;showFlow:boolean;
 showBoard:boolean;favorites:number[];scanner:string[];scannerKey:string;initialScope:string|null};

function navigation<T>(op:string,data:object){
 return workspaceView<T>('navigation',{op,...data});
}
function recovery(raw:any){
 const result=navigation<Recovery|{error:string}>('restore',{
  valid:!!raw&&typeof raw==='object'&&!Array.isArray(raw),
  activeMarket:typeof raw?.activeMarket==='string'?raw.activeMarket:null,
  us:!!raw?.markets?.US,cn:!!raw?.markets?.CN,
 });
 if('error' in result)throw Error(result.error);
 return result;
}
export function recoverWorkspace<T>(raw:any,restore:(value:any,market:Market)=>T){
 const plan=recovery(raw);
 const sources=[raw,raw.markets?.US,raw.markets?.CN];
 return {activeMarket:plan.activeMarket,markets:{
  US:restore(sources[plan.US],'US'),CN:restore(sources[plan.CN],'CN'),
 }};
}
export function mergeDrawingMarkets<T extends object>(current:{activeMarket:Market;markets:Record<Market,T>},
 raw:any,read:(value:any)=>Partial<T>){
 if(!raw?.markets)return current;
 const markets={...current.markets};
 for(const market of recovery(raw).remote){
  markets[market]={...markets[market],...read(raw.markets[market])};
 }
 return {...current,markets};
}

export function transition(current:Page,market:Market,action:'tab'|'market'|'import'|'scan'|'board',next?:Page|Market){
 return navigation<Transition>('navigate',{current,market,action,next});
}
export function radarScope(name:string,items:{symbol:string}[],now:number,origin?:Market):Group{
 return {id:navigation<string>('scan',{now}),name,origin,symbols:items.map(item=>item.symbol)};
}
export function panelView(view:Page,market:Market,groups:Group[],selection:Group|null,board?:string){
 const panel=navigation<Panel>('panel',{view,market,ids:groups.map(group=>group.id),selection:selection?.id,origin:selection?.origin,board});
 const scanGroups=groups.map((group,i)=>({...group,id:panel.scanner[i]}));
 if(selection&&panel.initialScope)scanGroups.push(selection);
 const favorites=panel.favorites.flatMap(i=>groups[i].symbols);
 return {...panel,scanGroups,favorites};
}

export function mergeImportedGroups(before:Group[],local:Group[],remote:Group[],providers:string[]){
 type Edit={index:number;symbols:string[]}|{remote:number};
 const rows=(groups:Group[])=>groups.map(({id,symbols})=>({id,symbols}));
 const edits=navigation<Edit[]>('import',{before:rows(before),local:rows(local),remote:rows(remote),providers});
 const groups=local.slice();
 for(const edit of edits){
  if('remote' in edit)groups.push(remote[edit.remote]);
  else groups[edit.index]={...groups[edit.index],symbols:edit.symbols};
 }
 return groups;
}

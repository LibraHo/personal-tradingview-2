import {browserInstance} from './browserModel';
import type {Rule} from './scanner';
import type {MonitorMarket} from './monitorSessions';

type Core = {
  memory: WebAssembly.Memory;
  scan_panel_input(size:number):number;
  scan_panel_apply():number;
  scan_panel_size():number;
};
type ListItem={index:number;scope:string;state:{kind:string;label:string;detail:string|null};
  last:{label:string;tone:string;time:number|null;jobId:string|null}};
type Filter='all'|'enabled'|'paused'|'ended'|'issue';
type ListView={rows:ListItem[];filters:{key:Filter;label:string;count:number}[];detail:string};
type Page={indexes:number[];start:number;end:number;total:number;currentPage:number;paging:boolean};
const collator=new Intl.Collator('zh-CN',{numeric:true});
function ranks(labels:string[]){
  const sorted=[...new Set(labels)].sort(collator.compare);
  const rank=new Map<string,number>();
  let position=0;
  sorted.forEach((label,i)=>{
    if(i&&collator.compare(sorted[i-1],label))position=i;
    rank.set(label,position);
  });
  return labels.map(key=>rank.get(key));
}
type Row = Record<string,any>;
type Channel = 'catalog'|'plans'|'monitors'|'history'|'detail'|'view'|'open';
type Read = {channel:Channel;path:string;ticket:number;delay:number};
type Group = {id:string;name:string;symbols:string[]};
const encoder=new TextEncoder(),decoder=new TextDecoder();
const runId=()=>crypto.getRandomValues(new Uint32Array(4)).join('-');
const monitorId=()=>Array.from(crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,'0')).join('');

export function createScanner(){
  const core=browserInstance() as unknown as Core;
  function apply<T>(event:string,data:Row={}):T {
    const bytes=encoder.encode(JSON.stringify({...data,event}));
    const input=core.scan_panel_input(bytes.length);
    new Uint8Array(core.memory.buffer,input,bytes.length).set(bytes);
    const output=core.scan_panel_apply();
    return JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,output,core.scan_panel_size())));
  }
  return {
    list<T extends Row>(tasks:T[],options:Row){
      const {rows,filters,detail}=apply<ListView>('list',{...options,tasks:tasks.map(({plan,...task})=>({
        ...task,plan:{name:plan.name,scope:plan.scope},
      }))});
      const key=options.sort?.key;
      const rank=key==='name'||key==='state'?ranks(rows.map(r=>key==='name'?tasks[r.index].name:r.state.label)):null;
      const page=apply<Page>('page',{page:options.page,sort:options.sort,newest:options.newest,
        rows:rows.map((r,i)=>({id:tasks[r.index].id,rank:rank?rank[i]:r.last.time}))});
      return {...page,filters,detail,matching:page.indexes.map(i=>({...rows[i],task:tasks[rows[i].index]}))};
    },
    tradeWatch:<T>(data:Row)=>apply<T>('tradeWatch',data),
    watchPlan:<T>(data:Row)=>apply<T|null>('watchPlan',data),
    watchState:(data:Row)=>apply<{mutating:boolean;canStart:boolean;generate:Row|null;poll:number}>('watchState',data),
    watchReceipt<T extends Row>(items:T[],op:'save'|'toggle'|'delete',symbol:string,id:string,result?:T){
      const update=apply<{rows:(number|null)[];merge:string|null}|{error:string}>('watchReceipt',{
        ids:items.map(item=>item.id),op,symbol,id,resultId:result?.id,scope:result?.plan?.scope,
      });
      if('error' in update)throw Error(update.error);
      return update.rows.map(i=>i===null?result!:items[i].id===update.merge?{...items[i],...result}:items[i]);
    },
    watches:<T extends Row>(tasks:T[],symbol:string)=>apply<number[]>('watches',{symbol,scopes:tasks.map(t=>t.plan?.scope)}).map(i=>tasks[i]),
    watch:(data:Row)=>apply<{request_id:string}|null>('watch',{...data,candidate:monitorId()}),
    change:({id,name,enabled}:Row,op:'pause'|'start'|'delete'|'toggle',stock=false)=>
      apply<{path:string;method:'DELETE'|'POST';message:string}>('change',{id,name,enabled,op,stock}),
    preset:(data:Row)=>apply<{rules:Rule[];name:string;period:string|null}>('preset',data),
    activate:(view:{tab:string;market:string;cursor:string|null;monitor?:string;creating:boolean})=>apply<number>('activate',{view}),
    resolveJob:(ticket:number,monitor?:string)=>apply<{clear:boolean}|null>('resolveJob',{ticket,monitor}),
    busy:()=>apply<boolean>('busy'),
    begin:()=>apply<boolean>('begin'),
    end:()=>apply<void>('end'),
    next:(channel:Channel)=>apply<number>('next',{channel}),
    current:(channel:Channel,ticket:number)=>apply<boolean>('current',{channel,ticket}),
    read:(tab:'configure'|'history'|'monitors'|'detail'|'open',options:Row={})=>apply<Read>('read',{...options,tab}),
    preview<T extends Row>(rows:T[],query:string,names:Record<string,string>){
      const found=apply<{index:number;name:string;groups:string}[]>('previewRows',{query,rows,
        names:Object.fromEntries(rows.map(r=>[r.symbol,names[r.symbol]]))});
      return found.map(({index,name,groups})=>({symbol:rows[index].symbol,name,groups}));
    },
    ready:(scope:boolean,rules:number,periods:number,preview:{key:string;loading:boolean},previewKey:string)=>
      apply<{waiting:boolean;canSave:boolean}>('ready',{scope,rules,periods,key:preview.key,loading:preview.loading,previewKey}),
    save:(id:string,name:string,copy:boolean,copyName:string|null)=>
      apply<{method:'PUT'|'POST';path:string;name:string}>('save',{id,name,copy,copyName}),
    saved:(saved:Row,plans:Row[])=>apply<{index:number|null;message:string}>('saved',{
      id:saved.id,version:saved.version,ids:plans.map(p=>p.id),
    }),
    jobAction:(id:string,op:'pause'|'resume'|'cancel'|'retry',selected?:string)=>
      apply<{path:string;show:boolean}>('jobAction',{id,op,selected}),
    groups:(groups:Group[],market:string)=>apply<Group[]>('groups',{groups,market}),
    market:(plan:Row)=>apply<MonitorMarket>('market',{scope:plan?.scope}),
    editor:(plan:Row,market:string)=>apply<{id:string;live:boolean;scope:string;chosen:string[];explicit:string;message:string}>('editor',{plan,market}),
    scopeView:(scope:string,market:string,kind:string,groups:Group[],chosen:string[],explicit:string)=>
      apply<{path:string|null;etf:boolean;kind:string;watchlist:boolean;active:string[];picked:string[];
        groups:{count:number;selected:boolean}[]}>('scopeView',{scope,market,kind,groups,chosen,explicit}),
    scopeEdit:(op:'source'|'board'|'group'|'all'|'none'|'clear',data:Row={})=>
      apply<{scope?:string;explicit?:string;chosen?:string[];kind?:string}>('scopeEdit',{op,...data}),
    boardPage<T extends {symbol:string;name:string}>(boards:T[],query:string,page:number,picked:string[]){
      const data=apply<{rows:{index:number;selected:boolean}[];total:number;page:number;pages:number;
        prev:number|null;next:number|null}>('boardPage',{rows:boards.map(b=>[b.name,b.symbol]),query,page,picked});
      return {...data,rows:data.rows.map(({index,selected})=>({board:boards[index],selected}))};
    },
    selection:(data:Row)=>apply<{target:Row;empty:boolean;grouped:boolean;ready:boolean}>('selection',data),
    library(plans:Row[],market:string,id:string,monitorPlanId:string,draft:Row){
      const result=apply<{visible:number[];eligible:number[];active:number|null;selected:number|null;matchesSaved:boolean}>(
        'library',{plans,market,id,monitorPlanId,draft});
      return {
        visiblePlans:result.visible.map(i=>plans[i]),monitorPlans:result.eligible.map(i=>plans[i]),
        activePlan:result.active===null?undefined:plans[result.active],
        monitorPlan:result.selected===null?undefined:plans[result.selected],matchesSaved:result.matchesSaved,
      };
    },
    tasks:<T extends Row>(tasks:T[],market:string)=>apply<number[]>('tasks',{market,scopes:tasks.map(t=>t.plan?.scope)}).map(i=>tasks[i]),
    job(job:Row|null,market:string){
      const data=apply<{rows:number[];pollMs:number;empty:string;message:string;retry:boolean}>('job',{
        status:job?.status,market,failures:job?.failures?.length,signals:job?.push_audit?.signals,
        results:job?.results?.map((r:Row)=>[r.status,r.match,r.valid,r.symbol]),
      });
      return {...data,rows:data.rows.map(i=>job!.results[i])};
    },
    run:(plan:Row,force:boolean,groups:Group[])=>apply<{path:string;body:{request_id:string;force:boolean}}>('run',{
      id:plan.id,version:plan.version,force,groups:groups.map(g=>[g.id,g.symbols]),candidate:runId(),
    }),
    submitted:(job:Row)=>apply<string>('submitted',{reused:job.reused,reason:job.reuse_reason}),
    monitor:(data:Row)=>apply<{name:string;request_id:string}|null>('monitor',{...data,candidate:monitorId()}),
    created:()=>apply<void>('created'),
  };
}

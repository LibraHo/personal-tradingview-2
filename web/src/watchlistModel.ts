import {browserInstance} from './browserModel';

type Group={id:string;name:string;symbols:string[]};
type Tile={symbol:string;fillHistory?:unknown};
type State={groups:Group[];tiles:Tile[];selectedGroupId:string};
type Action=
 | {kind:'select'|'removeSymbol'|'toggleFeatured'|'radar'|'deleteGroup';target:string}
 | {kind:'addSymbol'|'viewSymbol';target:string;active:number}
 | {kind:'addGroup'|'renameGroup';target:string;name:string}
 | {kind:'switchMarket';fallback:string};
const codes={select:0,addSymbol:1,removeSymbol:2,toggleFeatured:3,radar:4,addGroup:5,renameGroup:6,deleteGroup:7,switchMarket:8,viewSymbol:9};
type Engine={
 memory:WebAssembly.Memory;
 watch_input(length:number):number;
 watch_action(op:number,selected:number,target:number,value:number,active:number,featured:number,empty:number,radarLabel:number):number;
 watch_output():number;
 watch_text_input(length:number):number;
 watch_text_output():number;
 watch_symbol(us:boolean):number;
 watch_belongs(us:boolean):boolean;
 watch_restore(selected:number,featured:number,label:number,hasLegacy:boolean):number;
 watch_name():number;
 watch_name_matches():boolean;
};
let engine:Engine;

function stringTable(){
 const words=[''],ids=new Map<string,number>();
 function id(value:string){
  let key=ids.get(value);
  if(key===undefined){key=words.length;words.push(value);ids.set(value,key)}
  return key;
 }
 return {words,id};
}

export function watchlistAction<W extends State>(w:W,action:Action):W{
 engine??=browserInstance() as unknown as Engine;
 // Preserve JavaScript string identity exactly, including legacy names truncated at a UTF-16 boundary.
 const {words,id}=stringTable();
 const data=[w.groups.length];
 w.groups.forEach((g,i)=>{
  data.push(i+1,id(g.id),id(g.name),g.symbols.length);
  for(const s of g.symbols)data.push(id(s));
 });
 for(const t of w.tiles)data.push(id(t.symbol));
 const ptr=engine.watch_input(data.length);
 new Uint32Array(engine.memory.buffer,ptr,data.length).set(data);
 const target='target' in action?id(action.target):0;
 const value='name' in action?id(action.name):action.kind==='switchMarket'?id(action.fallback):action.kind==='radar'?id('radar-favorites'):0;
 const active='active' in action?action.active:0;
 const size=engine.watch_action(codes[action.kind],id(w.selectedGroupId),target,value,active,id('featured'),id(''),action.kind==='radar'?id('关注板块'):0);
 if(!size)return w;
 const result=new Uint32Array(engine.memory.buffer,engine.watch_output(),size);
 const groups:Group[]=[];
 let cursor=2;
 for(let i=0;i<result[1];i++){
  const original=w.groups[result[cursor++]-1],key=words[result[cursor++]],name=words[result[cursor++]],count=result[cursor++];
  const symbols=Array.from(result.subarray(cursor,cursor+count),index=>words[index]);cursor+=count;
  groups.push(original&&original.name===name&&original.symbols.length===count&&symbols.every((s,j)=>original.symbols[j]===s)?
   original:{...original,id:key,name,symbols});
 }
 const tiles=w.tiles.map(t=>{
  const replacement=result[cursor++];
  return replacement?{...t,symbol:words[replacement],fillHistory:undefined}:t;
 });
 return {...w,selectedGroupId:words[result[0]],
  groups:groups.length===w.groups.length&&groups.every((g,i)=>g===w.groups[i])?w.groups:groups,
  tiles:tiles.every((t,i)=>t===w.tiles[i])?w.tiles:tiles};
}

function writeText(value:string){
 engine??=browserInstance() as unknown as Engine;
 const ptr=engine.watch_text_input(value.length);
 const input=new Uint16Array(engine.memory.buffer,ptr,value.length);
 for(let i=0;i<value.length;i++)input[i]=value.charCodeAt(i);
}

function readText(length:number){
 return String.fromCharCode(...new Uint16Array(engine.memory.buffer,engine.watch_text_output(),length));
}

export function watchSymbol(input:string,market:'US'|'CN'):string|null{
 writeText(input);
 const size=engine.watch_symbol(market==='US');
 return size?readText(size):null;
}

export function watchGroupName(input:string,groups:Group[],editing?:string):string|null{
 writeText(input);
 const size=engine.watch_name();
 if(!size)return null;
 const name=readText(size);
 for(const group of groups){
  if(group.id===editing)continue;
  writeText(group.name);
  if(engine.watch_name_matches())return null;
 }
 return name;
}

type SavedMarket={symbols?:unknown;groups?:unknown;tiles?:unknown;selectedGroupId?:unknown};

// Decode the old untyped JSON at the boundary. The native result identifies the original tile
// objects so history anchors, future fields and period-specific settings survive a reload.
export function restoreWatchlist<T extends Tile>(raw:SavedMarket|null|undefined,market:'US'|'CN',
 base:{groups:Group[];tiles:T[]},periods:readonly string[]){
 engine??=browserInstance() as unknown as Engine;
 const {words,id}=stringTable(),valid=new Map<string,boolean>();
 function belongs(code:unknown):code is string{
  if(typeof code!=='string')return false;
  if(!valid.has(code)){
   writeText(code);
   valid.set(code,Boolean(engine.watch_belongs(market==='US')));
  }
  return valid.get(code)!;
 }
 const data:number[]=[];
 function symbols(values:unknown[]){
  data.push(values.length);
  for(const s of values)data.push(belongs(s)?id(s):0);
 }
 symbols(base.groups[0].symbols);
 const legacy=raw?.symbols;
 symbols(Array.isArray(legacy)?legacy:[]);
 const groups=Array.isArray(raw?.groups)?raw.groups.filter(g=>g&&typeof g.id==='string'&&typeof g.name==='string'):[];
 data.push(groups.length);
 for(const g of groups){
  data.push(id(g.id),id(g.name.slice(0,24)));
  symbols(Array.isArray(g.symbols)?g.symbols:[]);
 }
 const tiles=Array.isArray(raw?.tiles)?raw.tiles:[];
 for(const t of tiles)data.push(Number(!!t&&belongs(t.symbol)&&periods.includes(t.period)));
 const ptr=engine.watch_input(data.length);
 new Uint32Array(engine.memory.buffer,ptr,data.length).set(data);
 const selected=typeof raw?.selectedGroupId==='string'?id(raw.selectedGroupId):0;
 const size=engine.watch_restore(selected,id('featured'),id('精选'),Array.isArray(legacy));
 const result=new Uint32Array(engine.memory.buffer,engine.watch_output(),size);
 const restored:Group[]=[];
 let cursor=2;
 for(let i=0;i<result[1];i++){
  const key=words[result[cursor++]],name=words[result[cursor++]],count=result[cursor++];
  restored.push({id:key,name,symbols:Array.from(result.subarray(cursor,cursor+count),v=>words[v])});
  cursor+=count;
 }
 return {groups:restored,selectedGroupId:words[result[0]],tiles:cursor<size?
  Array.from(result.subarray(cursor),i=>tiles[i] as T):base.tiles};
}

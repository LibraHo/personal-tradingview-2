import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import ts from 'typescript';
import {loadTS} from './test-load-ts.mjs';

// Exercise the handlers actually bound to the chart UI, including their validation and side effects.
function handlers(path,model={}){
 const src=readFileSync(path,'utf8');
 function section(start,end){
  const first=src.indexOf(start),last=src.indexOf(end,first);
  assert.ok(first>=0&&last>first,start);
  return src.slice(first,last);
 }
 const source=`return function run(state,action){
  let current=state;
  const {watchlistAction,watchSymbol,watchGroupName,symbolMarket,transition}=model;
  const {activeMarket:market}=current, ws=current.markets[market];
  const {active=0,name='',target='',confirm=true}=action;
  const links={symbol:!!action.linkSymbol},patchChart=model.patchChart;
  const newSymbol='',newGroupName=name,editingGroup=target,groupDraft=name,workspaceView='flow';
  const effects=[];
  const setter=key=>value=>effects.push([key,typeof value==='function'?value({}):value]);
  const setStockNames=setter('stockNames'),setPreviewSymbol=setter('preview'),setSymbolError=setter('symbolError');
  const setScanSelection=setter('scanSelection'),setWorkspaceView=setter('view'),setActive=setter('active');
  const setNewSymbol=setter('newSymbol'),setGroupError=setter('groupError'),setNewGroupName=setter('groupName'),setEditingGroup=setter('editing');
  const Date={now:()=>1700000000000},Math={random:()=>0.5};
  const window={confirm:message=>{effects.push(['confirm',message]);return confirm}};
  const setState=fn=>{current=fn(current)};
  const updateMarket=fn=>setState(s=>({...s,markets:{...s.markets,[market]:fn(s.markets[market])}}));
  const freshMarket=m=>({tiles:[{symbol:m==='US'?'US.SNDK':'SH.600519'}]});
  ${src.includes('const belongs=')?section('const belongs=','function restoreMarket'):''}
  ${section('  function favoriteRadar(','  function scanRadar(')}
  ${section('  const switchMarket=','  const setTile=')}
  switch(action.kind){
   case 'select':selectGroup(target);break;
   case 'addSymbol':addSymbol(target,name);break;
   case 'removeSymbol':removeSymbol(target);break;
   case 'viewSymbol':viewSymbol(target,name);break;
   case 'toggleFeatured':toggleFeatured(target);break;
   case 'radar':favoriteRadar({symbol:target,name});break;
   case 'addGroup':addGroup();break;
   case 'renameGroup':renameGroup();break;
   case 'deleteGroup':deleteGroup(target);break;
   case 'switchMarket':switchMarket(target);break;
   default:throw Error(action.kind);
  }
  return {state:current,effects};
 }`;
 const js=ts.transpileModule(source,{compilerOptions:{target:ts.ScriptTarget.ES2022}}).outputText;
 return Function('model',js)(model);
}

const model={...await loadTS('watchlistModel'),...await loadTS('workspaceTiles'),...await loadTS('workspaceNavigation')};
const native=handlers(new URL('./src/main.tsx',import.meta.url),model);
const reference=process.env.NAS_MARKET_V1_REFERENCE;
const legacy=reference&&handlers(resolve(reference,'web/src/main.tsx'));
const symbols={US:['US.AAPL','US.MSFT','US.SNDK'],CN:['SH.600519','SZ.000001','SH.BK123']};
function initial(m,tiles,variant){
 const [a,b,c]=symbols[m];
 const groups=[{id:'featured',name:'精选',symbols:variant%3?[a,b,a]:[]},
  {id:'other',name:'其他',symbols:[b,c]},{id:'empty',name:'空组',symbols:[]}];
 if(variant%2)groups.push({id:'other',name:'重复 ID',symbols:[a]},
  ...['甲','乙'].map(name=>({id:'radar-favorites',name,symbols:[a,c],oldField:true})));
 return {groups,selectedGroupId:['featured','other','empty','deleted'][variant%4],
  tiles:Array.from({length:tiles},(_,i)=>({symbol:[a,b,c][i%3],period:i?'1m':'5m',fillHistory:{id:i},indicator:i})),
  layout:tiles,untouched:{drawings:[]}};
}
const hash=createHash('sha256');let count=0;
function exercise(input,actions){
 let state=input,old=structuredClone(input);
 for(const action of actions){
  const before=structuredClone(state),result=native(state,action);
  assert.deepEqual(state,before);
  if(legacy){
   const expected=legacy(old,action);
   assert.deepEqual(result,expected,JSON.stringify(action));
   old=expected.state;
  }
  hash.update(JSON.stringify(result,(_,value)=>value===undefined?'[undefined]':value));
  state=result.state;count++;
 }
}
for(const market of ['US','CN'])for(const layout of [1,2,4])for(let variant=0;variant<4;variant++){
 const input={activeMarket:market,markets:{US:initial('US',layout,variant),CN:initial('CN',layout,variant)}};
 const [a,b,c]=symbols[market];
 const other=market==='US'?'CN':'US';
 const actions=[];
 const add=(kind,target='',extra={})=>actions.push({kind,target,...extra});
 for(const id of ['other','empty','featured','missing'])add('select',id);
 for(const target of [a,b,c,'',market==='US'?' brk.b ':' sz.list127 ','000001','\uFEFFß\u00a0','US.1234567890123','SH.BK12345678901','\u0085A','\ud800']){
  for(const kind of ['addSymbol','viewSymbol'])for(const active of [0,layout-1])add(kind,target,{active,name:'名称'});
 }
 for(const target of [a,b,c,'missing'])for(const kind of ['removeSymbol','toggleFeatured','radar'])add(kind,target);
 add('radar',symbols[other][0]);
 for(const name of ['  新组  ','精选','', 'A'.repeat(23)+'🧭'])for(const kind of ['addGroup','renameGroup'])add(kind,'other',{name});
 for(const target of ['featured','missing','other','empty'])for(const confirm of [true,false])add('deleteGroup',target,{confirm});
 for(const target of [other,market])add('switchMarket',target);
 for(const action of actions)exercise(input,[action]);
 exercise(input,[{kind:'select',target:'empty'},{kind:'addSymbol',target:c,active:layout-1},
  {kind:'removeSymbol',target:c},{kind:'addGroup',name:'新组'},{kind:'addSymbol',target:b,active:0},
  {kind:'renameGroup',target:'g-1700000000000-i',name:'Renamed'},{kind:'deleteGroup',target:'g-1700000000000-i'},
  {kind:'radar',target:c},{kind:'radar',target:c},{kind:'switchMarket',target:other},{kind:'switchMarket',target:market}]);
}
const digest=hash.digest('hex');
console.log(count+' watchlist transitions '+digest);
assert.equal(digest,"70b1f581b1f27a2330a07ad545946774d1c05422abd9e7b471ea67690c38d721");

let restoreOld;
if(reference){
 const src=readFileSync(resolve(reference,'web/src/main.tsx'),'utf8');
 const start=src.indexOf('const belongs='),end=src.indexOf('function restoreWorkspace',start);
 assert.ok(start>=0&&end>start);
 const source=src.slice(start,end);
 const js=ts.transpileModule(source,{compilerOptions:{target:ts.ScriptTarget.ES2022}}).outputText;
 restoreOld=Function('raw','market','base','periods',
  "const freshMarket=()=>base,normalizeCandleAppearance=()=>null,normalizeDrawingRecords=()=>({});"+
  js+";const {groups,selectedGroupId,tiles}=restoreMarket(raw,market);return {groups,selectedGroupId,tiles}");
}
const restoredHash=createHash('sha256');
let restoredCount=0;
for(const market of ['US','CN']){
 const base=initial(market,4,0);
 base.groups[0].symbols=[...symbols[market]];
 const periods=['1m','5m','15m','30m','60m','120m','240m','1d','1w','1mo'];
 const codes=['US.','US.MSFT','US.MSFT','US.legacy code','SH.','SZ.000001','SZ.000001','SH.bad',23,null,{},'us.A',''];
 const group={id:'a',name:' x'.repeat(11)+'x🧭',symbols:codes};
 const groups=[null,[],[null,{},'a',{id:'g',name:null}],[group],[group,{...group,id:'',name:''},group],
  [{id:'featured',name:'renamed',symbols:codes},group,{id:'featured',name:'copy'}]];
 const tiles=[null,{},...codes.map((symbol,i)=>({symbol,period:'1m',fillHistory:{id:i}})),
  {symbol:symbols[market][0],period:'5z'},...base.tiles];
 for(const symbols of [undefined,null,[],codes])for(const rows of groups)for(const selectedGroupId of [undefined,'deleted','a','','featured'])
  for(const list of [undefined,[],tiles,tiles.slice().reverse()]){
   const raw={symbols,groups:rows,selectedGroupId,tiles:list};
   const before=structuredClone(raw);
   const next=model.restoreWatchlist(raw,market,base,periods);
   assert.deepEqual(raw,before);
   if(restoreOld)assert.deepEqual(next,restoreOld(raw,market,base,periods));
   if(Array.isArray(list)&&next.tiles!==base.tiles)assert.ok(next.tiles.every(t=>list.includes(t)));
   assert.ok(next.tiles.length<=4);
   restoredHash.update(JSON.stringify(next));restoredCount++;
  }
}
const restoreDigest=restoredHash.digest('hex');
console.log(restoredCount+' saved workspaces '+restoreDigest);
assert.equal(restoreDigest,"79cfaa1301328bd0c5bd995511e16792c8b28571f059b2a65bcf66996529c487");

// Symbol linking is opt-in. Reuse the chart patch policy without replacing periods.
for(const kind of ['addSymbol','viewSymbol']){
 const us=initial('US',4,1);
 const state={activeMarket:'US',markets:{US:us,CN:initial('CN',1,1)}};
 const linked=native(state,{kind,target:'US.MSFT',active:2,linkSymbol:true}).state.markets.US;
 assert.deepEqual(linked.tiles.map(t=>t.symbol),Array(4).fill('US.MSFT'));
 assert.deepEqual(linked.tiles.map(t=>t.period),us.tiles.map(t=>t.period));
}

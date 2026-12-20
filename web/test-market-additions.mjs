import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
import {build} from 'esbuild';
const {priceGaps,gapOverlay}=await loadTS('priceGaps');
const {rankWindow}=await loadTS('industryRanks');
const {workspaceEntry}=await loadTS('workspaceModel');
const {marketEntry,secureEntryOrigin}=await loadTS('secureEntry');
const remote='https://quotes.example/chart',gateway='https://secure.example';
assert.equal(secureEntryOrigin(remote,false,'https://nas.local:8443',gateway),gateway);
assert.equal(secureEntryOrigin('http://nas.local:8088/chart',false,'https://nas.local:8443',gateway),'https://nas.local:8443');
for(const section of ['agents','connection','notifications','api']){
 const query=new URLSearchParams({settings:section});
 assert.equal(marketEntry('/chart',query,true),0);
 assert.equal(marketEntry('/chart',query,false),3);
}
const {tdxScope}=await loadTS('indicatorRules');
assert.equal(tdxScope('PRICE_GAP',undefined,['CN']).available,true);
assert.equal(tdxScope('PRICE_GAP',undefined,['US.AAPL']).available,true);
assert.equal(workspaceEntry('?settings=api',true,['5m']).settings,'api');
assert.equal(workspaceEntry('?view=api',true,['5m']).view,'api');
assert.equal(marketEntry('/chart',new URLSearchParams('settings=api'),true),0);
assert.equal(marketEntry('/chart',new URLSearchParams('settings=api'),false),3);
for(const secure of [true,false])assert.equal(marketEntry('/chart',new URLSearchParams('view=api'),!secure),4);
const history=[1,2,3].map((n)=>({day:'2026-12-0'+n,source:'eastmoney',rows:[
 {name:'甲',symbol:'A',flow:n===1?-1:n},{name:'乙',symbol:'B',flow:n===2?null:1}]}));
const matrix=rankWindow(history,history[2],10,'flow');
assert.equal(matrix.rows[0].sum,4);
assert.equal(matrix.rows[0].streak,2);
assert.equal(matrix.rows[0].delta,1);
assert.equal(matrix.rows[1].sum,null);
assert.equal(matrix.rows[1].streak,1);
const {routeIndicators,panePolicy}=await loadTS('indicatorControls');
const {searchIndicators}=await loadTS('indicatorSearch');
const name='PRICE_GAP';
assert.deepEqual(searchIndicators([name],{[name]:'跳空缺口 · GAP'},'缺口'),[name]);
assert.equal(panePolicy(name,'separate').pane,'main');
const indicator={id:'gap',name,visible:true,params:'{}'};
const route=routeIndicators([indicator],0,'1d',false,undefined,()=>({pane:'main',available:true}));
assert.deepEqual(route.active,[indicator]);
assert.equal(route.separateCount,0);
const bars=[[90,100],[105,109],[103,106],[100,104]].map(([low,high],i)=>({time:i+1,low,high,close:high}));
const partial=bars.slice(0,3);
assert.deepEqual(priceGaps(partial),[{start:1,end:2,low:100,high:103,up:true,filled:false}]);
assert.equal(priceGaps(partial,{minPercent:6}).length,0);
assert.equal(priceGaps(bars).length,0);
assert.equal(priceGaps(bars,{showFilled:true})[0].end,3);
assert.equal(priceGaps(bars.map(b=>({...b,low:200-b.high,high:200-b.low}))).length,0);
assert.equal(priceGaps(partial.map(b=>({...b,low:200-b.high,high:200-b.low})))[0].low,97);
const view=gapOverlay(partial,{labels:false}),rects=[];
view.attached({chart:{timeScale:()=>({timeToCoordinate:t=>t*10})},series:{priceToCoordinate:p=>150-p}});
const ctx={save(){},restore(){},strokeRect(){},setLineDash(){},fillRect(...args){rects.push(args)}};
view.paneViews()[0].renderer().draw({useMediaCoordinateSpace:fn=>fn({context:ctx,mediaSize:{width:500,height:100}})});
assert.deepEqual(rects,[[10,47,490,3]]);
assert.equal(ctx.fillStyle,'#939393');
assert.equal(ctx.strokeStyle,'#939393');
const snapshot=(day,values,source='a')=>({day,source,rows:values.map((turnover,i)=>({symbol:String(i),name:String(i),turnover}))});
const days=[snapshot('04',[4,3,2]),snapshot('03',[null,9,9]),snapshot('02',[5,3,2],'b'),snapshot('01',[3,4,5])];
const result=rankWindow(days,days[1],5,'turnover');
assert.deepEqual(result.dates.map(d=>d.day),['01','03']);
assert.deepEqual(result.rows.map(r=>r.delta),[1,0,null]);
const {workspaceView}=await loadTS('workspaceModel');
const {pointerKernel:k,drawingAction}=await loadTS('drawingEdits');
const handle=k.drag_begin(2,5,6);
assert.ok(!k.drag_move(handle,3,7,12,30,30));
assert.ok(k.drag_move(handle,2,-2,53,30,30));
assert.equal(k.drag_coord(handle,false),0);
assert.equal(k.drag_coord(handle,true),29);
assert.ok(k.drag_end(handle,true,1,10,2,13));
assert.ok(!k.drag_end(handle,true,1,10,2,13));
assert.equal(drawingAction('center',10,20,{time:10,price:10}).action,'issue');
assert.equal(drawingAction('band',12,20,{time:10,price:10}).action,'trend');
const heat=workspaceView('market_v2',{op:'breadth',columns:[[[2,1],[-2,3],[0,1],[null,3]]]})[0];
assert.deepEqual([heat.up,heat.flat,heat.down],[1,1,1]);
assert.notEqual(heat.colors[0],heat.colors[1]);
const scene=workspaceView('market_v2',{op:'scenarios',low:11,high:13,prices:[15,9,13,11,18],close:10,up:true});
assert.equal(scene.routes.length,3);
const sh={op:'scenarios',low:3606.4719,high:3648.4103,close:3619.74,
 prices:[3679.2742,3604.432,3648.4103,3606.4719,3641.2353],tail:[3605.5471],range:[3603.7343,3619.74]};
for(const up of [true,false]){
 const v=workspaceView('market_v2',{...sh,up});
 const bottom=v.top+v.height;
 assert.ok(v.wick[1]>bottom&&v.close<bottom&&v.close>v.top);
 const points=v.routes.map(r=>r.path.split(' L').slice(1).map(s=>Number(s.split(' ')[1])));
 assert.ok(points.every(p=>up?p[0]<v.close:p[0]>v.close));
 const leave=points[up?0:2],back=points[1],stay=points[up?2:0];
 assert.ok(up?leave[1]<v.top&&leave[2]<v.top:leave[1]>bottom&&leave[2]>bottom);
 assert.equal(leave[1],back[1]);
 assert.ok(back[2]>v.top&&back[2]<bottom);
 assert.ok(stay.every(y=>y>v.top&&y<bottom));
 assert.equal(v.choices[up?0:1].routes[up?0:2][0],up?'观察 B3':'观察 S3');
 for(const close of [3595,3660,sh.low,sh.high]){
  const w=workspaceView('market_v2',{...sh,close,up,range:[close,close]});
  assert.ok(w.routes.every(r=>Number.isFinite(r.end)));
 }
}
assert.equal(workspaceView('market_v2',{...sh,up:true,stale:true}),null);
const qqq={op:'scenarios',low:663.6009,high:664.33,prices:[663.6009,664.33,663.07,669.15,664.45,674.17,672.472]};
for(const close of [672.98,663.9,660,qqq.low,qqq.high]){
  const view=workspaceView('market_v2',{...qqq,close});
  const [up,range,down]=view.conditions;
  assert.equal(up.name,close>qqq.high?'向上延续':'向上突破');
  assert.equal(down.name,close<qqq.low?'向下延续':'向下跌破');
  assert.equal(range.name,close>=qqq.low&&close<=qqq.high?'中枢震荡':'回到中枢');
  if(close===672.98)assert.match(up.trigger,/674[.]17/);
  for(const i of [0,2]){
    const turns=view.routes[i].path.split(' L').slice(1).map(x=>Number(x.split(' ')[1]));
    assert.equal(turns.length,3);
    assert.ok(turns.every(y=>i===0?y<view.close:y>view.close));
  }
}
const output=await build({stdin:{resolveDir:import.meta.dirname,loader:'tsx',contents:`
import {renderToStaticMarkup as render} from 'react-dom/server';
import Panel from './src/StructurePanel';
import Settings from './src/SettingsPanel';
const data={as_of:1,close:10,period:'5m',stale:false,strokes:[[1,10],[2,15],[3,9],[4,13],[5,11],[6,18]],platforms:[{start:1,end:4,low:11,high:13}],volume:[],candidates:['一买','一卖','二买','二卖','三买','三卖'].map((kind,index)=>({kind,index}))};
const paths=['向上延续','平台震荡','向下延续'].map(name=>({name,trigger:'测试',invalid:'失效'}));
export const scenarios=render(<Panel data={{...data,paths}} us={false}/>);
export const stale=render(<Panel data={{...data,stale:true,paths}} us={false}/>);
export const markup=render(<Panel data={data} us={true}/>);
export const unavailable=render(<Settings tab="notifications" onTab={()=>{}} onClose={()=>{}}>管理</Settings>);
export const api=render(<Settings tab="api" secure onTab={()=>{}} onClose={()=>{}}>管理</Settings>);
export const settings=render(<Settings tab="indicators" onTab={()=>{}} onClose={()=>{}}>测试</Settings>);
`},bundle:true,write:false,platform:'node',format:'cjs',jsx:'automatic',packages:'external',
 plugins:[{name:'static-settings-environment',setup(builder){
  builder.onLoad({filter:/[\\/]workspaceModel\.ts$/},()=>({contents:
   'export const workspaceView=()=>('+JSON.stringify(scene)+');'}));
  // The static markup test has no browser origin or native dialog. Keep the
  // actual panel and all routing assertions, substituting only DOM bindings.
  builder.onLoad({filter:/[\\/]secureChart\.ts$/},()=>({contents:
   'export const inlineLogin=false,getChartCsrf=()=>"",setSettingsSession=()=>{};'}));
  builder.onLoad({filter:/[\\/]operatorLogin\.ts$/},()=>({contents:
   'export function mountLoginCard(){throw Error("requires a browser")}'}));
 }}]});
const target={exports:{}};
const {createRequire}=await import('node:module');
new Function('module','exports','require',output.outputFiles[0].text)(target,target.exports,createRequire(import.meta.url));
for(const label of ['B1','B2','B3','S1','S2','S3'])assert.ok(target.exports.markup.includes('<b>'+label+'</b>'));
assert.match(target.exports.markup,/平台震荡区间/);
assert.doesNotMatch(target.exports.markup,/历史分型|情景示意|<polyline/);
assert.match(target.exports.markup,/参考中枢/);
assert.match(target.exports.markup,/9 – 15/);
assert.match(target.exports.scenarios,/历史参考笔与三条条件走势/);
for(const dash of ['10 4','2 4','8 3 2 3'])assert.ok(target.exports.scenarios.includes('stroke-dasharray="'+dash+'"'));
assert.doesNotMatch(target.exports.stale,/条件路径|向上延续/);
assert.match(target.exports.settings,/aria-selected="true">指标管理/);
assert.ok(!target.exports.settings.includes("API 管理<small>需登录"));
assert.match(target.exports.unavailable,/未连接安全入口/);
assert.doesNotMatch(target.exports.unavailable,/href=/);
assert.match(target.exports.api,/安全看盘 · 已登录/);
assert.ok(!target.exports.api.includes('需登录'));
console.log('PASS gap overlay, indicator search and routing, ranks, B/S labels and settings markup');

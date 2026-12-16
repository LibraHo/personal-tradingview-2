import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {clearSymbolDrawings,groupView,changeGroup,syncGroups,stampBatch}=await loadTS('drawingGroups');
const {drawingsForPeriod:view,updateDrawingRecords:save}=await loadTS('drawingScope');
const {drawingSelection}=await loadTS('workspaceModel');
const symbol='US.QQQ', period='5m',key=symbol+':'+period;
const shared={id:'reference',price:100,periods:['5m','30m']};
let w={drawings:{[key]:[{id:'manual',price:101}],'US.AAPL:5m':[{id:'manual',price:99}]},trends:{},fibos:{},measures:{}};
for(const id of ['a','b']){
 const run='run'+id+'.';
 const batch=stampBatch({trends:[],fibos:[],horizontal:[shared]},run);
 const horizontal=view(w.drawings,symbol,period);
 assert.deepEqual(drawingSelection({horizontal,trends:[],fibos:[]},batch).horizontal,[0]);
 w.drawings=save(w.drawings,symbol,period,[...horizontal,...batch.horizontal]);
 w=changeGroup(w,symbol,{op:'create',target:id,name:id,run});
}
w=JSON.parse(JSON.stringify(w));
const groups=()=>groupView(w,symbol,period);
assert.deepEqual(groups().folders.map(g=>g.keys.length),[1,1]);
{
 const other='US.QQQM';
 const folders=[{id:'empty',name:'empty',keys:[]}];
 const original={...w,drawingFolders:{...w.drawingFolders,[symbol]:[...w.drawingFolders[symbol],...folders],[other]:folders}};
 for(const field of ['drawings','trends','fibos','measures']){
   original[field]={...w[field],[symbol+':1d']:[{id:'hidden',visible:false}],[other+':1d']:[{id:'other'}]};
 }
 const after=JSON.parse(JSON.stringify(clearSymbolDrawings(original,symbol)));
 assert.equal(groupView(after,symbol,period).folders.length,0);
 assert.deepEqual(after.drawingFolders,{[other]:folders});
 assert.equal(original.drawingFolders[symbol].length,3);
 for(const field of ['drawings','trends','fibos','measures']){
   assert.equal(Object.keys(after[field]).some(k=>k.startsWith(symbol+':')),false);
   assert.deepEqual(after[field][other+':1d'],[{id:'other'}]);
 }
 assert.deepEqual(clearSymbolDrawings(after,other).drawingFolders,{});
 assert.equal(after.drawings['US.AAPL:5m'][0].price,99);
}
const member=groups().member('horizontal','manual');
assert.equal(member[1],'');
w=changeGroup(w,symbol,{op:'move',target:'a',key:member[0]});
const next=view(w.drawings,symbol,period).map(r=>r.id==='manual'?{...r,periods:['5m','1d']}:r);
w=syncGroups(w,symbol,{drawings:save(w.drawings,symbol,period,next)});
const daily=groupView(w,symbol,'1d').member('horizontal',w.drawings['US.QQQ:1d'][0].id);
assert.equal(daily[1],'a');
w=changeGroup(w,symbol,{op:'move',target:'',key:daily[0]});
w=changeGroup(w,symbol,{op:'delete',target:'a'});
assert.deepEqual(view(w.drawings,symbol,'5m').map(r=>r.price).sort(),[100,101]);
assert.equal(w.drawings['US.QQQ:30m'].length,1);
assert.equal(w.drawings['US.QQQ:1d'].length,1);
assert.equal(w.drawings['US.AAPL:5m'][0].price,99);
w=changeGroup(w,symbol,{op:'dissolve',target:'b'});
assert.equal(groups().folders.length,0);
assert.equal(w.drawings[key].length,2);
console.log('Drawing group isolation, linked scopes, reload and dissolution passed');

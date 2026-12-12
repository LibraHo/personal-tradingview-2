import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {createChartFeed}=await loadTS('chartFeed');
const feed=createChartFeed(),other=createChartFeed();
const bars=[{time:5,close:100},{time:10,close:90},{time:20,close:99}];
assert.deepEqual(feed.readout(bars,10,true),{hoverIndex:1,quoteIndex:1,projected:false,quoteChange:-10});
assert.equal(other.readout([],null,true).quoteIndex,-1);
assert.equal(feed.readout(bars,null,true).quoteChange,10);
assert.equal(feed.readout(bars,5,true).quoteChange,null);
assert.equal(feed.readout(bars,15,true).quoteIndex,2);
assert.equal(feed.readout(bars,10,false).quoteIndex,-1);
for(const cursor of [25,'outside-grid']){
 const view=feed.readout(bars,cursor,true);
 assert.ok(view.projected);
 assert.equal(view.quoteIndex,-1);
}
assert.equal(feed.readout([...bars,{time:30,close:0},{time:35,close:10}],35,true).quoteChange,null);
const {readTemplates,templateUpdate,putTemplates}=await loadTS('workspaceTemplates');
const rows=[{id:'a',params:'{"period":20}'}];
const templates=readTemplates({old:rows,invalid:99},rows=>rows);
assert.deepEqual(templates,{old:rows});
assert.equal(templates.old,rows);
assert.throws(()=>readTemplates([],v=>v),/模板数据无效/);
assert.equal(templateUpdate(templates,'  ',rows,true,false),null);
assert.equal(templateUpdate(templates,'x',rows,true,true),null);
const next=templateUpdate(templates,'  日线📊  ',rows,true,false);
assert.equal(next['日线📊'],rows);
const original=globalThis.fetch;
try{
 globalThis.fetch=async()=>Response.json({detail:'设置过大'},{status:413});
 await assert.rejects(putTemplates(next),/设置过大/);
 assert.equal(templates['日线📊'],undefined);
 globalThis.fetch=async()=>new Response('unexpected login page');
 await assert.rejects(putTemplates(next),/模板保存失败/);
 globalThis.fetch=async(url,init)=>{
  assert.equal(url,'/api/settings/templates');
  assert.deepEqual(JSON.parse(init.body),{value:next});
  return Response.json({ok:true});
 };
 assert.equal(await putTemplates(next),next);
}finally{globalThis.fetch=original}

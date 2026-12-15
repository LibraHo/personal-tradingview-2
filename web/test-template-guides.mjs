import assert from 'node:assert/strict';
import {moduleUrl} from './test-load-ts.mjs';
const {templateGuides}=await import(moduleUrl('templateGuides'));
const {guideIndex}=await import(moduleUrl('indicatorSearch'));
const names=Object.keys(templateGuides);
const labels=Object.fromEntries(names.map(id=>[id,templateGuides[id].title+' '+templateGuides[id].keywords]));
const index=guideIndex(names,labels);
assert.equal(index.query('妖启通道').length,3);
for(const [term,id] of [['妖股通道Z','YAOQI_CHANNEL'],['妖启潜伏','YAOQI_SIGNAL'],['主升加速','YAOQI_SIGNAL'],['妖股资金流F','YAOQI_VOLUME'],['底部抄底','YAOQI_VOLUME']]){
 index.hash('#'+id);
 assert.deepEqual(index.query(term).map(i=>names[i]),[id]);
 assert.equal(names[index.current()],id);
 assert.ok(templateGuides[id].blocks.some(b=>b.text.includes('指标模板')));
}
console.log('Template guide search and direct links passed');

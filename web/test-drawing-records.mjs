import assert from 'node:assert/strict';
import {loadTS,loadFrozenTS} from './test-load-ts.mjs';
const {normalizeDrawingRecords:normalize}=await loadTS('drawingTools');
const root=process.env.NAS_MARKET_V1_REFERENCE;
const old=root&&await loadFrozenTS(root,'drawingTools');
const key='US.\ud801:5m';
function restore(kind,rows){
 const value={[key]:rows,empty:[],bad:{},other:[...rows].reverse()};
 const expected=structuredClone(value);
 const actual=normalize(value,kind);
 if(old)assert.deepEqual(actual,old.normalizeDrawingRecords(value,kind));
 assert.deepEqual(value,expected);
 assert.deepEqual(actual.empty,[]);
 assert.ok(!('bad' in actual));
 return actual[key];
}
const long='图'.repeat(126)+'🕯';
const rows=restore('horizontal',[
 {id:'same',price:-1},{id:'same',price:2},{id:long,price:3},{id:long+'X',price:4},
 {id:'\ud801',price:5},{id:'\ud802',price:6},{id:'\ud801',price:7},
 8,'9',NaN,Infinity,{price:0},{price:12,id:'horizontal-'+key+'-7'},
]);
assert.deepEqual(rows.map(r=>r.id),['horizontal-'+key+'-1',long,'horizontal-'+key+'-3',
 '\ud801','\ud802','horizontal-'+key+'-6','horizontal-'+key+'-7','horizontal-'+key+'-12']);
assert.equal(restore('horizontal',[null,...Array(110).fill(12)]).length,99);
const a={time:-0,price:4},b={time:14,price:4},c={time:0,price:5};
const trends=restore('trend',[[a,b],{id:'x',points:[a,b],extend:'left'},[a,c],{points:[a,b],extend:'bad'}]);
assert.deepEqual(trends.map(t=>t.extend),['none','left','none']);
assert.ok(Object.is(trends[0].points[0].time,-0));
assert.deepEqual(restore('measure',[
 {axis:'horizontal',points:[a,b]},{axis:'vertical',points:[a,c]},
 {axis:'horizontal',points:[a,c]},{axis:'vertical',points:[a,b]},
]).map(r=>r.axis),['horizontal','vertical']);
const [fib]=restore('fib',[{points:[a,b],levels:[-0,1,1,'1',NaN,null,4.236,4.237],
 levelColors:{'0x1':'#112233','-1':'#ffffff'}}]);
assert.deepEqual(fib.levels,[-0,1,1,4.236]);
assert.deepEqual(fib.levelColors,{'1':'#112233'});

import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';

const bytes = await readFile(new URL('./src/wasm/candles.wasm',import.meta.url));
const events = {rect:[],label:[]};
const {instance} = await WebAssembly.instantiate(bytes,{canvas:{
  rect:(...args)=>events.rect.push(args),label:(...args)=>events.label.push(args),
}});
const engine = instance.exports;
function draw(x=-1,y=-1) {
  events.rect.length = events.label.length = 0;
  engine.draw(365,224,x,y);
  for (const command of [...events.rect,...events.label]) assert.ok(command.every(Number.isFinite));
  return events.rect.filter(([kind])=>kind===1 || kind===2);
}
engine.fit();
assert.equal(draw().length,0);
for (let i=0;i<6;i++) engine.append(1000+i*300,10,14,7,i%2 ? 8 : 13);
engine.fit();
const full = draw(25,70);
assert.equal(full.length,12);
assert.deepEqual(full.filter((_,i)=>i%2===0).map(([kind])=>kind),[1,2,1,2,1,2]);
const [wick,body] = full;
assert.ok(wick[2] < body[2] && wick[2]+wick[4] > body[2]+body[4]);
assert.equal(events.label.find(([kind])=>kind===2)[3],1000);
engine.navigate(365,150,0,0.5);
assert.ok(draw(150,90).length < full.length);
const middle = events.label.find(([kind])=>kind===2)[3];
engine.navigate(365,150,-1500,1);
draw(150,90);
assert.ok(events.label.find(([kind])=>kind===2)[3] > middle);
engine.scale_price(2);
const compressed = draw()[0][4];
engine.fit();
assert.ok(draw()[0][4] > compressed);
assert.deepEqual(draw(),full);
console.log('Rust/WASM candle geometry, timestamps, drag, zoom and fit passed');

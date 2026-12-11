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

// The public scale API exposes coordinates rather than the log offset selected
// for a pane. Check each offset used by the V1 autoscaler in both directions.
for(let digits=4;digits<=19;digits++){
  const log=p=>Math.abs(p)<1e-15?0:Math.sign(p)*(Math.log10(Math.abs(p)+1/(10**digits))+digits);
  for(const height of [-12.5,23]){
    const y=p=>197+height*log(p);
    assert.equal(engine.log_prices(-2,3,y(-2),y(3),y(0),y(1),y(100)),1);
    for(const price of [-2,-1e-11,-1e-16,0,1e-16,1e-13,.01,1,3]){
      assert.ok(Math.abs(engine.price_y(price)-y(price))<1e-10);
    }
  }
}
assert.equal(engine.log_prices(-2,3,200,10,5,5,5),0);
assert.equal(engine.price_y(7),7);
assert.equal(engine.linear_prices(1,1,20,20),0);
assert.equal(engine.linear_prices(0,100,20,Infinity),0);
assert.equal(engine.linear_prices(0,100,20,220),1);
assert.equal(engine.price_y(50),120);

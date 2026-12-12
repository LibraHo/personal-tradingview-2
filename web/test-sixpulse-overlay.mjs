import assert from 'node:assert/strict';
import {loadTS,loadFrozenTS} from './test-load-ts.mjs';

const current=await loadTS('sixpulseLevelsOverlay');
const root=process.env.NAS_MARKET_V1_REFERENCE;
const original=root&&await loadFrozenTS(root,'sixpulseLevelsOverlay');
const bars=Array.from({length:90},(_,i)=>{
 const close=6+Math.sin(i*.37)*.7+Math.cos(i*.11)*.2;
 return {time:i+1,open:close-.03,close,high:close+.08,low:close-.09,volume:100};
});
function renderer(module){
 const primitive=module.sixPulseLevelsOverlay(bars,{},.01,{entry:'#f0f0f0',exit:'#0f0f0f'});
 const view=primitive.paneViews()[0].renderer();
 return (x,coordinates,height=100)=>{
  const paths=[],texts=[],boxes=[];
  let index=0,start;
  const scale={timeToCoordinate:()=>x,options:()=>({barSpacing:7.5})};
  const chart={timeScale:()=>scale,options:()=>({layout:{background:{topColor:'#eee'}}})};
  const series={priceToCoordinate:()=>coordinates[index++]??null};
  const context={
   save(){},restore(){},beginPath(){},rect(){},clip(){},setLineDash(){},stroke(){},
   measureText(text){return {width:text.length*6.25+(this.font.startsWith('600')?3:0)}},
   moveTo(x,y){start=[x,y]},lineTo(x,y){paths.push([...start,x,y,this.strokeStyle,this.lineWidth])},
   fillRect(...args){boxes.push([...args,this.fillStyle])},
   fillText(text,x,y){texts.push({text,x,y,font:this.font,color:this.fillStyle})},
  };
  primitive.attached({chart,series,requestUpdate(){}});
  view.draw({useMediaCoordinateSpace:draw=>draw({context,mediaSize:{width:300,height}})});
  primitive.detached();
  return {paths,texts,boxes};
 };
}
const draw=renderer(current),baseline=original&&renderer(original);
function check(...args){
 const result=draw(...args);
 if(baseline)assert.deepEqual(result,baseline(...args));
 return result;
}
const top=check(150,[8,8,8]);
assert.deepEqual(top.texts.map(label=>label.y),[10,26,42]);
assert.ok(top.texts.every(label=>label.x===173));
assert.deepEqual(top.paths[0].slice(0,4),[157,8,169,8]);
assert.deepEqual(top.paths[1].slice(0,4),[169,8,170,10]);
const bottom=check(300,[92,92,92]);
assert.deepEqual(bottom.texts.map(label=>label.y),[58,74,90]);
assert.deepEqual(bottom.paths[0].slice(0,4),[293,92,281,92]);
assert.ok(bottom.texts.every(label=>label.x<277));
const sorted=check(100,[46.125,21.25,34.5]);
assert.deepEqual(sorted.paths.filter((_,i)=>i%2===0).map(path=>path[1]),[21.25,34.5,46.125]);
assert.equal(check(100,[null,7.99,92.01]).texts.length,0);
assert.equal(check(301,[10,20,30]).texts.length,0);
assert.equal(check(0,[8,8,8],16).texts[0].y,10);
assert.deepEqual(check(150,[8,8,8]),top);
console.log('SixPulse label layout: sorting, clipping, tick anchors, edge offsets and repeated draws passed');

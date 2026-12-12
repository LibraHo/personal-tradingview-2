import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {loadFrozenTS,loadTS} from './test-load-ts.mjs';

const chart=await WebAssembly.instantiate(readFileSync(new URL('./src/wasm/candles.wasm',import.meta.url)),{canvas:{rect(){},label(){}}});
const geometry=chart.instance.exports;
const {trendExtension}=await loadTS('TrendExtensions');
const current=(...args)=>trendExtension(geometry,...args);
const source=process.env.NAS_MARKET_V1_REFERENCE||process.env.NAS_MARKET_V1_TRADE_REFERENCE;
const old=source?(await loadFrozenTS(source,'TrendExtensions')).trendExtension:null;

function replay(factory,options){
 const {points,extend,selected,lineWidth,lineStyle,gradient,external,nested}=options;
 const tape=[];
 const line={id:'test',points,extend,lineWidth,lineStyle,color:'#12aBcD'};
 const x=t=>{tape.push(['x',t]);return t===404?null:t};
 const y=p=>{tape.push(['y',p]);return p===404?null:p};
 const theme=gradient?{topColor:'#100',bottomColor:'#112'}:{color:'#abc'};
 const host={
  chart:{timeScale:()=>({timeToCoordinate:x}),options(){tape.push(['theme']);return {layout:{background:theme,textColor:'#fff'}}}},
  series:{priceToCoordinate:y},requestUpdate(){tape.push(['requestUpdate'])}
 };
 let paintedNested=false;
 const context=new Proxy({},{
  get:(_,name)=>(...args)=>{
   tape.push([name,...args]);
   if(nested&&!paintedNested&&name==='moveTo'){
    paintedNested=true;
    tape.push(replay(factory,{...options,points:[{time:30,price:90},{time:40,price:-2}],extend:'left',selected:false,nested:false}));
   }
  },
  set:(_,name,value)=>{tape.push([name,value]);return true}
 });
 const primitive=factory(line,selected,external?x:undefined),view=primitive.paneViews()[0];
 const draw=()=>view.renderer().draw({useMediaCoordinateSpace(fn){fn({context,mediaSize:{width:151.5,height:90}})}});
 draw();primitive.attached(host);draw();
 primitive.updateDrawing({...line,points:[...line.points].reverse(),extend:'right'});draw();
 primitive.detached();draw();
 return tape;
}

const base={points:[{time:1,price:30},{time:2,price:20}],extend:'both',selected:true,
 lineWidth:2,lineStyle:0,gradient:true,external:true,nested:false};
assert.ok(replay(current,base).some(row=>row[0]==='arc'&&row[3]===6));
if(old){
 let count=0;
 for(const points of [base.points,[...base.points].reverse(),[{time:-10,price:1.5},{time:200,price:4}],
    [{time:3,price:10},{time:3,price:20}],[{time:404,price:10},{time:3,price:20}],
    [{time:3,price:404},{time:4,price:20}]]){
  for(const extend of ['none','left','right','both']){
   for(const selected of [false,true]){
    for(const lineWidth of [1,2,4]){
     for(const lineStyle of [0,1,2]){
      for(const gradient of [false,true]){
       const options={...base,points,extend,selected,lineWidth,lineStyle,gradient,external:gradient,nested:lineStyle===2&&selected};
       assert.deepEqual(replay(current,options),replay(old,options));count++;
      }
     }
    }
   }
  }
 }
 console.log(count+' trend paint and update traces matched frozen V1');
}

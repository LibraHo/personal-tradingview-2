import ts from 'typescript';
import {readFileSync} from 'node:fs';
import assert from 'node:assert/strict';
const read=path=>readFileSync(new URL(path,import.meta.url));
const js=ts.transpileModule(read('./src/SessionBackground.ts').toString(),{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
const {createSessionBackground,sessionColors}=await import('data:text/javascript;base64,'+Buffer.from(js).toString('base64'));
const background=createSessionBackground(await WebAssembly.compile(read('./src/wasm/candles.wasm')));
const bars=[{time:1,session:'overnight',session_date:'a'},{time:2,session:'pre',session_date:'a'},{time:3,session:'pre',session_date:'a'},{time:4,session:'regular',session_date:'a'},{time:5,session:'post',session_date:'a'}];
function paint(bars,x,width,spacing=10){
 const calls=[],primitive=background(bars);
 primitive.attached({chart:{timeScale:()=>({timeToCoordinate:x,options:()=>({barSpacing:spacing})})},requestUpdate(){}});
 const view=primitive.paneViews()[0];
 assert.equal(view.zOrder(),'bottom');
 const draw=()=>view.renderer().draw({useMediaCoordinateSpace:fn=>fn({context:{save(){},restore(){},fillRect(...a){calls.push([this.fillStyle,...a])}},mediaSize:{width,height:200}})});
 draw();primitive.detached();draw();
 return calls;
}
const {pre,post,overnight}=sessionColors;
assert.equal(new Set(Object.values(sessionColors)).size,3);
assert.deepEqual(paint(bars,t=>t*10-10,42),[[overnight,0,0,5,200],[pre,5,0,20,200],[post,35,0,7,200]]);
assert.deepEqual(paint(bars.filter(b=>b.session==='regular'),()=>10,100),[]);
const adjacent=[0,1,2,3,4,5].map(time=>({time,session:'pre',session_date:time<=1?'a':'b'}));
assert.deepEqual(paint(adjacent,t=>t===3?null:t*5,22,5),[[pre,0,0,7.5,200],[pre,7.5,0,5,200],[pre,17.5,0,4.5,200]]);
assert.deepEqual(paint([],()=>0,20),[]);
console.log('Rust session underlay passed date boundaries, regular exclusion, clipping, missing coordinates and detach.');

import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import ts from 'typescript';
import React from 'react';

// Exercise the actual TSX preview and saved drawing geometry without mounting a chart or network.
const file = new URL('./src/AnalysisDrawings.tsx', import.meta.url);
const source = ts.createSourceFile('AnalysisDrawings.tsx', readFileSync(file,'utf8'), ts.ScriptTarget.Latest, true);
const parts = source.statements.filter(s =>
  ts.isFunctionDeclaration(s) && ['Preview','batchFor'].includes(s.name?.text) ||
  ts.isVariableStatement(s) && ['colors','price'].includes(s.declarationList.declarations[0].name.getText())
);
const code = ts.transpileModule(parts.map(s=>s.getText()).join('\n'), {
  compilerOptions:{target:ts.ScriptTarget.ES2022, jsx:ts.JsxEmit.React}
}).outputText;
const {Preview,batchFor} = new Function('React',code+';return {Preview,batchFor}')(React);
const strokes = [10,16,8,13,9,12,8,13,9,12,9].map((p,i)=>[1700000000+i*1800,p]);
const zone = {start:1,end:9,origin_time:strokes[1][0],low:9,high:13,range_low:8,range_high:16,clipped:false};
const data = {platforms:[zone],strokes,candidates:[]};
const proposals = ['chan-center','chan-range'].map((id,i)=>({
  id, lines:(i?[8,16]:[9,13]).map(price=>({kind:'horizontal',id:id+price,points:[{time:zone.origin_time,price}]}))
}));
const save = () => batchFor(false,proposals,{}, {structure:data},'30m','strokes');
const saved = save().trends;
assert.deepEqual(saved.map(t=>t.points), [[9,13],[8,16]].map(([low,high])=>[
  {time:strokes[1][0],price:low},{time:strokes[9][0],price:high}
]));
const svg = Preview({trace:strokes,candles:strokes.map(([t,p])=>[t,p,p,p,p]),data,proposals,us:false});
function* elements(node) {
  if(Array.isArray(node)){for(const child of node)yield* elements(child)}
  else if(React.isValidElement(node)){yield node;yield* elements(node.props.children)}
}
const nodes = [...elements(svg)];
const candles = nodes.filter(n=>n.type==='g' && typeof n.key==='string' && n.key.startsWith('170'));
assert.equal(candles.length,strokes.length);
const x = i=>[...elements(candles[i])].find(n=>n.type==='line').props.x1;
const bounds = nodes.filter(n=>n.type==='line' && n.props.x1!==n.props.x2);
assert.equal(bounds.length,4);
for(const line of bounds)assert.deepEqual([line.props.x1,line.props.x2],[x(1),x(9)]);
zone.clipped=true;
assert.throws(save,/重新计算/);
console.log('Chan preview, applied rectangles and clipped snapshot rejection passed');

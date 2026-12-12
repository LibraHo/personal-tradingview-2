import type {DrawingPoint} from './drawingTools';
import {workspaceView} from './workspaceModel';

export type Pattern='doubleBottom'|'doubleTop'|'multiBottom'|'multiTop'|'flag';
function edit<T>(op:string,data:object={}){
 return workspaceView<T>('drawing_edits',{op,...data});
}
const patterns=edit<{names:[Pattern,string][];multiple:Pattern[]}>('patterns');
export const patternNames=Object.fromEntries(patterns.names) as Readonly<Record<Pattern,string>>;
const multiple=new Set(patterns.multiple);
export function isPattern(tool:string):tool is Pattern{return Object.hasOwn(patternNames,tool)}
export function multi(tool:Pattern){return multiple.has(tool)}
export function anchorHint(tool:Pattern,index:number){
 return edit<string|null>('anchor_hint',{tool,index})??undefined;
}
export function patternSegments(tool:Pattern,p:DrawingPoint[]):DrawingPoint[][]{
 const pairs=edit<[number,number][]>('pattern_edges',{tool,count:p.length});
 return pairs.map(([a,b])=>[p[a],p[b]]);
}

export function patternSegmentName(id:string){
 return edit<string|null>('segment_name',{id})??undefined;
}

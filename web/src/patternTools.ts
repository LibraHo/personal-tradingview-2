import type {DrawingPoint} from './drawingTools';

export const patternNames={doubleBottom:'W 底',doubleTop:'M 顶',multiBottom:'多重底',multiTop:'多重顶',flag:'旗形'} as const;
export type Pattern=keyof typeof patternNames;
export function isPattern(tool:string):tool is Pattern{return Object.hasOwn(patternNames,tool)}
export function multi(tool:Pattern){return tool==='multiBottom'||tool==='multiTop'}
export function anchorHint(tool:Pattern,index:number){
 if(tool==='flag')return ['旗杆起点','旗杆终点／通道第一侧起点','对侧起点','第一侧终点','对侧终点'][index];
 const bottom=tool==='multiBottom'||tool==='doubleBottom';
 const valley=multi(tool)?index%2===0:index%2===1;
 return (valley===bottom?'低点':'高点');
}
export function patternSegments(tool:Pattern,p:DrawingPoint[]):DrawingPoint[][]{
 const edges=tool==='flag'?[[0,1],[1,2],[1,3],[2,4]]:p.slice(1).map((_,i)=>[i,i+1]);
 return edges.filter(([,end])=>end<p.length).map(([a,b])=>[p[a],p[b]]);
}

export function patternSegmentName(id:string){
 const match=id.match(/-(doubleBottom|doubleTop|multiBottom|multiTop|flag)-(\d+)$/);
 return match?patternNames[match[1] as Pattern]+' · 线段 '+(Number(match[2])+1):undefined;
}

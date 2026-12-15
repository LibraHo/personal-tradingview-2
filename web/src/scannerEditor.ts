import {workspaceView} from './workspaceModel';
import {graphCatalog} from './tdxIndicators';
export type Operand = {name:string; line:string; params:Record<string,number>; value:number; scale?:number; offset?:number};
export type Rule = {name?:string; left:Operand; op:string; right:Operand; period?:string; offset?:number; temporal?:string; window?:number; min_count?:number; max_count?:number|null};

type Item={label:string;lines:string[];params:Record<string,number>};
type Definition={name:string;label:string;line:string;value:number;lines:string[];params:[string,number][];period?:string|null};
type Choices={names:string[];presets:[string,string][]};
type WatchOperand=[name:string,line:string,value:number];
type WatchSignal=[label:string,detail:string,left:WatchOperand,op:string,right:WatchOperand];
type Editor={
  watchGroups:[string,WatchSignal[]][];
  catalog:Definition[];operators:[string,string][];periods:string[];US:Choices;CN:Choices;
  defaults:{left:string;op:string;right:string;value:number;temporal:string};
  limits:{rules:number;offset:number;parameter:number;window:number;lookback:number};
  timing:[string,string,boolean,string|null][];
};

export const editor=workspaceView<Editor>('scanner_editor',{
  formulas:Object.entries(graphCatalog).map(([name,{market,period,label,outputs}])=>({
    name,market,period,label,outputs:Object.entries(outputs),
  })),
});
const definitions=Object.fromEntries(editor.catalog.map(row=>[row.name,row]));
export const catalog:Record<string,Item>=Object.fromEntries(editor.catalog.map(row=>[
  row.name,{label:row.label,lines:row.lines,params:Object.fromEntries(row.params)},
]));
export const operators:Record<string,string>=Object.fromEntries(editor.operators);

export function operand(name:string,line=definitions[name].line,value=definitions[name].value):Operand{
  return {name,line,params:Object.fromEntries(definitions[name].params),value};
}
export function defaultRule():Rule{
  const {left,op,right}=editor.defaults;
  return {left:operand(left),op,right:operand(right)};
}
export function presetInput(kind:string){
  const item=definitions[kind];
  return {kind,base:defaultRule(),formula:item?operand(kind):undefined,
    label:item?.label,period:item?.period??undefined};
}

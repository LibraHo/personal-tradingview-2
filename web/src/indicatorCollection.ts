import {indicatorPane,type Indicator} from './indicators';
import {workspaceView} from './workspaceModel';

export function distinctIndicators(rows:Indicator[],periods?:string[]) {
 const settings=rows.map(row=>{
  const {id,params,...rest}=row;
  let inputs:unknown=params;
  try{inputs=JSON.parse(params)}catch{}
  return {...rest,pane:indicatorPane(row),params:inputs};
 });
 const selected=workspaceView<[number,boolean][]>('indicators',{rows:settings,periods});
 return selected.map(([i,expand])=>expand&&periods?{...rows[i],periods:[...periods]}:rows[i]);
}

export function hasIndicator(rows:Indicator[],name:string,title?:string) {
 return workspaceView<boolean>('duplicate',{rows:rows.map(({name,title})=>({name,title})),name,title});
}

export function appendIndicator(rows:Indicator[],item:Indicator) {
 return hasIndicator(rows,item.name,item.title)?rows:[...rows,item];
}

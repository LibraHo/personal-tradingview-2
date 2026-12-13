import {workspaceView} from './workspaceModel';
// Move only the displayed subplot slots. Overlays and filtered rows retain their positions.
export function movePane<T extends {id:string}>(items:T[],ids:string[],from:string,to:string){
  const visible=new Set(ids);
  const panes=items.filter(item=>visible.has(item.id));
  const a=panes.findIndex(item=>item.id===from),b=panes.findIndex(item=>item.id===to);
  if(a<0||b<0||a===b)return items;
  const order=workspaceView<number[]>('market_v2',{op:'order',ids:panes.map(v=>v.id),from,to});
  let index=0;
  return items.map(item=>visible.has(item.id)?panes[order[index++]]:item);
}

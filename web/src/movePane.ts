// Move only the displayed subplot slots. Overlays and filtered rows retain their positions.
export function movePane<T extends {id:string}>(items:T[],ids:string[],from:string,to:string){
  const visible=new Set(ids);
  const panes=items.filter(item=>visible.has(item.id));
  const a=panes.findIndex(item=>item.id===from),b=panes.findIndex(item=>item.id===to);
  if(a<0||b<0||a===b)return items;
  panes.splice(b,0,panes.splice(a,1)[0]);
  let index=0;
  return items.map(item=>visible.has(item.id)?panes[index++]:item);
}

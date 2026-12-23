type Settings={
 showPaneSignals?:boolean;paneSignals?:Record<string,boolean>;
 structureHints?:boolean;divergences?:boolean;nearCross?:boolean;
};

// Event names and sides come from the WASM detector. Old templates only
// contain the three family switches. A per-marker preference takes priority.
export const macdSignalPairs=[
 ['formed','structureHints','底部结构','顶部结构'],
 ['divergence','divergences','底背离','顶背离'],
 ['nearCross','nearCross','死叉不死','金叉不金'],
 ['dull','structureHints','底钝化','顶钝化'],
 ['cleared','structureHints','底钝化消失','顶钝化消失'],
] as const;
export const macdSides=['bottom','top'] as const;
export function macdVisibility(p:Settings){
 const shown=new Set<string>();
 const families={structureHints:false,divergences:false,nearCross:false};
 if(p.showPaneSignals!==false){
  for(const [state,family] of macdSignalPairs){
   for(const side of macdSides){
    const key=side+'.'+state;
    if((p.paneSignals?.[key]??p[family])!==false){
     shown.add(key);
     families[family]=true;
    }
   }
  }
 }
 return {families,shown};
}

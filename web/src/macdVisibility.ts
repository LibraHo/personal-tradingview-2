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

export const macdSearchTerms='平滑异同移动平均 量能虚线 OBV 零轴黄灯 低位金叉 钱袋 二次金叉 动能转折 笑脸 斐波那契 计数 底部结构 顶部结构 底背离 顶背离 死叉不死 金叉不金 钝化 DIF DEA';
export const macdDisplayItems=[
 ['fyLow','低位金叉 · 钱袋'],['fySecond','二次金叉 · ②'],['fyTurn','动能转折 · 笑脸'],
 ['fyEnergy','量能虚线'],['fyLight','零轴黄灯'],['fyFib','斐波那契计数'],
 ['fadeFallingLines','下行时变浅'],
] as const;

// Older templates saved a master switch and omitted enabled items. Decode
// their effective visibility before editing any single checkbox.
export function macdDisplayOptions(p:Record<string,unknown>){
 const options:Record<string,boolean>={};
 for(const [key] of macdDisplayItems){
  const fallback=p.fengyun===true&&key!=='fadeFallingLines';
  options[key]=p.fengyun!==false&&(p[key]===undefined?fallback:p[key]===true);
 }
 return options;
}
export function macdEditableParams(p:Record<string,unknown>){
 if(!Object.hasOwn(p,'fengyun'))return p;
 const {fengyun:_,...rest}=p;
 return {...rest,...macdDisplayOptions(p)};
}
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

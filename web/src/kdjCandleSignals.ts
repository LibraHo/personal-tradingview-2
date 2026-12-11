type Value = number | null;

export const kdjSignalColors = {
  '低位金叉': '#ff00ff',
  '高位死叉': '#00ff00',
  '连续极值': '#ffff00',
};

export function kdjCrossHeight(ks:Value[],ds:Value[],i:number){
  const k=ks[i],d=ds[i],pk=ks[i-1],pd=ds[i-1];
  if(k==null||d==null||pk==null||pd==null)return null;
  const before=pk-pd,after=k-d;
  if(!((before<=0&&after>0)||(before>=0&&after<0)))return null;
  return {up:after>0,height:pd+(before/(before-after))*(d-pd)};
}

export function kdjCandleSignals(ks: Value[], ds: Value[]) {
  const values: Record<keyof typeof kdjSignalColors, Value[]> = {
    '低位金叉': [], '高位死叉': [], '连续极值': [],
  };
  let lowRun = 0, highRun = 0;
  for (let i = 0; i < ks.length; i++) {
    const k = ks[i], d = ds[i];
    lowRun = k != null && d != null && Math.max(k, d) <= 25 ? lowRun + 1 : 0;
    highRun = k != null && d != null && Math.min(k, d) >= 75 ? highRun + 1 : 0;
    const cross=kdjCrossHeight(ks,ds,i);
    const golden=cross?.up&&cross.height<=25,dead=cross&&!cross.up&&cross.height>=75;
    values['低位金叉'].push(golden ? 1 : null);
    values['高位死叉'].push(dead ? 1 : null);
    values['连续极值'].push(!golden && !dead && (lowRun >= 3 || highRun >= 3) ? 1 : null);
  }
  return values;
}

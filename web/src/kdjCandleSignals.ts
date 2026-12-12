import {indicatorEngine} from './indicatorMath';
import {kdjFlags} from './indicatorMarkRows';
type Value = number | null;

export const kdjSignalColors = {
  '低位金叉': '#ff00ff',
  '高位死叉': '#00ff00',
  '连续极值': '#ffff00',
};

export function kdjCrossHeight(ks:Value[],ds:Value[],i:number){
  const k=ks[i],d=ds[i],pk=ks[i-1],pd=ds[i-1];
  if(k==null||d==null||pk==null||pd==null)return null;
  const wasm = indicatorEngine();
  const pointer = wasm.kdj_cross(pk, pd, k, d);
  if (!pointer) return null;
  const [up, height] = new Float64Array(wasm.memory.buffer, pointer, 2);
  return {up: Boolean(up), height};
}

export function kdjCandleSignals(ks: Value[], ds: Value[]) {
  const flags = kdjFlags(ks.length, ks, ds, true);
  const signal = (bit: number) => Array.from(flags, mask => mask & bit ? 1 : null);
  return {'低位金叉': signal(1), '高位死叉': signal(2), '连续极值': signal(4)};
}

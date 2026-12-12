import {indicatorEngine} from './indicatorMath';

type Series = readonly (number | null)[];
type Lines = Record<string, Series>;

function masks(count: number, kind: number, width: number, fill: (buffer: Float64Array) => void,
               below = 25, above = 75, limits = 3) {
  const wasm = indicatorEngine();
  const start = wasm.mark_rows(count, width);
  fill(new Float64Array(wasm.memory.buffer, start, count * width));
  const result = wasm.mark_scan(kind, below, above, limits);
  return new Uint8Array(wasm.memory.buffer, result, count);
}

export function kdjFlags(count: number, k: Series, d: Series, candle: boolean,
                         below = 25, above = 75, limits = 3) {
  return masks(count, candle ? 1 : 0, 3, buffer => {
    for (let i = 0; i < count; i++) {
      buffer[3*i] = k[i] ?? NaN;
      buffer[3*i+1] = d[i] ?? NaN;
      buffer[3*i+2] = Number(k[i] != null && d[i] != null);
    }
  }, below, above, limits);
}

export function pulseFlags(count: number, lines: Lines, votes: readonly string[]) {
  return masks(count, 2, 9, buffer => {
    for (let i = 0; i < count; i++) {
      let complete = true;
      for (let j = 0; j < votes.length && complete; j++) {
        const vote = lines[votes[j]][i];
        complete = vote != null;
        buffer[9*i+j] = vote ?? NaN;
      }
      buffer[9*i+6] = lines.ENTRY?.[i] ?? NaN;
      buffer[9*i+7] = lines.EXIT?.[i] ?? NaN;
      buffer[9*i+8] = Number(complete);
    }
  });
}

export function buySellFlags(count: number, lines: Lines) {
  return masks(count, 3, 2, buffer => {
    for (let i = 0; i < count; i++) {
      buffer[2*i] = lines.BUY_SIGNAL[i] ?? NaN;
      buffer[2*i+1] = lines.SELL_SIGNAL[i] ?? NaN;
    }
  });
}

export function macdCrossFlags(count: number, hist: Series) {
  if (count < 2) return new Uint8Array(count);
  return masks(count, 4, 1, buffer => {
    for (let i = 0; i < count; i++) buffer[i] = hist[i] ?? NaN;
  });
}

import type {Bar} from './indicators';
import {indicatorEngine} from './indicatorMath';

const fields = ['open', 'high', 'low', 'close', 'volume'] as const;
let active: string | undefined;
let fieldMask = 0;

function formulaError() {
  const wasm = indicatorEngine();
  const message = new Uint8Array(wasm.memory.buffer, wasm.formula_error_ptr(), wasm.formula_error_len());
  return Error(new TextDecoder().decode(message));
}

function prepare(source: string) {
  if (active === source) return;
  if (source.length > 240) throw Error('公式最多 240 个字符');
  const wasm = indicatorEngine();
  // Match ECMAScript's UTF-16 length, uppercase mapping and whitespace classes.
  const text = new TextEncoder().encode(source.toUpperCase().replace(/\s/g, ' '));
  const pointer = wasm.formula_text(text.length);
  new Uint8Array(wasm.memory.buffer, pointer, text.length).set(text);
  fieldMask = wasm.formula_compile();
  active = undefined;
  if (fieldMask < 0) throw formulaError();
  active = source;
}

export function formula(source: string): (bars: Bar[]) => (number | null)[] {
  prepare(source);
  return bars => {
    if (!bars.length) return [];
    // Independently compiled formulas may be evaluated in any order.
    prepare(source);
    const wasm = indicatorEngine();
    const input = wasm.formula_bars(bars.length);
    const prices = new Float64Array(wasm.memory.buffer, input, bars.length * fields.length);
    fields.forEach((field, index) => {
      if (fieldMask & (1 << index)) {
        bars.forEach((bar, i) => { prices[i * fields.length + index] = Number(bar[field]); });
      }
    });
    const pointer = wasm.formula_run();
    if (wasm.formula_error_len()) throw formulaError();
    const values = new Float64Array(wasm.memory.buffer, pointer, bars.length * 2);
    return bars.map((_, i) => values[i * 2 + 1] ? values[i * 2] : null);
  };
}

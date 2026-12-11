import wasm from './wasm/indicators.wasm?url&inline';

type Series = (number | null)[];
interface Engine {
  memory: WebAssembly.Memory;
  reserve_points(count: number): number;
  calculate(operation: number, period: number): void;
}

let engine: Engine | undefined;

function calculate(values: Series, period: number, operation: number): Series {
  if (!values.length) return [];
  if (!engine) {
    const binary = atob(wasm.slice(wasm.indexOf(',') + 1));
    const bytes = Uint8Array.from(binary, char => char.charCodeAt(0));
    engine = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports as unknown as Engine;
  }
  const pointer = engine.reserve_points(values.length);
  const input = new Float64Array(engine.memory.buffer, pointer, values.length * 2);
  values.forEach((value, i) => {
    input[i * 2] = value === null ? 0 : value;
    input[i * 2 + 1] = Number(value !== null);
  });
  engine.calculate(operation, period);
  // Calculation can grow WASM memory, invalidating the input view.
  const output = new Float64Array(engine.memory.buffer, pointer, values.length * 2);
  return values.map((_, i) => output[i * 2 + 1] ? output[i * 2] : null);
}

export const ema = (values: Series, period: number) => calculate(values, period, 0);
export const rma = (values: Series, period: number) => calculate(values, period, 1);
export const sma = (values: Series, period: number) => calculate(values, period, 2);

export const nineTurn = (closes: Series) => calculate(closes, 0, 3);
export const aroon = (prices: Series, period: number, high: boolean) => calculate(prices, period, high ? 4 : 5);

import type {plotGeometry} from './plotGeometry';

type Kernel = ReturnType<typeof plotGeometry>;
type Host = Record<string,any>;
const development = {
  max:'_private__maxSize', entries:'_private__cache', metrics:'_internal_metrics',
  reset:'_internal_reset', get:'_private__getMetrics', mid:'_internal_yMidCorrection', destroy:'_internal_destroy',
};
const production: typeof development = {
  max:'zs', entries:'Ls', metrics:'Fs', reset:'Os', get:'Ns', mid:'Di', destroy:'m',
};
const attached = new WeakSet<Host>();

export function createTextCache(dev:boolean,capacity=50):Host {
  const f=dev?development:production;
  return {
    [f.max]:capacity,[f.entries]:new Map(),[f.reset](){},
    [dev?'_internal_measureText':'Ii'](ctx:CanvasRenderingContext2D,text:string,regex?:RegExp){
      return this[f.get](ctx,text,regex).width;
    },
  };
}

export function bindTextMeasurements(widget: Host, cache: Host, kernel: Kernel, dev: boolean) {
  if (attached.has(cache)) return;
  const f = dev ? development : production;
  const capacity = cache[f.max];
  const existing = cache[f.entries] as Map<string,Host>;
  if (!Number.isInteger(capacity) || capacity <= 0 || !(existing instanceof Map)) throw Error('Unsupported axis text cache');
  const id = kernel.metrics_create(capacity);
  const metrics = new Map<number,TextMetrics>();
  function key(value: string) {
    const ptr = kernel.metrics_key(value.length);
    const units = new Uint16Array(kernel.memory.buffer, ptr, value.length);
    for (let i = 0; i < units.length; i++) units[i] = value.charCodeAt(i);
  }
  for (const [label, item] of existing) {
    key(label);
    metrics.set(kernel.metrics_insert(id), item[f.metrics]);
  }
  cache[f.reset]();
  function get(ctx: CanvasRenderingContext2D, text: string, replacement?: RegExp) {
    const label = String(text).replace(replacement || /[2-9]/g, '0');
    key(label);
    const slot = kernel.metrics_lookup(id);
    if (slot > 0) return metrics.get(slot)!;
    if (slot < 0) metrics.delete(-slot);
    ctx.save();
    ctx.textBaseline = 'middle';
    const measured = ctx.measureText(label);
    ctx.restore();
    if (measured.width !== 0 || !text.length) {
      key(label); // User-provided contexts may reenter the cache during measurement.
      metrics.set(kernel.metrics_insert(id), measured);
    }
    return measured;
  }
  cache[f.get] = get;
  cache[f.reset] = () => { kernel.metrics_reset(id); metrics.clear(); };
  cache[f.mid] = (ctx: CanvasRenderingContext2D, text: string, replacement?: RegExp) => {
    const measured = get(ctx, text, replacement);
    return kernel.metrics_mid(measured.actualBoundingBoxAscent, measured.actualBoundingBoxDescent);
  };
  attached.add(cache);
  const destroy = widget[f.destroy];
  widget[f.destroy] = function(...args: unknown[]) {
    try { return destroy.apply(this, args); }
    finally {
      kernel.metrics_drop(id);
      metrics.clear();
      delete cache[f.get]; delete cache[f.mid]; delete cache[f.reset];
      attached.delete(cache);
    }
  };
}

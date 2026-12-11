import type { IChartApi, IPrimitivePaneRenderer, Logical, ISeriesApi, ISeriesPrimitive, SeriesMarker, Time } from 'lightweight-charts';
type Engine = {
    memory: WebAssembly.Memory;
    marker_create(): number;
    marker_release(id: number): void;
    marker_times(id: number, count: number): number;
    marker_visible(id: number, edge: number, first: boolean): number;
    marker_rows(id: number, count: number): number;
    marker_layout(id: number, spacing: number, font: number): void;
    marker_price(pos: number, inverted: boolean, close: number, high: number, low: number, explicit: number): number;
    marker_margin(spacing: number, side: boolean, middle: boolean): number;
    marker_glyph(shape: number, x: number, y: number, size: number, rx: number, ry: number): number;
    marker_hit(shape: number, x: number, y: number, size: number, left: number, labelY: number, width: number, font: number, px: number, py: number): boolean;
};
const positions = { inBar: 0, aboveBar: 1, belowBar: 2, atPriceMiddle: 3, atPriceTop: 4, atPriceBottom: 5 };
const shapes = { arrowUp: 0, arrowDown: 1, circle: 2, square: 3 };
type Marker = SeriesMarker<Time>;
type Indexed = {
    marker: Marker;
    index: number;
};
const runtimes = new WeakMap<WebAssembly.Module, Engine>();
function markerEngine(module: WebAssembly.Module) {
    let engine = runtimes.get(module);
    if (!engine) {
        engine = new WebAssembly.Instance(module, { canvas: { rect() { }, label() { } } }).exports as unknown as Engine;
        runtimes.set(module, engine);
    }
    return engine;
}
export function seriesMarkers(chart: IChartApi, module: WebAssembly.Module, series: ISeriesApi<any>, initial: Marker[]) {
    const engine = markerEngine(module);
    let layer: number | null = null;
    const scale = chart.timeScale();
    let markers = initial;
    let indexed: Indexed[] = [];
    let dirty = true;
    let first = 0, painted = 0, frame = 0;
    let sides = new Set(initial.map(marker => marker.position));
    let invalidate = () => { };
    function changed() { dirty = true; invalidate(); }
    function indexMarkers() {
        if (!dirty || layer === null)
            return;
        indexed = [];
        if (scale.getVisibleLogicalRange() === null)
            return;
        const firstBar = series.data()[0];
        if (!firstBar)
            return;
        const start = scale.timeToIndex(firstBar.time, true)!;
        indexed = markers.map(marker => {
            const index = scale.timeToIndex(marker.time, true)!;
            const bar = series.dataByIndex(index, index < start ? 1 : -1);
            if (!bar)
                throw Error('Value is null');
            if (positions[marker.position] >= 3 && marker.price === undefined)
                throw Error('Price is required for position ' + marker.position);
            return { marker, index: scale.timeToIndex(bar.time, false)! };
        });
        const ptr = engine.marker_times(layer, indexed.length);
        const times = new Float64Array(engine.memory.buffer, ptr, indexed.length);
        indexed.forEach((entry, i) => { times[i] = entry.index; });
        dirty = false;
    }
    const primitive: ISeriesPrimitive<Time> = {
        attached(param) {
            layer = engine.marker_create();
            invalidate = param.requestUpdate;
            series.subscribeDataChanged(changed);
            changed();
        },
        detached() {
            series.unsubscribeDataChanged(changed);
            invalidate = () => { };
            painted = 0;
            if (layer !== null)
                engine.marker_release(layer);
            layer = null;
        },
        autoscaleInfo() {
            if (!markers.length)
                return null;
            const spacing = scale.options().barSpacing, middle = sides.has('inBar');
            return { priceRange: null, margins: {
                above: engine.marker_margin(spacing, sides.has('aboveBar'), middle),
                below: engine.marker_margin(spacing, sides.has('belowBar'), middle)
            } };
        },
        paneViews: () => [view],
        hitTest(x, y) {
            if (!series.options().visible || !painted)
                return null;
            const layout = new Float64Array(engine.memory.buffer, frame, painted * 7);
            for (let i = 0; i < painted; i++) {
                const at = i * 7, marker = indexed[first + i].marker;
                if (engine.marker_hit(shapes[marker.shape], layout[at], layout[at + 1], layout[at + 2], layout[at + 3], layout[at + 4], layout[at + 5], layout[at + 6], x, y))
                    return { zOrder: 'normal', externalId: marker.id ?? '', itemType: 'marker' };
            }
            return null;
        }
    };
    const view = { renderer: () => series.options().visible ? renderer : null };
    const renderer: IPrimitivePaneRenderer = { draw(target) {
        painted = 0;
        indexMarkers();
        const range = scale.getVisibleLogicalRange();
        if (layer === null || !range || !indexed.length)
            return;
        const id = layer;
        first = engine.marker_visible(id, range.from, true);
        const count = engine.marker_visible(id, range.to, false) - first;
        if (!count)
            return;
        target.useBitmapCoordinateSpace(({ context: ctx, horizontalPixelRatio: rx, verticalPixelRatio: ry }) => {
            const { fontSize, fontFamily } = chart.options().layout;
            ctx.textBaseline = 'middle';
            ctx.font = fontSize + 'px ' + fontFamily;
            frame = engine.marker_rows(id, count);
            const layout = new Float64Array(engine.memory.buffer, frame, count * 7);
            const inverted = series.priceScale().options().invertScale;
            for (let i = 0; i < count; i++) {
                const { marker, index } = indexed[first + i], bar = series.dataByIndex(index);
                const pos = positions[marker.position], at = i * 7;
                const value = bar && 'value' in bar ? bar.value : NaN;
                const price = engine.marker_price(pos, inverted, bar && 'close' in bar ? bar.close : value, bar && 'high' in bar ? bar.high : value, bar && 'low' in bar ? bar.low : value, marker.price ?? NaN);
                layout[at] = index;
                layout[at + 1] = scale.logicalToCoordinate(index as Logical) ?? 0;
                layout[at + 2] = Number.isFinite(price) ? series.priceToCoordinate(price) ?? 0 : NaN;
                layout[at + 3] = pos;
                layout[at + 4] = Number.isFinite(marker.size) ? Math.max(0, marker.size!) : 1;
                layout[at + 5] = marker.text ? ctx.measureText(marker.text.replace(/[2-9]/g, '0')).width : -1;
            }
            engine.marker_layout(id, scale.options().barSpacing, fontSize);
            for (let i = 0; i < count; i++) {
                const { marker } = indexed[first + i], at = i * 7, size = layout[at + 2];
                ctx.fillStyle = marker.color;
                if (marker.text) {
                    ctx.save();
                    ctx.scale(rx, ry);
                    ctx.fillText(marker.text, layout[at + 3], layout[at + 4]);
                    ctx.restore();
                }
                if (!size)
                    continue;
                const shape = shapes[marker.shape], ptr = engine.marker_glyph(shape, layout[at], layout[at + 1], size, rx, ry);
                const g = new Float64Array(engine.memory.buffer, ptr, 14);
                if (shape === 3) {
                    ctx.fillRect(g[0], g[1], g[2], g[3]);
                    continue;
                }
                ctx.beginPath();
                if (shape === 2)
                    ctx.arc(g[0], g[1], g[2], 0, Math.PI * 2);
                else {
                    ctx.moveTo(g[0], g[1]);
                    for (let j = 2; j < 14; j += 2)
                        ctx.lineTo(g[j], g[j + 1]);
                }
                ctx.fill();
            }
            painted = count;
        });
    } };
    series.attachPrimitive(primitive);
    return {
        setMarkers(next: Marker[]) {
            markers = next;
            sides = new Set(next.map(marker => marker.position));
            changed();
        },
        detach() { series.detachPrimitive(primitive); }
    };
}

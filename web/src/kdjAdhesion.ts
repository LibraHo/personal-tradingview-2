import type {CanvasRenderingTarget2D} from 'fancy-canvas';
import type {ISeriesPrimitive, SeriesAttachedParameter, Time, UTCTimestamp} from 'lightweight-charts';

type Side = 'high' | 'low';
type Segment = {first: number; last: number; side: Side};
type Values = Record<string, (number | null)[]>;

export const adhesionDefaults = {spread: 6, bars: 3};

export function kdjAdhesion(values: Values, spread: number, bars: number) {
  const segments: Segment[] = [];
  let previous: Side | null = null;
  let run = 0;
  // The next candle confirms its predecessor, including across session boundaries.
  for (let i = 0; i + 1 < values.k.length; i++) {
    const k = values.k[i], d = values.d[i], j = values.j[i];
    let side: Side | null = null;
    if (k != null && d != null && j != null && Math.max(k, d, j) - Math.min(k, d, j) <= spread + 1e-12) {
      if (k >= 75 && d >= 75) side = 'high';
      else if (k <= 25 && d <= 25) side = 'low';
    }
    run = side === null ? 0 : side === previous ? run + 1 : 1;
    previous = side;
    if (!side || run < bars) continue;
    if (run === bars) segments.push({first: i, last: i, side});
    else segments[segments.length - 1].last = i;
  }
  return segments;
}

export function adhesionBackground(segments: Segment[], bars: {time: number}[]): ISeriesPrimitive<Time> {
  let host: SeriesAttachedParameter<Time> | null = null;
  const view = {
    zOrder: () => 'bottom' as const,
    renderer: () => ({
      draw(target: CanvasRenderingTarget2D) {
        if (!host) return;
        const scale = host.chart.timeScale();
        const half = scale.options().barSpacing / 2;
        target.useMediaCoordinateSpace(({context, mediaSize}) => {
          context.save();
          for (const segment of segments) {
            const start = scale.timeToCoordinate(bars[segment.first].time as UTCTimestamp);
            const end = scale.timeToCoordinate(bars[segment.last].time as UTCTimestamp);
            if (start === null || end === null) continue;
            const left = Math.max(0, start - half), right = Math.min(mediaSize.width, end + half);
            if (right <= left) continue;
            context.fillStyle = segment.side === 'high' ? 'rgba(215, 146, 49, 0.16)' : 'rgba(71, 154, 227, 0.16)';
            context.fillRect(left, 0, right - left, mediaSize.height);
          }
          context.restore();
        });
      }
    }),
  };
  return {attached(p) {host = p; p.requestUpdate()}, detached() {host = null}, paneViews: () => [view]};
}

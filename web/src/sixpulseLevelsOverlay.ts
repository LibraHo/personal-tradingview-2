import type {ISeriesPrimitive, Time, SeriesAttachedParameter, UTCTimestamp} from 'lightweight-charts';
import type {Bar} from './indicators';
import {advancedParams} from './advancedCatalog';
import {selectedColor} from './histogramColors';
import {sixPulsePriceLevels} from './sixpulseLevels';
import {indicatorEngine} from './indicatorMath';

type OverlayEngine = ReturnType<typeof indicatorEngine> & {
  six_label_rows(count: number): number;
  six_label_layout(height: number): number;
  six_label_offsets(x: number, width: number, barSpacing: number): void;
};
const stride = 8; // index, y, labelY, textWidth, tickStart, tickEnd, textX, anchor

export function sixPulseLevelsOverlay(bars: Bar[], input: Record<string, unknown>, tick: number,
  colors?: Record<string, string>): ISeriesPrimitive<Time> {
  let attached: SeriesAttachedParameter<Time> | null = null;
  const params = advancedParams('SIXPULSE_SIGNAL', input)!;
  const levels = sixPulsePriceLevels(bars, params, tick);
  const current = bars[bars.length - 1];
  const digits = Math.max(2, Math.round(-Math.log10(tick)));
  const view = {zOrder: () => 'top' as const, renderer: () => ({draw: (target: any) => {
    if (!attached || !current || !levels.length) return;
    const {chart, series} = attached;
    const x = chart.timeScale().timeToCoordinate(current.time as UTCTimestamp);
    if (x === null) return;
    target.useMediaCoordinateSpace(({context: ctx, mediaSize}: {
      context: CanvasRenderingContext2D; mediaSize: {width: number; height: number};
    }) => {
      const {width, height} = mediaSize;
      if (x < 0 || x > width) return;
      const wasm = indicatorEngine() as OverlayEngine;
      const ptr = wasm.six_label_rows(levels.length);
      const input = new Float64Array(wasm.memory.buffer, ptr, levels.length * stride);
      for (let i = 0; i < levels.length; i++) {
        input[i * stride + 1] = series.priceToCoordinate(levels[i].price) ?? -Infinity;
      }
      const count = wasm.six_label_layout(height);
      if (!count) return;
      const rows = new Float64Array(wasm.memory.buffer, ptr, count * stride);
      const background = chart.options().layout.background;
      const backgroundColor = 'color' in background ? background.color : background.topColor;
      ctx.save();
      ctx.beginPath(); ctx.rect(0, 0, width, height); ctx.clip();
      ctx.setLineDash([]);
      const labels = Array.from({length: count}, (_, i) => {
        const level = levels[rows[i * stride]];
        const emphasized = level.emphasis.length > 0;
        const color = selectedColor(colors, level.red ? 'entry' : 'exit', level.red ? '#ef5350' : '#26a69a');
        const text = `${level.names.join('/')} ${level.red ? '红' : '绿'} ${level.price.toFixed(digits)}${emphasized ? ' · ' + level.emphasis.join('/') : ''}`.trim();
        const font = `${emphasized ? '600' : '400'} 11px system-ui`;
        ctx.font = font;
        rows[i * stride + 3] = ctx.measureText(text).width;
        return {font, emphasized, color, text};
      });
      wasm.six_label_offsets(x, width, chart.timeScale().options().barSpacing);
      for (let i = 0; i < count; i++) {
        const {font, emphasized, color, text} = labels[i];
        const at = i * stride;
        const y = rows[at + 1], labelY = rows[at + 2], textWidth = rows[at + 3];
        const tickStart = rows[at + 4], tickEnd = rows[at + 5], textX = rows[at + 6], anchor = rows[at + 7];
        ctx.font = font;
        // The tick stays at the actual price. Only the label moves to avoid collisions.
        ctx.lineWidth = emphasized ? 2.5 : 1;
        ctx.strokeStyle = color;
        ctx.beginPath(); ctx.moveTo(tickStart, y); ctx.lineTo(tickEnd, y); ctx.stroke();
        ctx.lineWidth = .7; ctx.globalAlpha = .65;
        ctx.beginPath(); ctx.moveTo(tickEnd, y); ctx.lineTo(anchor, labelY); ctx.stroke();
        ctx.globalAlpha = .92; ctx.fillStyle = backgroundColor;
        ctx.fillRect(textX - 2, labelY - 7, textWidth + 4, 14);
        ctx.globalAlpha = 1; ctx.fillStyle = color;
        ctx.textAlign = 'left'; ctx.textBaseline = 'middle';
        ctx.fillText(text, textX, labelY);
      }
      ctx.restore();
    });
  }})};
  return {attached: value => {attached = value; value.requestUpdate();}, detached: () => {attached = null;}, paneViews: () => [view]};
}

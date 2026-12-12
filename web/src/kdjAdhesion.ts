import {indicatorEngine} from './indicatorMath';
import type {CanvasRenderingTarget2D} from 'fancy-canvas';
import type {ISeriesPrimitive, SeriesAttachedParameter, Time, UTCTimestamp} from 'lightweight-charts';

type Side = 'high' | 'low';
type Segment = {first: number; last: number; side: Side};
type Values = Record<string, (number | null)[]>;

export const adhesionDefaults = {spread: 6, bars: 3};

export function kdjAdhesion(values: Values, spread: number, bars: number) {
  const engine=indicatorEngine(),length=values.k.length,ptr=engine.kdj_adhesion_input(length);
  const input=new Float64Array(engine.memory.buffer,ptr,length*3);
  for(let i=0;i+1<length;i++){
    input[3*i]=values.k[i]??NaN;
    input[3*i+1]=values.d[i]??NaN;
    input[3*i+2]=values.j[i]??NaN;
  }
  const count=engine.kdj_adhesion_scan(spread,bars);
  if(count<0)throw TypeError("Cannot set properties of undefined (setting 'last')");
  const data=new Uint32Array(engine.memory.buffer,engine.kdj_adhesion_spans(),count*3);
  const segments:Segment[]=[];
  for(let i=0;i<count;i++)segments.push({first:data[i*3],last:data[i*3+1],side:data[i*3+2]===1?'high':'low'});
  return segments;
}

export function adhesionBackground(segments: Segment[], bars: {time: number}[], geometry: {memory:WebAssembly.Memory;kdj_band_edges(a:number,b:number,half:number,width:number):number}): ISeriesPrimitive<Time> {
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
            const ptr=geometry.kdj_band_edges(start,end,half,mediaSize.width);
            if(!ptr)continue;
            const [left,width]=new Float64Array(geometry.memory.buffer,ptr,2);
            context.fillStyle = segment.side === 'high' ? 'rgba(215, 146, 49, 0.16)' : 'rgba(71, 154, 227, 0.16)';
            context.fillRect(left, 0, width, mediaSize.height);
          }
          context.restore();
        });
      }
    }),
  };
  return {attached(p) {host = p; p.requestUpdate()}, detached() {host = null}, paneViews: () => [view]};
}

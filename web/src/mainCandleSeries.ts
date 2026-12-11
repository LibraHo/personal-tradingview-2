import {
  CandlestickSeries, customSeriesDefaultOptions, type CandlestickData, type CandlestickStyleOptions,
  type CustomSeriesOptions, type IChartApi, type ICustomSeriesPaneView, type ICustomSeriesPaneRenderer,
  type PaneRendererCustomData, type Time, type WhitespaceData,
} from 'lightweight-charts';

type Options = CustomSeriesOptions & CandlestickStyleOptions;
type Input = CandlestickData<Time>;
type Engine = {
  bar_x(width:number,spacing:number,right:number,index:number):number;
  begin_candles(spacing:number, ratio:number):void;
  projected_candle(x:number,open:number,high:number,low:number,close:number,
    verticalRatio:number,wicks:boolean,borders:boolean):void;
};

/** Lightweight Charts still hosts the axes, attached primitives and chart panes.
 * The custom series receives its public projected coordinates for the visible bars. */
export function addMainCandles(chart:IChartApi, module:WebAssembly.Module, appearance:Partial<Options>, pane=0) {
  let data:PaneRendererCustomData<Time,Input>;
  let options:Options;
  let ctx:CanvasRenderingContext2D|undefined;
  let wick='', border='', body='';
  const instance = new WebAssembly.Instance(module,{canvas:{
    rect(kind:number,x:number,y:number,width:number,height:number) {
      if (!ctx) return;
      ctx.fillStyle = kind===0 ? wick : kind===1 ? border : body;
      ctx.fillRect(x,y,width,height);
    },
    label() {},
  }});
  const engine = instance.exports as unknown as Engine;
  const renderer:ICustomSeriesPaneRenderer = {
    draw(target,priceToY) {
      const range = data.visibleRange;
      const scale=chart.timeScale(), logical=scale.getVisibleLogicalRange();
      if (!range || !logical) return;
      const width=scale.width();
      target.useBitmapCoordinateSpace(({context,horizontalPixelRatio,verticalPixelRatio})=>{
        ctx=context;
        try {
          engine.begin_candles(data.barSpacing*data.conflationFactor,horizontalPixelRatio);
          for (let i=range.from;i<range.to;i++) {
            const {time:index,barColor,originalData:bar}=data.bars[i];
            const x=engine.bar_x(width,data.barSpacing,logical.to,index);
            const open=priceToY(bar.open),high=priceToY(bar.high),low=priceToY(bar.low),close=priceToY(bar.close);
            if (open===null || high===null || low===null || close===null) continue;
            const up=bar.close>=bar.open;
            wick=bar.wickColor ?? (up?options.wickUpColor:options.wickDownColor);
            border=bar.borderColor ?? (up?options.borderUpColor:options.borderDownColor);
            body=barColor || (up?options.upColor:options.downColor);
            engine.projected_candle(x,open,high,low,close,verticalPixelRatio,options.wickVisible,options.borderVisible);
          }
        } finally {ctx=undefined}
      });
    },
  };
  const view:ICustomSeriesPaneView<Time,Input,Options> = {
    defaultOptions:()=>({...customSeriesDefaultOptions,...CandlestickSeries.defaultOptions,color:''}),
    priceValueBuilder:bar=>[bar.high,bar.low,bar.close],
    isWhitespace:(bar):bar is WhitespaceData<Time>=>!('open' in bar),
    update(next,style){ data=next;options=style },
    renderer:()=>renderer,
  };
  return chart.addCustomSeries(view,appearance,pane);
}

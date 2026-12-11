import {registerMagnetSource} from './crosshairMagnet';
import {
  CandlestickSeries, customSeriesDefaultOptions, type CandlestickData, type CandlestickStyleOptions,
  type CustomSeriesOptions, type IChartApi, type ICustomSeriesPaneView, type ICustomSeriesPaneRenderer,
  type PaneRendererCustomData, type Time, type WhitespaceData,
} from 'lightweight-charts';

type Options = CustomSeriesOptions & CandlestickStyleOptions;
type Input = CandlestickData<Time>;
type Engine = {
  candle_axis(mode:number,base:number,min:number,max:number,inner:number,bottom:number,height:number,inverted:boolean,digits:number,offset:number):number;
  linear_prices(from:number,to:number,fromY:number,toY:number):number;
  log_prices(from:number,to:number,fromY:number,toY:number,zeroY:number,oneY:number,hundredY:number):number;
  host_prices():void;
  bar_x(width:number,spacing:number,right:number,index:number):number;
  begin_candles(spacing:number, ratio:number):void;
  projected_candle(x:number,open:number,high:number,low:number,close:number,
    verticalRatio:number,wicks:boolean,borders:boolean,wickOnly:boolean):void;
};

/** Relative and indexed modes are affine in raw price for each series.
 * Sample two visible prices so the pane's current base value, including a
 * negative base or a sparse overlay's own base, is already accounted for. */
export function configurePriceProjection(engine:Pick<Engine,'linear_prices'|'log_prices'|'host_prices'>,
  mode:number,from:number,to:number,priceToY:(price:number)=>number|null) {
  if (from<to) {
    const low=priceToY(from),high=priceToY(to);
    if(low!==null && high!==null) {
      if(mode===0 || mode===2 || mode===3)return Boolean(engine.linear_prices(from,to,low,high));
      if(mode!==1){engine.host_prices();return false}
      const zero=priceToY(0),one=priceToY(1),hundred=priceToY(100);
      if(zero!==null && one!==null && hundred!==null)
        return Boolean(engine.log_prices(from,to,low,high,zero,one,hundred));
    }
  }
  engine.host_prices();
  return false;
}

const development={
 series:'_internal__series',scale:'_internal_priceScale',range:'_internal_priceRange',
 min:'_internal_minValue',max:'_internal_maxValue',inner:'_internal_internalHeight',
 bottom:'_private__bottomMarginPx',height:'_internal_height',invert:'_internal_isInverted',
 log:'_private__logFormula',digits:'_internal_logicalOffset',offset:'_internal_coordOffset',
 first:'_internal_firstValue',value:'_internal_value',
};
const production:typeof development={
 series:'ae',scale:'Ft',range:'ar',min:'Je',max:'Qe',inner:'jo',bottom:'Yo',height:'$t',
 invert:'Fo',log:'ko',digits:'Ol',offset:'Nl',first:'Lt',value:'Wt',
};

export function configureCandleAxis(engine:Pick<Engine,'candle_axis'>,series:object,mode:number) {
 const f=development.series in series?development:production;
 type Host=Record<string,unknown>;
 const source=(series as Host)[f.series] as Record<string,()=>Host|null>;
 const scale=source[f.scale]()!;
 const range=(scale[f.range] as ()=>Record<string,()=>number>|null).call(scale);
 const base=source[f.first]();
 if(!base||!range)return false;
 const log=scale[f.log] as Record<string,number>;
 const read=(key:string)=>(scale[key] as ()=>number).call(scale);
 return Boolean(engine.candle_axis(mode,Number(base[f.value]),range[f.min](),range[f.max](),read(f.inner),
   read(f.bottom),read(f.height),Boolean(read(f.invert)),log[f.digits],log[f.offset]));
}

/** The host supplies the active pane's range. Rust projects and paints its OHLC bars. */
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
      const width=chart.paneSize().width;
      target.useBitmapCoordinateSpace(({context,horizontalPixelRatio,verticalPixelRatio})=>{
        ctx=context;
        try {
          engine.begin_candles(data.barSpacing*data.conflationFactor,horizontalPixelRatio);
          const prices=series.priceScale();
          const mode=prices.options().mode;
          const native=configureCandleAxis(engine,series,mode);
          if(!native)engine.host_prices();
          const drawBars=(wicks:boolean,wickOnly:boolean)=>{
            for (let i=range.from;i<range.to;i++) {
              const {time:index,barColor,originalData:bar}=data.bars[i];
              const x=engine.bar_x(width,data.barSpacing,logical.to,index);
              const open=native?bar.open:priceToY(bar.open), high=native?bar.high:priceToY(bar.high);
              const low=native?bar.low:priceToY(bar.low), close=native?bar.close:priceToY(bar.close);
              if (open===null || high===null || low===null || close===null) continue;
              const up=bar.close>=bar.open;
              wick=bar.wickColor ?? (up?options.wickUpColor:options.wickDownColor);
              border=bar.borderColor ?? (up?options.borderUpColor:options.borderDownColor);
              body=barColor || (up?options.upColor:options.downColor);
              engine.projected_candle(x,open,high,low,close,verticalPixelRatio,wicks,options.borderVisible,wickOnly);
            }
          };
          // At subpixel spacing two adjacent candles can cover the same pixel.
          // Paint all wicks first, preserving the host's layer order.
          const overlap=options.wickVisible && data.barSpacing*data.conflationFactor*horizontalPixelRatio<Math.floor(horizontalPixelRatio);
          if(overlap)drawBars(true,true);
          drawBars(options.wickVisible&&!overlap,false);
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
  const series=chart.addCustomSeries(view,appearance,pane);
  return registerMagnetSource(series,'candles');
}

import {marketView} from './seriesPane';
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
  memory: WebAssembly.Memory;
  candle_rows(count:number):number;
  candle_frame(width:number,spacing:number,factor:number,right:number,horizontal:number,vertical:number,wicks:boolean,borders:boolean):void;
  candle_rects(layer:number):number;
  candle_rect_count(layer:number):number;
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
  const instance = new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}});
  const engine = instance.exports as unknown as Engine;
  const renderer:ICustomSeriesPaneRenderer = {
    draw(target,priceToY) {
      const range = data.visibleRange;
      const scale=chart.timeScale(), logical=scale.getVisibleLogicalRange();
      if (!range || !logical) return;
      const width=chart.paneSize().width;
      target.useBitmapCoordinateSpace(({context,horizontalPixelRatio,verticalPixelRatio})=>{
        const mode=series.priceScale().options().mode;
        const native=configureCandleAxis(engine,series,mode);
        if(!native)engine.host_prices();
        const count=range.to-range.from, ptr=engine.candle_rows(count);
        const inputs=new Float64Array(engine.memory.buffer,ptr,count*7);
        for(let i=0;i<count;i++){
          const {time,originalData:b}=data.bars[range.from+i];
          const at=i*7;
          inputs[at]=time;
          inputs[at+1]=inputs[at+5]=b.open;
          inputs[at+2]=b.high;inputs[at+3]=b.low;
          inputs[at+4]=inputs[at+6]=b.close;
          if(!native){
            for(let k=1;k<=4;k++){
              const y=priceToY(inputs[at+k]);
              if(y===null){inputs[at]=NaN;break}
              inputs[at+k]=y;
            }
          }
        }
        engine.candle_frame(width,data.barSpacing,data.conflationFactor,logical.to,
          horizontalPixelRatio,verticalPixelRatio,options.wickVisible,options.borderVisible);
        const defaults=[options.wickUpColor,options.wickDownColor,options.borderUpColor,
          options.borderDownColor,options.upColor,options.downColor];
        for(let layer=0;layer<3;layer++){
          const commands=new Float64Array(engine.memory.buffer,engine.candle_rects(layer),engine.candle_rect_count(layer)*6);
          for(let at=0;at<commands.length;at+=6){
            const {originalData:bar,barColor}=data.bars[range.from+commands[at]];
            const slot=commands[at+1];
            context.fillStyle=layer===0?bar.wickColor??defaults[slot]:
              layer===1?bar.borderColor??defaults[slot]:barColor||defaults[slot];
            context.fillRect(commands[at+2],commands[at+3],commands[at+4],commands[at+5]);
          }
        }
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
  const series=chart.addCustomSeries(marketView(view,'candle'),appearance,pane);
  return registerMagnetSource(series,'candles');
}

import {CalendarDays} from 'lucide-react';
import {useContext} from 'react';
import NewsEvents from './NewsEvents';
import MarketNews,{NewsFocus,type FocusStory} from './MarketNews';
import MonitorInbox from './MonitorInbox';
import {PaneGrip} from './PaneGrip';
import {ArrowUp,ArrowDown,GripVertical,PenLine,PanelsTopLeft,ClipboardList,Radio,Bell} from 'lucide-react';
import {movePane} from './movePane';
import {recoverWorkspace,mergeDrawingMarkets,mergeImportedGroups,transition,radarScope,panelView,type Page} from './workspaceNavigation';
import {readTemplates,templateUpdate,putTemplates,type Templates} from './workspaceTemplates';
import {pointerKernel,zoneStyle,drawingEdits,drawingAction,canFinishPattern,copyDrawingRow,pasteDrawingRow,type DrawingClipboard,type DrawingSnapshot} from './drawingEdits';
import {chartFocus,gridLayout,patchChart,symbolMarket,chartTarget,tradingEntry,type Tile} from './workspaceTiles';
import {catalog,periodLabel,isLongPeriod,pinnedPeriods,toggleChartSlot,togglePeriodScope,routeIndicators,
 languageExample,newPythonInput,prepareCustom,type Period} from './indicatorControls';
import {lookupNames,subscribeQuotes,quoteSymbols,quoteRequests,searchStockNames} from './workspaceQuotes';
import {workspaceView as projectWorkspace,workspaceEntry,createWorkspaceSync,marketDisplay,analysisMode,drawingSelection} from './workspaceModel';
import WatchQuotes from './WatchQuotes';
import type {StockQuote} from './watchQuoteRows';
import {watchlistAction,watchSymbol,watchGroupName,restoreWatchlist} from './watchlistModel';
import {addMainCandles} from './mainCandleSeries';
import {loadEngine} from './rustCandleChart';
import MainMarkSettings from './MainMarkSettings';
import {timing,DAILY} from './enhancedMacd';
import {macdPanes,independentLayer,secondLayer,secondLineStyle,sizeStrips} from './macdExtension';
import type {ComparisonCaption} from './macdLanes';
import {fengyun,fengyunMarks} from './fengyun';
import {macdDisplayOptions,macdSearchTerms} from './macdVisibility';
import {macdLayers,adhesionSignals,mainMarks,markDefinitions} from './mainMarks';
import CapitalReadout from './CapitalReadout';
import IndicatorReadout,{type PaneReadout} from './IndicatorReadout';
import {createCapitalPane,mountPaneReadout,type CapitalPaneHost,type CapitalPaneController} from './capitalPane';
import {useCapitalIndicators} from './useCapitalIndicators';
import {capitalDefaults,isCapitalIndicator} from './capitalFlow';
import {nineTurnLabels} from './nineTurn';
import {chartSignalMarkers} from './chartSignalMarkers';
import {patternNames,isPattern,anchorHint,patternSegments,type Pattern} from './patternTools';
import './indicator-library.css';
import {drawTdx,resonanceColors} from './tdxChart';
import {tdxCatalog,tdxAvailable} from './tdxIndicators';
import ApiManagement from './ApiManagement';
import ScannerPanel from './ScannerPanel';
import MarketRadar, {type RadarItem} from './MarketRadar';
import IndicatorPicker from './IndicatorPicker';
import {appendIndicator,distinctIndicators} from './indicatorCollection';
import {msigm8Overlay} from './msigm8Overlay';
import {advancedCatalog} from './advancedCatalog';
import QuickIndicators from './QuickIndicators';
import {openingRangeLines,type OpeningRangeData} from './OpeningRange';
import{lazy,Suspense,useEffect,useMemo,useRef,useState,useSyncExternalStore}from'react';
import {getMacdLayers,listenMacdLayers,toggleMacdLayers} from './macdLayoutPreference';
import{createRoot}from'react-dom/client';
import{createPortal}from'react-dom';
import{trendExtension,drawingTimeCoordinate}from'./TrendExtensions';
import{drawingTimeAtX,moveTrendEndpoint,hitTestTrendEndpoint,type TimeSample}from'./trendGeometry';
import type{PointerEvent as ReactPointerEvent}from'react';
import {BarConnectionError,readBarSnapshot} from './readBarSnapshot';
import {createChartFeed,mergeBars,sessionBars,chartPlan,openingUpdate,alignFormula} from './chartFeed';
import{marketDateWindow}from'./historyTools';
import{type SeriesMarker,type TickMarkType,type IChartApi,type ISeriesApi,type MouseEventParams,type Time,type UTCTimestamp}from'lightweight-charts';
import './analysis-tool.css';
const CrosshairMode={Normal:0} as const;
const dayTick:TickMarkType=2;
import{Activity,BookOpen,Sparkles,Plus,Settings2,Trash2,Save,Square,Columns2,LayoutGrid,Star,Server,Wifi,WifiOff,RotateCw}from'lucide-react';
import {inputIssue} from './indicatorInputs';
import{type Bar,type Indicator,compute,indicatorPane,indicatorPolicy}from'./indicators';
import{formula}from'./formula';
import './style.css';
import './workspace-navigation.css';
import {ThemeProvider,ThemeToggle,useTheme} from './Theme';
import TradeTerminal from './TradeTerminal';
import {requiresLogin} from './settingsNavigation';
import {secureSettings,secureChart,setChartCsrf,tradingOrigin,missingGateway,gatewayNotice} from './secureChart';
import MarketFlowPanel from './MarketFlowPanel';
import {readFillDay,type FillChartTarget} from './fillChartHistory';
import DepthPanel,{type DepthLevel} from './DepthPanel';
import CachePanel from './CachePanel';
import StockSearch from './StockSearch';
import {createMarketChart} from './timeAxis';
import {linkedCharts} from './chartLinks';
import {addIndicatorPlot,addPackedPlot} from './indicatorPlot';
import {barCloseTime,hourlyEfficiency} from './directedEfficiency';
import {bindCandleReadout,bindViewportDrag,bindViewportPinch,bindViewportWheel,createViewport,indexAtX,timeAtX,resetChartViewport,resetPriceScales} from './chartViewport';
import SettingsPanel,{type SettingsTab} from './SettingsPanel';
import AgentSettings from './AgentSettings';
import NotificationSettings from './NotificationSettings';
import OpenDPanel from './OpenDPanel';
import ChipSummary from './ChipSummary';
import CandleSettings from './CandleSettings';
import {defaultCandleAppearance,normalizeCandleAppearance,candleStyle,type CandleAppearance} from './candleAppearance';
import type {CSSProperties} from 'react';
import {sixPulsePanel} from './sixpulsePanel';
import {sixPulseLevelsOverlay} from './sixpulseLevelsOverlay';
import IndicatorParameters,{indicatorLabels,indicatorDefaults} from './IndicatorParameters';
import {visibleExtremeLabels} from './VisibleExtremes';
import {adhesionBackground,adhesionDefaults,kdjAdhesion} from './kdjAdhesion';
import {createSessionBackground} from './SessionBackground';
import {useVolumeForecast} from './volumeForecast';
import {seriesPlan,plotSettings,plotRows,candleRows,volumeRows,selectedColor,indicatorDefaultColor} from './histogramColors';
import IndicatorAppearance from './IndicatorAppearance';
import DrawingsPanel from './DrawingsPanel';
import {channelOffset,drawingName,zoneNames,noteId,textNote,zoneKind,type ZoneKind} from './drawingNames';
import ChartMenu from './ChartMenu';
import './drawing-dialog.css';
import './chart-toolbar.css';
import {measureLine} from './MeasureLine';
import {useChartTimeGrid} from './useChartTimeGrid';
import {measureNames,type MeasureDrawing,type MeasureAxis,fibPrices,drawingStyle,normalizeDrawingRecords,drawingsForPeriod,updateDrawingRecords,newDrawingId,hitTestDrawing,type FibDrawing,type HorizontalDrawing,type TrendDrawing,type DrawingSelection} from './drawingTools';
import {useBackgroundReport,type OpenReport} from './useBackgroundReport';
import type {AnalysisChart} from './MarketAnalysis';
import {changeGroup,clearSymbolDrawings,folderId,groupView,stampBatch,syncGroups,type Folder,type GroupProps} from './drawingGroups';
import type {AnalysisDrawingBatch} from './AnalysisDrawings';
import {flushSync} from 'react-dom';
import './controls.css';
import './watchlist-quotes.css';
import './settings-layout.css';
import './indicator-manager.css';
import './marketAccess.css';
import {defaultLinks,LinkOptions,Issue,type ChartLinks} from './WorkspaceControls';
import './workspace-design.css';
const AllReports=lazy(()=>import('./MarketAnalysis').then(m=>({default:m.AllReports})));
const MarketAnalysis=lazy(()=>import('./MarketAnalysis'));
const StrategyPanel=lazy(()=>import('./StrategyPanel'));
const TradeDesk=lazy(()=>import('./TradeDesk'));
const PaperDesk=lazy(()=>import('./PaperDesk'));
const ignorePaperAction=()=>{};
const DailyReview=lazy(()=>import('./DailyReview'));
const LineWatchDialog=lazy(()=>import('./LineWatchDialog'));
const RiskMeasure=lazy(()=>import('./RiskMeasure'));
const StockWatchDialog=lazy(()=>import('./StockWatchDialog'));
const ChartPlanDialog=lazy(()=>import('./ChartPlanDialog'));
type Mode='all'|'extended'|'regular';
const fillHistoryFor=(tile:Tile)=>tile.fillHistory?.symbol===tile.symbol?tile.fillHistory:undefined;
const percent=(value:number|null)=>value===null?'—':`${value>0?'+':''}${value.toFixed(2)}%`;
const priceText=(value:number|null,market:'US'|'CN',digits=2)=>value===null?'—':`${market==='US'?'$':'¥'}${value.toFixed(digits)}`;


type TrendPoint={time:number;price:number};
const {periods,slots:chartSlots}=catalog;

function PeriodSwitcher({current,onSelect}:{current:Period;onSelect:(period:Period)=>void}){
 const [pinned,setPinned]=useState<Period[]>(()=>{
  try{
   const saved=JSON.parse(localStorage.getItem('chart-pinned-periods')??'null');
   return pinnedPeriods(saved);
  }catch{}
  return pinnedPeriods(null);
 });
 const togglePin=(period:Period)=>{
  const next=pinnedPeriods(pinned,period);
  setPinned(next);
  try{localStorage.setItem('chart-pinned-periods',JSON.stringify(next))}catch{}
 };
 return <div className="toolbar-section period-switch" role="group" aria-label="K 线周期">
  {pinned.map(p=><button type="button" key={p} aria-pressed={current===p} className={current===p?'on':''} onClick={()=>onSelect(p)}>{periodLabel(p)}</button>)}
  <ChartMenu label={pinned.includes(current)?'更多周期':`更多周期 · ${periodLabel(current)}`} active={!pinned.includes(current)}>
   <div className="period-menu-heading"><span>切换周期</span><span>常驻</span></div>
   {periods.map(p=><div className="period-menu-row" key={p}>
    <button type="button" aria-pressed={current===p} onClick={()=>onSelect(p)}>{periodLabel(p)}</button>
    <label title={`常驻 ${periodLabel(p)}`}><input type="checkbox" aria-label={`常驻 ${periodLabel(p)}`} checked={pinned.includes(p)} onChange={()=>togglePin(p)}/></label>
   </div>)}
  </ChartMenu>
 </div>;
}

import {executionDots,ExecutionDetails,type ExecutionSelection} from './ExecutionDots';
import {editableParameters} from './indicatorParameterModel';
import {earlierChan,prepareChan,readChan} from './chanCache';
import {chanCaption,chanRequest,chanMode} from './chanView';
import ChanPointDialog from './ChanPointDialog';
import PenMeasure,{penBands,type PenPicker} from './PenMeasure';
import {chanOverlay,chanComparison,type ChanPoint} from './chanOverlay';
import {analysisPath as chanPath} from './marketAnalysisClient';
import {chartMarks,dayDividers,quoteDigits,useExecutions,useMark} from './ChartMarks';
import {gapOverlay} from './priceGaps';
const names=['CHANLUN','PRICE_GAP','DER',...catalog.names,...Object.keys(advancedCatalog)];

function IndicatorScope({indicator,onChange}:{indicator:Indicator;onChange:(patch:Partial<Indicator>)=>void}){
  const charts=Array.isArray(indicator.charts)?indicator.charts:chartSlots;
  const selectedPeriods=Array.isArray(indicator.periods)?indicator.periods:periods;
  const fixedPeriod=tdxCatalog[indicator.name]?.period;
  const toggleChart=(index:number)=>onChange({charts:toggleChartSlot(charts,index)});
  const togglePeriod=(period:Period)=>onChange({periods:togglePeriodScope(selectedPeriods,period)});
  return <div className="indicator-scope">
    <div className="scope-line"><span>适用图</span><div className="scope-chips"><button type="button" className={charts.length===chartSlots.length?'chosen':''} onClick={()=>onChange({charts:[...chartSlots]})}>全部</button>{chartSlots.map(i=><button type="button" key={i} aria-label={`${indicator.title||indicator.name} 图 ${i+1}`} aria-pressed={charts.includes(i)} className={charts.includes(i)?'chosen':''} onClick={()=>toggleChart(i)}>图 {i+1}</button>)}</div></div>
    <div className="scope-line"><span>周期</span>{fixedPeriod?<strong>{periodLabel(fixedPeriod)}</strong>:<div className="scope-chips"><button type="button" className={selectedPeriods.length===periods.length?'chosen':''} onClick={()=>onChange({periods:[...periods]})}>全部</button>{periods.map(period=><button type="button" key={period} aria-label={`${indicator.title||indicator.name} ${period}`} aria-pressed={selectedPeriods.includes(period)} className={selectedPeriods.includes(period)?'chosen':''} onClick={()=>togglePeriod(period)}>{periodLabel(period)}</button>)}</div>}</div>
  </div>;
}

type PaneOrder={ids:string[];move:(from:string,to:string)=>void};
function IndicatorSettings({indicator,onPatch,onDelete,period,order}:{indicator:Indicator;order?:PaneOrder;period?:string;onPatch:(patch:Partial<Indicator>)=>void;onDelete:()=>void}){
  const [newInputName,setNewInputName]=useState(''),[validationError,setValidationError]=useState('');
  const [expanded,setExpanded]=useState(false);
  const displayName=indicator.title||indicatorLabels[indicator.name]||indicator.name;
  let settings:any={code:'',inputs:{}};
  if(indicator.name==='PYTHON')try{settings=JSON.parse(indicator.params)}catch{}
  const pythonCode=String(settings.code||''),pythonInputs:Record<string,number>=settings.inputs&&typeof settings.inputs==='object'?settings.inputs:{};
  const patchPython=(next:any)=>onPatch({params:JSON.stringify({...settings,...next})});
  useEffect(()=>{if(indicator.name!=='PYTHON')return;
    let cancelled=false;const timer=window.setTimeout(async()=>{
      try{const r=await fetch('/api/python-indicator/validate',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({code:pythonCode,inputs:pythonInputs})});const data=await r.json();if(!cancelled)setValidationError(r.ok?'':data.detail||'Python 代码检查失败')}
      catch(e){if(!cancelled)setValidationError(String(e))}
    },500);
    return()=>{cancelled=true;clearTimeout(timer)};
  },[indicator.name,indicator.params]);
  const addInput=()=>{
    const input=newPythonInput(newInputName,pythonInputs);
    if('error' in input){setValidationError(input.error);return}
    patchPython({inputs:{...pythonInputs,[input.name]:input.value}});setNewInputName('');
  };
  const index=order?.ids.indexOf(indicator.id)??-1;
  const drag=useRef<{id:number;root:HTMLElement;target?:HTMLElement}|null>(null);
  function finish(apply:boolean){
    const current=drag.current;
    if(!current)return;
    drag.current=null;
    delete current.root.dataset.moving;
    const destination=current.target?.dataset.paneId;
    if(current.target)delete current.target.dataset.target;
    if(apply&&destination)order?.move(indicator.id,destination);
  }
  return <div className="indicator-card" data-visible={indicator.visible} data-pane-id={order?indicator.id:undefined}>
    <div className="indicator-row">{order&&order.ids.length>1&&<span className="pane-order">
      <span className="grip" title="拖动调整副图顺序" onPointerDown={e=>{
        if(e.button!==0||!e.isPrimary)return;
        e.preventDefault();
        const root=e.currentTarget.closest<HTMLElement>('[data-pane-id]')!;
        drag.current={id:e.pointerId,root};root.dataset.moving='true';
        e.currentTarget.setPointerCapture(e.pointerId);
      }} onPointerMove={e=>{
        const d=drag.current;
        if(!d||d.id!==e.pointerId)return;
        const scroller=d.root.closest<HTMLElement>('.settings-content');
        const bounds=scroller?.getBoundingClientRect();
        if(scroller&&bounds)scroller.scrollTop+=e.clientY<bounds.top+40?-18:e.clientY>bounds.bottom-40?18:0;
        const row=document.elementFromPoint(e.clientX,e.clientY)?.closest<HTMLElement>('[data-pane-id]');
        if(d.target)delete d.target.dataset.target;
        d.target=row&&row!==d.root&&row.parentElement===d.root.parentElement?row:undefined;
        if(d.target)d.target.dataset.target='true';
      }} onPointerUp={()=>finish(true)} onPointerCancel={()=>finish(false)} onLostPointerCapture={()=>finish(false)}><GripVertical size={16}/></span>
      <button type="button" aria-label={'上移 '+displayName} disabled={index<=0} onClick={()=>order.move(indicator.id,order.ids[index-1])}><ArrowUp size={15}/></button>
      <button type="button" aria-label={'下移 '+displayName} disabled={index<0||index>=order.ids.length-1} onClick={()=>order.move(indicator.id,order.ids[index+1])}><ArrowDown size={15}/></button>
    </span>}<label title={displayName}><input type="checkbox" checked={indicator.visible} onChange={e=>onPatch({visible:e.target.checked})}/><strong>{displayName}</strong></label>{indicator.name==='PYTHON'?<span className="indicator-language">Python</span>:null}<button type="button" className="indicator-configure" aria-label={`设置 ${displayName}`} aria-expanded={expanded} aria-controls={`indicator-settings-${indicator.id}`} onClick={()=>setExpanded(!expanded)}>{expanded?'收起':'设置'}</button><button className="icon-button" title={`删除 ${displayName}`} onClick={onDelete}><Trash2 size={15}/></button></div>
    {expanded&&<div className="indicator-card-options" id={`indicator-settings-${indicator.id}`}>
    {indicator.name==='PYTHON'&&<><textarea className="python-code" aria-label={`${displayName} Python 代码`} value={pythonCode} spellCheck={false} onChange={e=>patchPython({code:e.target.value})}/><div className="python-inputs"><strong>可调参数</strong>{Object.entries(pythonInputs).map(([name,value])=><label key={`${name}:${value}`}>{name}<input aria-label={`${displayName} ${name}`} type="number" step="any" defaultValue={value} onBlur={e=>{const next=Number(e.target.value);if(!e.target.value||!Number.isFinite(next)){e.target.value=String(value);setValidationError(`${name} 须为数字`);return}patchPython({inputs:{...pythonInputs,[name]:next}})}}/><button title={`删除参数 ${name}`} onClick={()=>{const inputs={...pythonInputs};delete inputs[name];patchPython({inputs})}}>×</button></label>)}<div className="python-add-input"><input aria-label="新增参数名" placeholder="新增参数名" value={newInputName} onChange={e=>setNewInputName(e.target.value)} onKeyDown={e=>e.key==='Enter'&&addInput()}/><button onClick={addInput}>添加参数</button></div><small>代码中用 PARAMS["fast"] 读取参数；修改数值后离开输入框即生效。</small></div>{validationError&&<div className="side-error">{validationError}</div>}</>}
    {indicator.name!=='PYTHON'&&<IndicatorParameters indicator={indicator} period={period} onChange={params=>onPatch({params})}/>}
    <MainMarkSettings indicator={indicator} onChange={onPatch}/>
    <details className="indicator-scope-details"><summary>绘制位置与适用范围</summary>
    <label className="indicator-pane-control">绘制位置<select aria-label={`${displayName} 绘制位置`} value={indicatorPane(indicator)} disabled={indicatorPolicy(indicator).locked} onChange={e=>onPatch({pane:e.target.value as 'main'|'separate'})}><option value="main">主图叠加</option><option value="separate">独立副图</option></select><span className="indicator-pane-badge">{indicatorPane(indicator)==='main'?'主图指标':'副图指标'}</span></label>
    <IndicatorScope indicator={indicator} onChange={onPatch}/></details>
    {indicator.name!=='PRICE_GAP'&&indicator.name!=='CHANLUN'&&<IndicatorAppearance indicator={indicator} onChange={onPatch}/>}
    </div>}
  </div>;
}
const toTime=(n:number)=>n as UTCTimestamp;
const etClock=new Intl.DateTimeFormat('en-GB',{timeZone:'America/New_York',hour:'2-digit',minute:'2-digit',hourCycle:'h23'});
const etDay=new Intl.DateTimeFormat('zh-CN',{timeZone:'America/New_York',month:'2-digit',day:'2-digit'});
const etFull=new Intl.DateTimeFormat('sv-SE',{timeZone:'America/New_York',year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hourCycle:'h23'});
const cnClock=new Intl.DateTimeFormat('en-GB',{timeZone:'Asia/Shanghai',hour:'2-digit',minute:'2-digit',hourCycle:'h23'});
const cnDay=new Intl.DateTimeFormat('zh-CN',{timeZone:'Asia/Shanghai',month:'2-digit',day:'2-digit'});
const cnFull=new Intl.DateTimeFormat('sv-SE',{timeZone:'Asia/Shanghai',year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hourCycle:'h23'});
function ChartPane(props:Omit<Parameters<typeof LoadedChartPane>[0],'chartEngine'>){
 const [engine,setEngine]=useState<WebAssembly.Module|null>(null);
 const [failed,setFailed]=useState(false),[attempt,retry]=useState(0);
 useEffect(()=>{
  let active=true;
  loadEngine().then(module=>{if(active)setEngine(module)},()=>{if(active)setFailed(true)});
  return()=>{active=false};
 },[attempt]);
 if(engine)return <LoadedChartPane {...props} chartEngine={engine}/>;
 return <div role="status">{failed?<><span>K 线引擎加载失败</span> <button onClick={()=>{setFailed(false);retry(n=>n+1)}}>重试</button></>:'正在加载 K 线引擎…'}</div>;
}

function LoadedChartPane({toolsHost,links=defaultLinks,zoom,replay,simulation,chartEngine,snapshot,cachedQuote,onWatch,onBasis,onFillHistory,dateHost,drawingClipboard,setDrawingClipboard,streamHost,onAnalysis,index,tile,mode,appearance,snapCrosshairTime,indicators,onLines,onIndicatorToggle,onPaneMove,active,onActivate,drawings,onDraw:commitHorizontal,trends,onTrend:commitTrends,fibos,onFibos:commitFibos,measures,onMeasures,drawingsHidden,onDrawingsHidden,onClearLines,groupView:folders,onGroup,version,stockName,depthHost}:GroupProps&{toolsHost?:HTMLDivElement|null;links?:ChartLinks;zoom?:()=>void;replay?:Bar[];simulation?:boolean;chartEngine:WebAssembly.Module;snapshot?:StockQuote;cachedQuote:boolean;onWatch:(tile:Tile)=>void;onBasis:(basis?:'none')=>void;onFillHistory:(target?:FillChartTarget)=>void;dateHost:HTMLDivElement|null;drawingClipboard:DrawingClipboard;setDrawingClipboard:(clip:DrawingClipboard)=>void;streamHost:HTMLSpanElement|null;onAnalysis:(tile:Tile,mode:Mode)=>void;index:number;tile:Tile;mode:Mode;appearance:CandleAppearance;snapCrosshairTime:boolean;indicators:Indicator[];onPaneMove:(ids:string[],from:string,to:string)=>void;onLines:(id:string,hiddenLines:string[])=>void;onIndicatorToggle:(id:string,visible:boolean)=>void;active:boolean;onActivate:()=>void;drawings:HorizontalDrawing[];onDraw:(v:HorizontalDrawing[])=>void;trends:TrendDrawing[];onTrend:(v:TrendDrawing[])=>void;fibos:FibDrawing[];onFibos:(v:FibDrawing[])=>void;measures:MeasureDrawing[];onMeasures:(v:MeasureDrawing[])=>void;drawingsHidden:boolean;onClearLines:()=>void;onDrawingsHidden:(value:boolean)=>void;version:number;stockName?:string;depthHost:HTMLDivElement|null}){
 const linksRef=useRef(links);
 useEffect(()=>{linksRef.current=links},[links]);
 const chartGroup=useMemo(()=>linkedCharts(chartEngine),[chartEngine]);
 const geometry=useMemo(()=>createViewport(chartEngine),[chartEngine]);
 const sessionBackground=useMemo(()=>createSessionBackground(chartEngine),[chartEngine]);
 const theme=useTheme();
 const [depthLines,setDepthLines]=useState<DepthLevel[]>([]);
 const [hoverTime,setHoverTime]=useState<number|'outside-grid'|null>(null);
 const [anchors,setAnchors]=useState<TrendPoint[]>([]);
 const [drawingIssue,setDrawingIssue]=useState('');
 const [showPlan,setShowPlan]=useState(false);
 const focusNews=useContext(NewsFocus);
 const newsTarget=active&&!simulation&&focusNews?.symbol===tile.symbol?focusNews:null;
 const [newsOn,toggleNews]=useState(()=>{try{return localStorage.getItem('chart-news-events')==='on'}catch{return false}});
 const [measurement,measure]=useState<import('./tradePlanAnalysis').RiskDraft>();
 const [showRisk,riskOpen]=useState(false),[showWatch,watchOpen]=useState(false);
 const layeredMacd=useSyncExternalStore(listenMacdLayers,getMacdLayers);
 const [magnet,snap]=useState(()=>{try{return localStorage.getItem('drawing-magnet')==='on'}catch{return false}});
 useEffect(()=>{watchOpen(false);riskOpen(false);measure(undefined)},[tile.symbol,tile.period]);
 const [dateTarget,setDateTarget]=useState(''),[historyNotice,setHistoryNotice]=useState('');
 const [showExtremes,setShowExtremes]=useState(()=>{try{return localStorage.getItem('chart-visible-extremes')!=='off'}catch{return true}});

 const updateViewport=useRef<(range:any)=>void>(()=>{});
 const box=useRef<HTMLDivElement>(null),chartRef=useRef<IChartApi|null>(null),candleRef=useRef<ReturnType<typeof addMainCandles>|null>(null),fittedKey=useRef('');
 type DragState={id:string;index:number;pointerId:number;original:TrendDrawing;draft:TrendDrawing;samples:TimeSample[];step:number;spacing:number;scroll:any;scale:any;autoScale:boolean;handle:number};
 const trendVisuals=useRef(new Map<string,ReturnType<typeof trendExtension>>()),dragState=useRef<DragState|null>(null),cancelDrag=useRef<()=>void>(()=>{}),suppressDrawingClick=useRef(0);
 const [draggingTrend,setDraggingTrend]=useState(false),[hoveredHandle,setHoveredHandle]=useState(false);
 const [drawingUndo,setDrawingUndo]=useState<DrawingSnapshot|null>(null);
 const [selectedDrawing,setSelectedDrawing]=useState<DrawingSelection|null>(null),[hoveredDrawing,setHoveredDrawing]=useState<DrawingSelection|null>(null),[editorRequest,setEditorRequest]=useState(0);
 const drawingHover=useRef<(p:any)=>void>(()=>{});
 const drawingLabel=(selection:DrawingSelection)=>{const name=drawingName(selection.id);if(name)return name;if(selection.kind==='measure'){const i=measures.findIndex(v=>v.id===selection.id);return i<0?'测量线':measureNames[measures[i].axis]+' '+(i+1)}const items=selection.kind==='horizontal'?drawings:selection.kind==='trend'?trends:fibos;return `${({horizontal:'水平线',trend:'趋势线',fib:'斐波那契'})[selection.kind]} ${items.findIndex(v=>v.id===selection.id)+1}`};
 const drawingSnapshot={horizontal:drawings,trend:trends,fib:fibos,measure:measures,hidden:drawingsHidden};
 const edits=drawingEdits(drawingSnapshot,{
  horizontal:commitHorizontal,trend:commitTrends,fib:commitFibos,measure:onMeasures,hidden:onDrawingsHidden,
  history:setDrawingUndo,clear:()=>setSelectedDrawing(null),issue:setDrawingIssue,
 });
 const saveHorizontal=(rows:HorizontalDrawing[])=>edits.save('horizontal',rows);
 const saveTrends=(rows:TrendDrawing[])=>edits.save('trend',rows);
 const saveFibos=(rows:FibDrawing[])=>edits.save('fib',rows);
 const saveMeasures=(rows:MeasureDrawing[])=>edits.save('measure',rows);
 const toggleAllDrawings=edits.visibility;
 const deleteSelectedDrawing=()=>{if(selectedDrawing)edits.remove(selectedDrawing)};
 const [feedBars,setBars]=useState<Bar[]>([]),[loadedKey,setLoadedKey]=useState(''),[error,setError]=useState(''),[formulaError,setFormulaError]=useState(''),[stale,setStale]=useState(false),[live,setLive]=useState(false),[draw,setDraw]=useState<'off'|'horizontal'|'trend'|'fib'|'measureTime'|'measurePrice'|'penCompare'|'text'|'parallel'|ZoneKind|Pattern>('off'),[trendStart,setTrendStart]=useState<TrendPoint|null>(null);
 const bars=replay??feedBars;
 const measureAxis:MeasureAxis|null=draw==='measureTime'?'horizontal':draw==='measurePrice'?'vertical':null;
 const penPicker=useRef<PenPicker>(null),measureBands=useMemo(penBands,[]);
 const measurePreview=useRef<ReturnType<typeof measureLine>|null>(null);
 const volumeSeries=useRef<{series:ISeriesApi<any>;colors?:Record<string,string>;showForecast:boolean}[]>([]);
 const [historyCursor,setHistoryCursor]=useState<number|null>(null),[hasMore,setHasMore]=useState(true),[loadingOlder,setLoadingOlder]=useState(false),[historyError,setHistoryError]=useState('');
 const historyInteraction=useRef(false),pendingHistoryJump=useRef<{from:number;to:number}|null>(null);
 const fillHistory=fillHistoryFor(tile);
 const history=!!fillHistory||!!replay;
 const route=useMemo(()=>routeIndicators(indicators,index,tile.period,history,tile.adjustment,ind=>({
   fixed:tdxCatalog[ind.name]?.period,pane:indicatorPane(ind),
   available:(ind.name!=='DER'||tile.period==='1m'||tile.period==='5m')
    &&(!replay||!['PYTHON','CLASSIFIED_VWAP','CAPITAL_FLOW','ORB5','CHAN'].includes(ind.name))
    &&tdxAvailable(ind.name,tile.symbol),
 })),[indicators,index,tile.period,tile.symbol,history,tile.adjustment]);
 const {active:activeIndicators,capital:capitalIndicators,python:pythonIndicators,opening:openingIndicators,
   needsRaw,raw,resonanceName,resonanceUnavailable,separateCount}=route;
 const panePlan=useMemo(()=>macdPanes(activeIndicators,tile.period),[activeIndicators,tile.period]);
 const owner=(id:string)=>panePlan.find(p=>p.ind.id===id)?.extra?.owner.id??id;
 const grip=(id:string)=>{
  const slots=()=>panePositions.current.map(p=>({id:owner(p.id),element:chartRef.current?.panes()[p.target]?.getHTMLElement()??null}));
  return panePositions.current.some(p=>p.id===id)&&new Set(panePositions.current.map(p=>owner(p.id))).size>1?
    <PaneGrip id={owner(id)} slots={slots} move={onPaneMove}/>:null;
 };
 const stripCount=panePlan.length-activeIndicators.length;
 const sixCount=activeIndicators.filter(ind=>ind.name==='SIXPULSE').length;
 const minChartHeight=320+150*(separateCount+stripCount-sixCount)+98*sixCount;
 const panePositions=useRef<Parameters<typeof sizeStrips>[1]>([]);
 const [closedTick,setClosedTick]=useState(0);
 const basisQuery=raw?'&adjustment=none':'';
 const key=`${tile.symbol}:${tile.period}:${mode}${basisQuery}${fillHistory?'@'+fillHistory.day:''}`;
 const currentKey=useRef(key);currentKey.current=key;
 const capitalResults=useCapitalIndicators(tile.symbol,tile.period,capitalIndicators);
 const [lineSets,setLineSets]=useState<{id:string;lines:{key:string;label:string;color:string;values:(number|null)[];hidden:boolean}[];overlay:boolean}[]>([]);
 const [paneReadouts,setPaneReadouts]=useState<PaneReadout[]>([]);
 const paneHosts=useRef(new Map<string,{target:number;element:HTMLDivElement;release:()=>void}>());
 const [capitalHosts,setCapitalHosts]=useState<CapitalPaneHost[]>([]);
 const capitalControllers=useRef(new Map<string,CapitalPaneController>());
 const latestCapitalResults=useRef(capitalResults);latestCapitalResults.current=capitalResults;
 const plan=useMemo(()=>chartPlan(tile.symbol,tile.period,mode,raw,fillHistory?.contract),[tile.symbol,tile.period,mode,raw,fillHistory?.contract]);
 const {isUS,step:drawingStep}=plan;
 const digits=useMemo(()=>simulation?2:quoteDigits(tile.symbol),[tile.symbol,simulation]);
 const [showFills]=useMark('fills'),[showDays]=useMark('days'),[showOptions]=useMark('options');
 const chan=activeIndicators.find(i=>i.name==='CHANLUN');
 const chanParams=chan?.params;
 const chanData=useRef<Parameters<typeof chanOverlay>[0]|undefined>(undefined);
 const chanPrimitive=useRef<ReturnType<typeof chanOverlay>|undefined>(undefined);
 const chanOptions=useMemo(()=>({...editableParameters(chanParams??'{}'),upColor:appearance.upColor,downColor:appearance.downColor} as Record<string,any>),[chanParams,appearance.upColor,appearance.downColor]);
 const chanSettings=useRef(chanOptions);
 const chanEnabled=chanParams!==undefined;
 const {six:chanSix,policy:chanPolicy}=chanRequest(chanOptions);
 const chanContext=chanOptions.chanContext===true&&chanMode(chanOptions)!=='reference'&&tile.period!=='1m';
 const [chanPoints,setChanPoints]=useState<ChanPoint[]>([]);
 useEffect(()=>{setChanPoints([])},[key,chanParams]);
 const [chanError,setChanError]=useState('');
 const [firstChan,setFirstChan]=useState(0);
 const archiveLayers=useRef<ReturnType<typeof chanOverlay>[]>([]);
 const [archiveIssue,setArchiveIssue]=useState('');
 useEffect(()=>{if(newsTarget)toggleNews(true)},[newsTarget]);
 const [chanRevision,setChanRevision]=useState('');
 const chanUrl=useMemo(()=>{
  if(!chanEnabled||history)return '';
  const query=new URLSearchParams({symbol:tile.symbol,period:tile.period,mode,chan_policy:chanPolicy,overlay:'true'});
  if(chanSix)query.set('six','true');
  if(chanContext)query.set('context','true');
  if(raw)query.set('adjustment','none');
  return chanPath+'/structure?'+query;
 },[chanEnabled,history,tile.symbol,tile.period,mode,chanSix,chanPolicy,chanContext,raw]);
 const [executionDetail,showExecution]=useState<ExecutionSelection|null>(null);
 useEffect(()=>showExecution(null),[tile.symbol,tile.period,showFills,showOptions]);
 const {rows:executions,error:fillError}=useExecutions(tile.symbol,!simulation&&(showFills||showOptions)&&!fillHistory?.contract&&(tile.period.endsWith('m')||tile.period==='1d'),showOptions,showFills)??{};
 const openingEnabled=!replay&&plan.opening&&openingIndicators.length>0;
 const [openingStyleError,setOpeningStyleError]=useState('');
 const [opening,setOpening]=useState<{key:string;data:OpeningRangeData|null;error:string}>({key:'',data:null,error:''});
 useEffect(()=>{
  if(!openingEnabled||loadedKey!==key)return;
  let stopped=false,busy=false,timer:number|undefined;const controller=new AbortController();
  const load=async()=>{if(busy)return;if(document.visibilityState==='hidden'){timer=window.setTimeout(()=>void load(),30000);return}busy=true;let delay=30000;try{
   const response=await fetch('/api/opening-range?symbol='+encodeURIComponent(tile.symbol),{signal:controller.signal});const data=await response.json();if(!response.ok)throw Error(data.detail||'开盘高低线读取失败');
   const update=openingUpdate(data);delay=update.delay;
   if(!stopped)setOpening({key,data,error:update.issue});
  }catch(e){if(!stopped)setOpening(old=>({key,data:old.key===key?old.data:null,error:String(e)}))}finally{busy=false;if(!stopped)timer=window.setTimeout(()=>void load(),delay)}};
  void load();
  return()=>{stopped=true;controller.abort();clearTimeout(timer)};
 },[openingEnabled,loadedKey,key]);
 const chartName=!isUS&&stockName&&/[\u3400-\u9fff]/.test(stockName)?stockName:tile.symbol.replace('US.','');
 const displayTime=isUS?{clock:etClock,day:etDay,full:etFull}:{clock:cnClock,day:cnDay,full:cnFull};
 const retryBars=useRef<null|(()=>void)>(null);
 const previousRefresh=useRef(version);
 const feedModel=useMemo(createChartFeed,[key,version]);
 const priceBasis=bars[0]?.adjustment;
 const [feed,setFeed]=useState({description:'',basis:'',notice:''});
 const [cacheSyncTime,setCacheSyncTime]=useState(0);
 useEffect(()=>{let stop=false,ws:WebSocket|null=null,timer:number|undefined;
  if(replay){setLoadedKey(key);setHasMore(false);setFeed({description:'模拟回放',basis:'不复权',notice:''});return}
  if(loadedKey!==key)chartGroup.ready(index,false);pendingHistoryJump.current=null;
  historyInteraction.current=false;setLoadingOlder(false);setHistoryCursor(null);setHasMore(true);setHistoryError('');
  const controller=new AbortController();
  retryBars.current=null;setError('');
  feedModel.reset(tile.symbol,tile.period,mode,raw,secureChart);
  setFeed({description:'',basis:'',notice:''});setLive(false);
  if(fillHistory){
   setHasMore(false);setBars([]);setStale(false);setError('');
   setFeed({description:'成交日历史行情',basis:'不复权',notice:fillHistory.day+' · 历史行情'});
   readFillDay(tile.symbol,fillHistory.day,tile.period,plan.mode,controller.signal)
    .then(rows=>{if(!controller.signal.aborted){setBars(rows);setLoadedKey(key);if(!rows.length)setError('该交易日没有可用 K 线')}})
    .catch(error=>{if(!controller.signal.aborted){setError(String(error));setLoadedKey(key)}});
   return ()=>{controller.abort();feedModel.cancelNavigation()};
  }
  let pushedDuringLoad:Map<number,Bar>|null=null;
  const stopped=()=>stop||currentKey.current!==key;
  const load=async(force=false,preferCache=false)=>{
   const request=feedModel.begin(force);let failure:string|undefined;
   const pushes=new Map<number,Bar>();
   pushedDuringLoad=pushes;
   const read=async(cache:boolean)=>{
    const {ok,payload}=await readBarSnapshot(cache?request.cached:request.url,controller.signal,
      ()=>!stopped()&&pushedDuringLoad===pushes);
    if(stopped()||pushedDuringLoad!==pushes)return false;
    const {bars:rows,...meta}=payload??{};
    if(!ok)throw Error(meta.detail||'读取 K 线失败');
    if(!Array.isArray(rows))throw Error('行情返回格式有误，请刷新重试');
    const next=feedModel.snapshot(request.id,cache,meta);
    if(!next)return false;
    if('error' in next)throw Error(next.error);
    if(next.changed){
      pushes.clear();pendingHistoryJump.current=null;
      setLoadingOlder(false);setHasMore(true);setHistoryError('');
    }
    if(!next.supported){clearTimeout(timer);timer=undefined;ws?.close();setLive(false)}
    setFeed(next.feed);
    const incoming=pushes.size?mergeBars(rows,[...pushes.values()]):rows;
    setBars(old=>next.first?incoming:mergeBars(old,incoming));
    if(next.first){
     setChanRevision(String(meta.series_revision??''));
     setHistoryCursor(rows[0]?.time||null);
    }
    retryBars.current=null;setLoadedKey(key);setStale(next.stale);setError(next.warning);
    if(next.sync!==null)setCacheSyncTime(next.sync);
    return next.revalidate;
   };
   try{
    const revalidate=await read(preferCache);
    if(!stopped()&&!ws)open();
    if(revalidate&&!stopped()&&pushedDuringLoad===pushes)await read(false);
   }catch(e){
    if(e instanceof BarConnectionError&&!stopped()&&pushedDuringLoad===pushes){
     failure=(needsRaw&&raw?'主力共振所需的不复权行情':'K 线行情')+'读取中断，请检查连接。';
     retryBars.current=()=>{if(!stopped()&&!pushedDuringLoad){retryBars.current=null;setError('');void load(false,true)}};
    }else failure=String(e);
   }
   finally{
    if(pushedDuringLoad===pushes){
     pushedDuringLoad=null;
     if(!stopped()){
      const done=feedModel.finish(request.id);
      if(done.active&&failure)setError(failure);
      if(done.reload)void load(true);
     }
    }
   }
  };
  const open=()=>{
   if(stopped()||ws)return;
   const path=feedModel.stream(timer!==undefined);if(!path)return;
   const socket=new WebSocket((location.protocol==='https:'?'wss':'ws')+'://'+location.host+path);
   ws=socket;
   socket.onopen=()=>{if(!stopped()&&socket===ws)setLive(false)};
   socket.onmessage=e=>{
    if(stopped()||socket!==ws)return;
    const {bar,...meta}=JSON.parse(e.data);
    const next=feedModel.message(meta);if(!next)return;
    if(next.live!==undefined)setLive(next.live);
    if(next.disconnect)socket.close();
    if(next.error)setError(next.error);
    if(next.stale)setStale(true);
    if(next.reload)void load(true);
    if(next.append){pushedDuringLoad?.set(bar.time,bar);setBars(old=>mergeBars(old,[bar]))}
   };
   socket.onclose=()=>{
    if(stopped()||socket!==ws)return;
    ws=null;setLive(false);
    const delay=feedModel.close();
    if(delay!==null)timer=window.setTimeout(()=>{timer=undefined;open()},delay);
   };
  };
  const returnLive=(event:Event)=>{if((event as CustomEvent).detail!==index)return;historyInteraction.current=false;setLoadingOlder(false);feedModel.returnLive();pendingHistoryJump.current=null;fittedKey.current='';setHasMore(true);setHistoryError('');load(true)};window.addEventListener('market-return-live',returnLive);
  const force=previousRefresh.current!==version;
  previousRefresh.current=version;
  void load(force,true).then(()=>{if(!stop&&!ws)open()});
  const poll=window.setInterval(()=>{if(document.visibilityState==='visible'&&feedModel.poll())load(true)},300000);
  return()=>{window.removeEventListener('market-return-live',returnLive);feedModel.cancelNavigation();stop=true;controller.abort();clearTimeout(timer);clearInterval(poll);ws?.close()}
 },[key,version]);
 const readHistory=async(jump=false,target?:{from:number;to:number})=>{
  if(replay)return;
  const ready=loadedKey===key;
  const request=feedModel.navigate(target?{ready,target}:{ready,before:historyCursor,more:hasMore,jump});
  if(!request)return;
  if(target)historyInteraction.current=false;
  setLoadingOlder(true);setHistoryError('');setHistoryNotice(target?'正在读取目标日期…':'');
  let failure:string|undefined;
  try{
   const response=await fetch(request.url);
   const data=await response.json();
   if(currentKey.current!==key)return;
   if(!response.ok)throw Error(data.detail||(target?'目标日期加载失败':'加载历史 K 线失败'));
   const page=feedModel.page(request.id,data);
   if(!page)return;
   if('error' in page)throw Error(page.error);
   if(page.notice)setHistoryNotice(page.notice);
   if(!('cursor' in page))return;
   if(page.jump){pendingHistoryJump.current=page.jump;historyInteraction.current=false}
   if(page.replace)setBars(data.bars);
   else if(data.bars.length)setBars(old=>mergeBars(old,data.bars));
   setHistoryCursor(page.cursor);setHasMore(page.more);
  }catch(error){failure=String(error)}
  finally{
   if(feedModel.endNavigation(request.id)&&currentKey.current===key){
    if(failure)setHistoryError(failure);
    setLoadingOlder(false);
   }
  }
 };
 const jumpToDate=()=>{
  const target=marketDateWindow(dateTarget,isUS);
  if(!target)return;
  if(fillHistory){onFillHistory({...fillHistory,day:dateTarget});return}
  void readHistory(false,target);
 };

 useEffect(()=>{const chart=chartRef.current;if(!chart)return;
  const onRange=(range:any)=>{if(historyInteraction.current&&!historyError&&range&&range.from<35&&hasMore&&!loadingOlder&&historyCursor!==null)void readHistory()};
  chart.timeScale().subscribeVisibleLogicalRangeChange(onRange);
  // Recheck after each batch, including empty weekends; no new gesture is required.
  const timer=window.setTimeout(()=>onRange(chart.timeScale().getVisibleLogicalRange()),250);
  return()=>{clearTimeout(timer);chart.timeScale().unsubscribeVisibleLogicalRangeChange(onRange)};
 },[key,historyCursor,hasMore,loadingOlder,loadedKey,historyError]);
 const filtered=useMemo(()=>sessionBars(bars,mode),[bars,mode]);
 const latestBar=filtered.at(-1);
 const forecastIndicators=useMemo(()=>new Set(panePlan.filter(({ind})=>
  ind.name==='VOLUME'&&editableParameters(ind.params).showVolumeForecast!==false).map(({ind})=>ind.id)),[panePlan]);
 const volumeTotal=useVolumeForecast(chartEngine,tile.symbol,tile.period,plan.mode,filtered,
  loadedKey===key&&!history&&!simulation&&forecastIndicators.size>0,version);
 const independentUrl=(period:number)=>'/api/bars?symbol='+encodeURIComponent(tile.symbol)+'&period='+period+'m&mode='+mode+'&limit=5000'+basisQuery;
 const periodUrls=JSON.stringify(replay?[]:[...new Set(panePlan.flatMap(({extra})=>extra?.independent?[independentUrl(extra.options.large)]:[]))]);
 const [independentData,setIndependentData]=useState<Record<string,{bars:Bar[];failed:boolean}>>({});
 useEffect(()=>{
  const urls:string[]=JSON.parse(periodUrls);
  const controller=new AbortController(),timers:number[]=[];
  setIndependentData({});
  async function loadPeriod(url:string){
   try{
    const response=await fetch(url,{signal:controller.signal});
    if(!response.ok)throw Error();
    const result=await response.json();
    if(!Array.isArray(result.bars))throw Error();
    const source=sessionBars(result.bars,mode);
    if(!controller.signal.aborted)setIndependentData(old=>({...old,[url]:{bars:source,failed:false}}));
   }catch{
    if(!controller.signal.aborted)setIndependentData(old=>({...old,[url]:{bars:old[url]?.bars??[],failed:true}}));
   }
   if(!controller.signal.aborted)timers[urls.indexOf(url)]=window.setTimeout(()=>loadPeriod(url),60000-Date.now()%60000+1500);
  }
  urls.forEach(url=>void loadPeriod(url));
  return ()=>{controller.abort();timers.forEach(t=>window.clearTimeout(t))};
 },[periodUrls,mode]);
 const dailyUrl=!replay&&panePlan.some(item=>item.extra?.options.large===DAILY)
   ?'/api/bars?symbol='+encodeURIComponent(tile.symbol)+'&period=1d&mode=regular&limit=1000'+basisQuery:'';
 const [dailySeed,setDailySeed]=useState<{url:string;bars:Bar[]}>();
 useEffect(()=>{
  if(!dailyUrl)return;
  const controller=new AbortController();
  fetch(dailyUrl,{signal:controller.signal}).then(async response=>{
   if(!response.ok)throw Error();
   const data=await response.json();
   if(!controller.signal.aborted&&Array.isArray(data.bars))setDailySeed({url:dailyUrl,bars:data.bars});
  }).catch(()=>{if(!controller.signal.aborted)setDailySeed({url:dailyUrl,bars:[]})});
  return ()=>controller.abort();
 },[dailyUrl]);
 useEffect(()=>{
  const second=panePlan.find(item=>item.extra)?.extra;
  if(!latestBar||loadedKey!==key)return;
  const closes=new Set<number>();
  if(second)closes.add(timing(latestBar,second.options,tile.symbol.startsWith('US.')).end);
  if(tile.period.endsWith('m')&&panePlan.some(({ind})=>ind.name==='DER'||ind.name==='MACD'))closes.add(barCloseTime(latestBar,parseInt(tile.period)));
  const now=Date.now();
  const timers=[...closes].map(end=>end*1000-now).filter(wait=>wait>0&&wait<=86400000)
   .map(wait=>window.setTimeout(()=>setClosedTick(t=>t+1),wait+25));
  return ()=>timers.forEach(clearTimeout);
 },[latestBar?.time,latestBar?.bar_label,panePlan,key,loadedKey,tile.period,tile.symbol]);

 const resonanceValues=useMemo(()=>resonanceName&&loadedKey===key&&!inputIssue(filtered,resonanceName,'{}')?compute(filtered,resonanceName,'{}'):null,[resonanceName,loadedKey,key,filtered]);
 const resonanceIndex=resonanceValues?.['共振'].lastIndexOf(1)??-1;
 const resonanceBar=filtered[resonanceIndex];

 updateViewport.current=()=>{};
 useEffect(()=>{const candle=candleRef.current;if(!candle||!plan.sessions)return;const primitive=sessionBackground(filtered);candle.attachPrimitive(primitive);return()=>{if(candleRef.current===candle)candle.detachPrimitive(primitive)}},[filtered,key,isUS,mode,tile.period,sessionBackground]);
 useEffect(()=>{const candle=candleRef.current;if(!candle||!showExtremes)return;const primitive=visibleExtremeLabels(filtered,geometry,digits);candle.attachPrimitive(primitive);return()=>{if(candleRef.current===candle)candle.detachPrimitive(primitive)}},[showExtremes,filtered,key,geometry]);
 const barTimes=useMemo(()=>filtered.map(b=>b.time),[filtered]);
 const forecast=useChartTimeGrid(tile.symbol,tile.period,plan.mode,loadedKey===key&&!history?filtered.at(-1):undefined,version);
 const gridTimes=useMemo(()=>[...barTimes,...forecast.times],[barTimes,forecast.times]);
 const formatGridTime=(time:number)=>{
  const text=displayTime.full.format(time*1000);
  return plan.daily?text.slice(0,10):text;
 };
 const timeToDrawingX=(time:number)=>chartRef.current?drawingTimeCoordinate(geometry,chartRef.current,time,gridTimes,drawingStep):null;

 const latestPythonBar=filtered.at(-1);
 const pythonFingerprint=latestPythonBar?`${filtered.length}:${latestPythonBar.time}:${latestPythonBar.open}:${latestPythonBar.high}:${latestPythonBar.low}:${latestPythonBar.close}:${latestPythonBar.volume}`:'';
 type FormulaResults=Record<string,{time:number[];values:Record<string,(number|null)[]>}>;
 const pythonCodeKey=useMemo(()=>JSON.stringify(pythonIndicators.map(({id,name,params})=>({id,name,params}))),[pythonIndicators]);
 const pythonReady=pythonIndicators.length>0&&filtered.length>0&&loadedKey===key;
 // Invalidate displayed rows immediately, before a new effect can run.
 // Unchanged studies keep their last result between live ticks.
 const pythonScope=useMemo(()=>({indicators:JSON.parse(pythonCodeKey) as object[],empty:{} as FormulaResults}),
  [feedModel,pythonCodeKey,pythonReady]);
 const [pythonReply,setPythonReply]=useState<{scope:typeof pythonScope;values:FormulaResults;error:string}>();
 const pythonResults=pythonReply?.scope===pythonScope?pythonReply.values:pythonScope.empty;
 const pythonError=pythonReply?.scope===pythonScope?pythonReply.error:'';
 useEffect(()=>{
  if(!pythonReady){setPythonReply(undefined);return}
  const controller=new AbortController();
  const {ticket,delay,jobs}=feedModel.prepareFormula(plan.indicator,pythonScope.indicators);
  const timer=window.setTimeout(async()=>{
   if(!feedModel.startFormula(ticket))return;
   const results=await Promise.all(jobs.map(async ind=>{
    if('error' in ind)return ind;
    try{
     const response=await fetch('/api/python-indicator',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(ind.body),signal:controller.signal});
     const data=await response.json();if(!response.ok)throw Error(data.detail||'Python 指标计算失败');
     return {id:ind.id,data};
    }catch(e){return {id:ind.id,error:String(e)}}
   }));
   if(!feedModel.finishFormula(ticket))return;
   setPythonReply({scope:pythonScope,
    values:Object.fromEntries(results.filter(x=>'data'in x).map(x=>[x.id,x.data])),
    error:results.find(x=>'error'in x)?.error||''});
  },delay);
  return()=>{feedModel.cancelFormula(ticket);clearTimeout(timer);controller.abort()};
 },[feedModel,pythonScope,pythonReady,pythonFingerprint,plan.indicator]);
 useEffect(()=>{if(!box.current)return;const chart=createMarketChart(box.current,chartEngine,{autoSize:true,layout:{fontFamily:'Inter, system-ui, sans-serif',fontSize:11,panes:{enableResize:true}},localization:{timeFormatter:(time:Time)=>typeof time==='number'?displayTime.full.format(time*1000):String(time)},timeScale:{timeVisible:true,secondsVisible:false,tickMarkFormatter:(time:Time,kind:TickMarkType)=>typeof time==='number'?(kind<=dayTick?displayTime.day.format(time*1000):displayTime.clock.format(time*1000)):null},handleScroll:{vertTouchDrag:false},handleScale:true});chartRef.current=chart;const trackInteraction=()=>{historyInteraction.current=true};const unbindWheel=bindViewportWheel(chart,geometry,trackInteraction),unbindDrag=bindViewportDrag(chart,geometry,trackInteraction),unbindPinch=bindViewportPinch(chart,geometry,trackInteraction);const candle=addMainCandles(chart,chartEngine,candleStyle(appearance).options);candleRef.current=candle;const releaseReadout=bindCandleReadout(chart,box.current);const freeCrosshair=document.createElement('div');
  freeCrosshair.className='chart-free-crosshair';
  freeCrosshair.hidden=true;
  freeCrosshair.setAttribute('aria-hidden','true');
  chart.chartElement().append(freeCrosshair);
  const showFreeCrosshair=(x:number|null)=>{
   const scale=chart.timeScale();
   freeCrosshair.hidden=x===null||x<0||x>=chart.paneSize().width||chart.options().crosshair.vertLine.visible;
   if(x!==null&&!freeCrosshair.hidden){
    freeCrosshair.style.left=`${chart.priceScale('left').width()+x}px`;
    freeCrosshair.style.bottom=`${scale.height()}px`;
   }
  };
  chartGroup.set(index,{chart,candle,showFreeCrosshair,freeCrosshair});
  const cross=(p:MouseEventParams<Time>)=>{
   if(chartGroup.get(index)?.chart!==chart||chartGroup.busy())return;
   const slot=p.point?timeAtX(geometry,chart.timeScale(),p.point.x):null;
   setHoverTime(typeof slot==='number'?slot:p.point?'outside-grid':null);
   showFreeCrosshair(p.point?.x??null);
   drawingHover.current(p);
   if(linksRef.current.cross||!p.point)chartGroup.cross(index,p);
  };
  const range=(r:Parameters<typeof chartGroup.range>[1])=>{if(chartGroup.get(index)?.chart!==chart)return;updateViewport.current(r);if(linksRef.current.time)chartGroup.range(index,r,historyInteraction.current)};
  chart.subscribeCrosshairMove(cross);chart.timeScale().subscribeVisibleTimeRangeChange(range);
  return()=>{releaseReadout();unbindPinch();unbindDrag();unbindWheel();chart.unsubscribeCrosshairMove(cross);chart.timeScale().unsubscribeVisibleTimeRangeChange(range);if(chartGroup.get(index)?.chart===chart)chartGroup.delete(index);for(const host of paneHosts.current.values())host.release();paneHosts.current.clear();panePositions.current=[];for(const controller of capitalControllers.current.values())controller.destroy();capitalControllers.current.clear();chart.remove();chartRef.current=null;candleRef.current=null}},[index]);
 const lastChanBar=filtered.at(-1)?.time;
 const chanCandles=useRef(filtered);
 useEffect(()=>{chanCandles.current=stale?[]:filtered;chanPrimitive.current?.setCandles(chanCandles.current)},[filtered,stale]);
 useEffect(()=>{
  if(chanUrl&&loadedKey!==key)return prepareChan(chanUrl);
 },[chanUrl,key,loadedKey]);
 useEffect(()=>{
  chanSettings.current=chanOptions;
  chanPrimitive.current?.update(chanOptions);
  for(const layer of archiveLayers.current)layer.update(chanOptions);
  if(chanData.current)setChanError(chanCaption(chanOptions,chanData.current));
 },[chanOptions]);
 // Only a change of analysis context invalidates the attached layer.
 useEffect(()=>()=>{
  const old=chanPrimitive.current;
  chanData.current=undefined;chanPrimitive.current=undefined;setFirstChan(0);
  if(old)candleRef.current?.detachPrimitive(old);
 },[index,key,loadedKey,chanUrl,chanRevision]);
 useEffect(()=>{
  const candle=candleRef.current;
  setChanError('');
  if(!chanUrl||!candle||!lastChanBar||loadedKey!==key)return;
  const controller=new AbortController();
  readChan(chanUrl,lastChanBar,controller.signal,structure=>{
   if(controller.signal.aborted||candleRef.current!==candle)return;
   setFirstChan(structure.analysis?.data_quality?.first_bar??structure.strokes[0]?.[0]??0);
   if(!structure?.strokes?.length&&!structure?.analysis){
    if(chanPrimitive.current)candle.detachPrimitive(chanPrimitive.current);
    chanPrimitive.current=undefined;chanData.current=undefined;
    setChanError('缠论 · 暂无成笔');return;
   }
   const options=chanSettings.current;
   const next=chanOverlay(structure,options.fractals!==false,options,tile.symbol.startsWith('US.'));
   next.setCandles(chanCandles.current);
   candle.attachPrimitive(next);
   if(chanPrimitive.current)candle.detachPrimitive(chanPrimitive.current);
   chanData.current=structure;chanPrimitive.current=next;
   setChanError(chanCaption(options,structure));
  },chanRevision).catch(()=>{
   if(controller.signal.aborted)return;
   if(chanData.current){
    chanData.current.stale=true;
    chanPrimitive.current?.update(chanSettings.current);
    setChanError('缠论 · 更新失败，显示上次结构');
   }else setChanError('缠论结构读取失败');
  });
  return ()=>controller.abort();
 },[index,key,lastChanBar,loadedKey,chanUrl,chanRevision]);
 const historyStart=filtered[0]?.time;
 useEffect(()=>{
  const candle=candleRef.current;
  setArchiveIssue('');
  if(!candle||!chanUrl||loadedKey!==key||!historyStart||!firstChan||historyStart>=firstChan)return;
  const controller=new AbortController();
  const layers=archiveLayers.current;
  const timer=setTimeout(()=>{
   let newer=chanData.current;
   void earlierChan(chanUrl,chanRevision,filtered,firstChan,controller.signal,(data,until)=>{
    if(controller.signal.aborted||candleRef.current!==candle)return;
    const opts=chanSettings.current;
    const layer=chanOverlay(data,opts.fractals!==false,opts,tile.symbol.startsWith('US.'),until,newer);
    newer=data;
    candle.attachPrimitive(layer);layers.push(layer);
   }).catch(()=>{if(!controller.signal.aborted)setArchiveIssue('缠论 · 早期结构暂不可用')});
  },130);
  return ()=>{
   controller.abort();clearTimeout(timer);
   for(const layer of layers.splice(0))if(candleRef.current===candle)candle.detachPrimitive(layer);
  };
 },[index,key,loadedKey,chanUrl,chanRevision,firstChan,historyStart]);
 useEffect(()=>{
  const light=theme==='light', chart=chartRef.current;
  const entry=chartGroup.get(index);
  if(!chart||!entry)return;
  const axis=light?'#c6d2e1':'#303844';
  const grid=light?'#e7edf5':'#202630';
  const crosshair=light?'#61758c':'#6c829d';
  entry.freeCrosshair.hidden=true;
  entry.freeCrosshair.style.borderColor=crosshair;
  chart.applyOptions({
   layout:{background:{color:light?'#ffffff':'#10141b'},textColor:light?'#41566f':'#9aa9be',panes:{separatorColor:axis}},
   grid:{vertLines:{visible:!(showDays&&tile.period.endsWith('m')&&(!isUS||tile.period==='5m')),color:grid},horzLines:{color:grid}},
   crosshair:{mode:CrosshairMode.Normal,vertLine:{color:crosshair,visible:snapCrosshairTime,labelVisible:snapCrosshairTime},horzLine:{color:crosshair}},
   rightPriceScale:{borderColor:axis},
   timeScale:{borderColor:axis},
  });
 },[theme,index,snapCrosshairTime,isUS,showDays,tile.period]);
 useEffect(()=>{
  const {detailed}=plan;
  chartRef.current?.applyOptions({timeScale:{tickMarkMaxCharacterLength:detailed?11:8,
   tickMarkFormatter:(time:Time,kind:TickMarkType)=>{
    if(typeof time!=='number')return null;
    const date=displayTime.day.format(time*1000),clock=displayTime.clock.format(time*1000);
    if(detailed)return date+' '+clock;
    return kind<=dayTick?date:clock;
   }}});
 },[isUS,tile.period]);
 useEffect(()=>{
  const candle=candleRef.current;
  if(!candle)return;
  const {options,fill}=candleStyle(appearance);
  candle.applyOptions({...options,priceFormat:{type:'price',precision:digits,minMove:digits===3?.001:.01}});
  if(loadedKey!==key)return;
  candle.setData(candleRows(filtered,forecast.times,fill));
  for(const item of volumeSeries.current)item.series.setData(volumeRows(filtered,appearance,item.colors,item.showForecast?volumeTotal:undefined));
 },[appearance,filtered,key,loadedKey,forecast.times]);
 useEffect(()=>{
  if(!latestBar||loadedKey!==key)return;
  for(const item of volumeSeries.current)if(item.showForecast)
   item.series.update(volumeRows([latestBar],appearance,item.colors,volumeTotal)[0]);
 },[volumeTotal]);
 useEffect(()=>{const chart=chartRef.current,candle=candleRef.current;if(!chart||!candle||loadedKey!==key)return;const data=filtered;const series:ISeriesApi<any>[]=[];const lines:any[]=[];const primitives:ReturnType<typeof trendExtension>[]=[];const signalMarkers:SeriesMarker<Time>[]=[];const macdMarkers:ReturnType<typeof chartSignalMarkers>[]=[];const tdxCleanup:(()=>void)[]=[];const msigPrimitives:ReturnType<typeof msigm8Overlay>[]=[];const sixPrimitives:{series:ISeriesApi<any>;primitive:ReturnType<typeof sixPulsePanel>}[]=[];const sessionPrimitives:{series:ISeriesApi<any>;primitive:ReturnType<typeof sessionBackground>}[]=[];
  const tinted=new Map<number,string>();
  const levelPrimitives:ReturnType<typeof sixPulseLevelsOverlay>[]=[];
  const readoutHosts:CapitalPaneHost[]=[];
  const nextLines:typeof lineSets=[];
  const overlayValues:(number|null)[][]=[];
  const dividers=showDays&&tile.period.endsWith('m')&&(!isUS||tile.period==='5m');
  const marks=dividers||executions?chartMarks(filtered,drawingStep,executions,isUS):null;
  if(marks){
   if(dividers){
    const primitive=dayDividers(filtered,marks.separators,theme==='light');
    candle.attachPrimitive(primitive);
    sessionPrimitives.push({series:candle,primitive});
   }
   if(marks.groups.length&&executions&&box.current){
    const primitive=executionDots(box.current,filtered,marks.groups,executions,showExecution,overlayValues);
    candle.attachPrimitive(primitive);
    sessionPrimitives.push({series:candle,primitive});
   }
  }
  const positions:typeof panePositions.current=[];
  const paneReadoutPlans:{target:number;readout:PaneReadout}[]=[];
  let capitalIssueChanged=false;
  const capitalIds=new Set(capitalIndicators.map(ind=>ind.id));
  for(const [id,controller] of capitalControllers.current)if(!capitalIds.has(id)){controller.destroy();capitalControllers.current.delete(id)}
  if(!drawingsHidden){
   for(const item of drawings){const style=drawingStyle(item,'horizontal');if(!style.visible)continue;const selected=selectedDrawing?.kind==='horizontal'&&selectedDrawing.id===item.id;lines.push(candle.createPriceLine({price:item.price,color:style.color,lineWidth:(selected?Math.min(4,style.lineWidth+2):style.lineWidth) as 1|2|3|4,lineStyle:style.lineStyle,axisLabelVisible:true,title:`${selected?'✓ ':''}${drawingName(item.id)??'水平线 '+(drawings.indexOf(item)+1)}`}))}

   for(const fib of fibos){const style=drawingStyle(fib,'fib');if(!style.visible)continue;const selected=selectedDrawing?.kind==='fib'&&selectedDrawing.id===fib.id;for(const level of fibPrices(fib))lines.push(candle.createPriceLine({price:level.price,color:level.color,lineWidth:(selected?Math.min(4,style.lineWidth+2):style.lineWidth) as 1|2|3|4,lineStyle:style.lineStyle,axisLabelVisible:[0,.5,.618,1].includes(level.ratio),title:`${selected?'✓ ':''}Fib ${fibos.indexOf(fib)+1} ${(level.ratio*100).toFixed(1)}%`}))}
  }
  let pane=1;let indicatorIssue='';for(const {ind,extra} of panePlan){
   let values:Record<string,(number|null)[]>;
   let second:ReturnType<typeof secondLayer>|ReturnType<typeof independentLayer>|undefined;
   try{
   if(ind.name==='CHANLUN')continue;
   if(ind.name==='PRICE_GAP'){
    const overlay=gapOverlay(filtered,JSON.parse(ind.params));
    candle.attachPrimitive(overlay);
    tdxCleanup.push(()=>candle.detachPrimitive(overlay));
    continue;
   }
   if(ind.name==='ORB5')continue;
   if(isCapitalIndicator(ind.name)){
    const target=indicatorPane(ind)==='main'?0:pane++;
    if(target>0)positions.push({id:ind.id,target,strip:false});
    let controller=capitalControllers.current.get(ind.id);
    if(controller&&(controller.target!==target||controller.name!==ind.name)){controller.destroy();capitalControllers.current.delete(ind.id);controller=undefined}
    if(!controller){controller=createCapitalPane(chart,chartEngine,ind,target);capitalControllers.current.set(ind.id,controller)}
    if(controller.update(filtered,ind,latestCapitalResults.current[ind.id],tile.symbol,tile.period,priceBasis))capitalIssueChanged=true;
    readoutHosts.push(controller.host);continue;
   }
   const issue=inputIssue(filtered,ind.name,ind.params);
   if(issue)throw Error(issue);
   if(ind.name==='DER'){
    values={hist:hourlyEfficiency(filtered,parseInt(tile.period),Date.now()/1000)};
   }else if(extra){
    if(extra.independent){
     const frame=independentData[independentUrl(extra.options.large)];if(!frame)continue;
     if(frame.failed)indicatorIssue+='第二周期行情读取失败，正在重试。';
     if(!frame.bars.length)throw Error('暂无所选周期的 K 线');
     second=independentLayer(filtered,frame.bars,extra,tile.symbol.startsWith('US.'),theme==='light',Date.now()/1000,parseInt(tile.period));
    }else second=secondLayer(filtered,extra,tile.symbol.startsWith('US.'),theme==='light',Date.now()/1000,dailySeed?.url===dailyUrl?dailySeed.bars:undefined);
    values=second.plotted;
   }else if(ind.name==='PYTHON'){
    const result=pythonResults[ind.id];if(!result)continue;
    values=alignFormula(filtered,result);
   }else values=ind.name===resonanceName&&resonanceValues?resonanceValues:compute(filtered,ind.name==='KDJ_CANDLE'?'KDJ':ind.name,ind.params);
  }catch(e){indicatorIssue+=[indicatorIssue?'；':'',ind.title||ind.name,'：',e instanceof Error?e.message:String(e)].join('');continue}const overlay=!extra&&indicatorPane(ind)==='main';const target=overlay?0:pane++;
   const liveMinute=!replay&&ind.name==='MACD'&&tile.period.endsWith('m')&&latestBar&&barCloseTime(latestBar,parseInt(tile.period))>Date.now()/1000;
   const original=!extra&&ind.name==='MACD'?macdLayers(ind,filtered,values,JSON.parse(ind.params),theme==='light',filtered.length-(liveMinute?1:0)):null;
   const macd=second??original;
   const plotted:typeof values=macd?.plotted??values;
   const options=original&&target>0?macdDisplayOptions(editableParameters(ind.params)):null;
   const fy=options&&Object.values(options).some(Boolean)?fengyun(filtered,plotted,options,theme==='light',ind.colors):null;
   if(fy?.energy)plotted['量能']=fy.energy;
   const keys=Object.keys(plotted);
   const {columns:allColumns,order}=seriesPlan(ind,keys,tdxCatalog[ind.name]?.plots);
   const average=ind.name==='SMA'||ind.name==='EMA';
   const controls=!extra&&(average||['BOLL','KDJ','STOCH','DC'].includes(ind.name));
   const lines=controls?allColumns.filter(c=>!c.histogram&&plotted[c.key]).map(c=>({...c,values:plotted[c.key],hidden:ind.hiddenLines?.includes(c.key)??false})):[];
   if(lines.length&&lines.every(c=>c.hidden))lines[0].hidden=false;
   if(lines.length)nextLines.push({id:ind.id,lines,overlay:!!overlay});
   const hidden=new Set(lines.filter(c=>c.hidden).map(c=>c.key));
   const columns=allColumns.filter(c=>!hidden.has(c.key));
   if(target===0)for(const column of columns){
    if(!column.histogram&&plotted[column.key])overlayValues.push(plotted[column.key]);
   }
   const paneSignals=new Map<number,string[]>();
   if(target>0){
    positions.push({id:ind.id,target,strip:!!extra,compact:ind.name==='SIXPULSE',macd:!!fy&&layeredMacd});
    const current=paneHosts.current.get(ind.id);
    const element=current?.target===target?current.element:document.createElement('div');
    element.className='indicator-pane-readout';
    paneReadoutPlans.push({target,readout:{indicator:ind,values:plotted,columns,signals:paneSignals,element,detail:second?.detail,fy}});
   }
   if(!extra&&markDefinitions(ind.name).length){
    const {candles,arrows}=original?.marks??mainMarks(ind,filtered,values,JSON.parse(ind.params));
    for(const [i,{color}] of candles)tinted.set(i,color);
    if(ind.name==='MSIGM8'){
     const primitive=msigm8Overlay(filtered,values,ind.colors,new Set(arrows.map(a=>a.key)));
     candle.attachPrimitive(primitive);msigPrimitives.push(primitive);continue;
    }
    for(const {index:i,key,up,color} of arrows){
     const time=toTime(filtered[i].time);
     signalMarkers.push({id:`${ind.id}:${key}:${time}`,time,position:up?'belowBar':'aboveBar',shape:up?'arrowUp':'arrowDown',color});
    }
    if(ind.name==='KDJ_CANDLE')continue;
   }
   if(drawTdx(chart,chartEngine,filtered,ind,values,target,series,signalMarkers,tdxCleanup))continue;
   if(ind.name==='NINE'){
    for(const side of ['上涨计数','下跌计数'] as const){
     const color=selectedColor(ind.colors,side,indicatorDefaultColor('NINE',side));
     for(const {index,count} of nineTurnLabels(values[side])){
      const time=toTime(filtered[index].time);
      signalMarkers.push({id:`${ind.id}:${time}`,time,position:side==='上涨计数'?'aboveBar':'belowBar',
       shape:'circle',size:count===9?0.6:0,color,text:String(count)});
     }
    }
    continue;
   }
   if(ind.name==='SIXPULSE_SIGNAL'){
    const input=JSON.parse(ind.params);
    if(input.showLevels!==false){const primitive=sixPulseLevelsOverlay(filtered,input,candle.options().priceFormat.minMove,ind.colors);candle.attachPrimitive(primitive);levelPrimitives.push(primitive)}
    continue;
   }
   if(ind.name==='SIXPULSE'){
    const s=addIndicatorPlot(chart,chartEngine,false,{lineVisible:false,crosshairMarkerVisible:false,lastValueVisible:false,priceLineVisible:false,autoscaleInfoProvider:()=>({priceRange:{minValue:-.7,maxValue:8}}),priceFormat:{type:'custom',minMove:1,formatter:()=>''}},target);
    s.setData(filtered.map(b=>({time:toTime(b.time),value:3.5})));s.priceScale().applyOptions({autoScale:true,scaleMargins:{top:.04,bottom:.04}});
    const primitive=sixPulsePanel(filtered,values,ind.colors,JSON.parse(ind.params||'{}')??{},true);s.attachPrimitive(primitive);sixPrimitives.push({series:s,primitive});series.push(s);continue;
   }
   const boundedRange=target>0?indicatorPolicy(ind).bounds??undefined:undefined;
   order.forEach(idx=>{
    const label=keys[idx],arr=plotted[label];
    const plot=plotSettings(ind,label,idx,appearance,target>0,macd?.structure??false);
    if(plot.hidden||hidden.has(label))return;
    const addPlot=extra?.independent?addPackedPlot:addIndicatorPlot;
    const s:ISeriesApi<any>=addPlot(chart,chartEngine,plot.histogram,{
     ...plot.options,
     ...(fy?{lastValueVisible:false,...(label==='量能'?{color:fy.colors.energy,lineStyle:2,lineWidth:3,lineOutline:"#000000"}:{} )}:{}),
     ...(overlay&&lines.length>1?{lastValueVisible:false}:{}),
     ...(extra&&!plot.histogram?secondLineStyle(extra.params):{}),
     ...(boundedRange?{autoscaleInfoProvider:()=>({priceRange:boundedRange})}:{}),
    },target,plot.histogram?second?.opacity:undefined);
    if(ind.name==='DER')s.priceScale().applyOptions({scaleMargins:{top:0,bottom:0}});
    let comparison:ComparisonCaption|undefined;
    if(!extra&&ind.name==='MACD'&&label==='macd'&&target>0){
     const bands=measureBands.layer();
     s.attachPrimitive(bands);sessionPrimitives.push({series:s,primitive:bands});
    }
    if(!extra&&ind.name==='MACD'&&label==='macd'&&target>0&&chanParams!==undefined){
     const settings=editableParameters(chanParams);
     if(editableParameters(ind.params).chanComparison===true){
      if(fy&&layeredMacd)comparison={current:null};
      const primitive=chanComparison(()=>chanData.current,settings,comparison);
      s.attachPrimitive(primitive);sessionPrimitives.push({series:s,primitive});
     }
    }
    const showForecast=plot.volume&&forecastIndicators.has(ind.id);
    if(plot.volume)volumeSeries.current.push({series:s,colors:ind.colors,showForecast});
    if(target>0&&idx===order.find(j=>!hidden.has(keys[j]))&&(plan.sessions||dividers)){
     const primitive=dividers&&marks?dayDividers(filtered,marks.separators,theme==='light'):sessionBackground(filtered);
     s.attachPrimitive(primitive);
     sessionPrimitives.push({series:s,primitive});
    }
    const customLine=fy&&!plot.histogram&&(fy.fade||label==='量能');
    s.setData(plot.volume?volumeRows(filtered,appearance,ind.colors,showForecast?volumeTotal:undefined):
     second?second.data(plot,arr):customLine?fy.data(label):plotRows(plot,filtered,arr,values.direction));
    if(fy&&label==='macd'){
     const primitive=fengyunMarks(filtered,plotted,fy,original?.signals??[],target,layeredMacd,comparison);
     s.attachPrimitive(primitive);sessionPrimitives.push({series:s,primitive});
    }
    if(ind.name==='KDJ'&&label==='k'&&target>0){
     const params=JSON.parse(ind.params||'{}');
     if(params.showAdhesion!==false){
      const segments=kdjAdhesion(values,params.adhesionSpread??adhesionDefaults.spread,params.adhesionBars??adhesionDefaults.bars);
      if(segments.length){
       const primitive=adhesionBackground(segments,filtered,geometry);
       s.attachPrimitive(primitive);
       sessionPrimitives.push({series:s,primitive});
       const markers=adhesionSignals(segments,theme==='light').map(({index:first,last,text,marker}):SeriesMarker<Time>=>{
        for(let i=first;i<=last;i++)paneSignals.set(i,[text]);
        return {time:toTime(filtered[first].time),...marker};
       });
       macdMarkers.push(chartSignalMarkers(chart,chartEngine,s,markers));
      }
     }
    }
    if(macd?.signals&&label==='macd'){
     for(const {index:i,text} of macd.signals){
      paneSignals.set(i,[...(paneSignals.get(i)||[]),text]);
     }
     if(!fy){
      const markers=macd.signals.map(({index:i,marker}):SeriesMarker<Time>=>({time:toTime(filtered[i].time),...marker}));
      macdMarkers.push(chartSignalMarkers(chart,chartEngine,s,markers));
     }
    }
    series.push(s)})
  }
  if(tinted.size){
   const overlay=addMainCandles(chart,chartEngine,{lastValueVisible:false,priceLineVisible:false,wickVisible:appearance.showWicks,autoscaleInfoProvider:()=>null},0);
   overlay.setData(filtered.flatMap((bar,i)=>{
    const color=tinted.get(i);
    return color?[{time:toTime(bar.time),open:bar.open,high:bar.high,low:bar.low,close:bar.close,color,wickColor:color,borderColor:color}]:[];
   }));
   series.push(overlay);
  }
  // Refreshing indicator series briefly empties their panes. Keep the pane and its
  // user-adjusted height until the indicator layout itself removes it below.
  for(const p of chart.panes())p.setPreserveEmptyPane(true);
  sizeStrips(chart.panes(),panePositions.current,positions,chart.chartElement().clientHeight-30-positions.length);
  panePositions.current=positions;
  while(chart.panes().length>pane&&chart.panes().at(-1)?.getSeries().length===0)chart.removePane(chart.panes().length-1);
  const mounted=paneReadoutPlans.filter(({target})=>chart.panes()[target]?.getSeries().length);
  for(const [id,host] of paneHosts.current){
   if(!mounted.some(({readout})=>readout.element===host.element)){host.release();paneHosts.current.delete(id)}
  }
  for(const {target,readout} of mounted){
   if(!paneHosts.current.has(readout.indicator.id)){
    const release=mountPaneReadout(chart.panes()[target],readout.element);
    paneHosts.current.set(readout.indicator.id,{target,element:readout.element,release});
   }
  }
  setLineSets(nextLines);setPaneReadouts(mounted.map(plan=>plan.readout));
  setCapitalHosts(old=>!capitalIssueChanged&&old.length===readoutHosts.length&&old.every((h,i)=>h===readoutHosts[i])?old:readoutHosts);
  signalMarkers.sort((a,b)=>Number(a.time)-Number(b.time));
  const signalPlugin=signalMarkers.length?chartSignalMarkers(chart,chartEngine,candle,signalMarkers):null;
   if(!drawingsHidden)for(const trend of [...trends].sort((a,b)=>Number(!!zoneKind(b.id))-Number(!!zoneKind(a.id)))){const style=drawingStyle(trend,'trend');if(!style.visible||trend.points.length!==2)continue;const selected=selectedDrawing?.kind==='trend'&&selectedDrawing.id===trend.id;const shown=dragState.current?.id===trend.id?dragState.current.draft:trend;const primitive=trendExtension(geometry,shown,selected,time=>drawingTimeCoordinate(geometry,chart,time,barTimes,drawingStep));candle.attachPrimitive(primitive);primitives.push(primitive);trendVisuals.current.set(trend.id,primitive)}
  setFormulaError(indicatorIssue);
  chartGroup.ready(index,data.length>0);
  if(data.length&&fittedKey.current!==key){historyInteraction.current=false;chartGroup.defer(index);resetChartViewport(chart,data.length,geometry,tile.period);fittedKey.current=key}
  if(pendingHistoryJump.current){historyInteraction.current=false;chartGroup.defer(index);resetPriceScales(chart);const jump=pendingHistoryJump.current;pendingHistoryJump.current=null;chart.timeScale().setVisibleRange({from:toTime(jump.from),to:toTime(jump.to)})}
  return()=>{if(chartRef.current!==chart)return;volumeSeries.current=[];signalPlugin?.detach();for(const plugin of macdMarkers)plugin.detach();for(const cleanup of tdxCleanup)cleanup();for(const primitive of msigPrimitives)candle.detachPrimitive(primitive);for(const primitive of levelPrimitives)candle.detachPrimitive(primitive);for(const {series,primitive} of sixPrimitives)series.detachPrimitive(primitive);for(const {series,primitive} of sessionPrimitives)series.detachPrimitive(primitive);for(const primitive of primitives)candle.detachPrimitive(primitive);trendVisuals.current.clear();for(const line of lines)candle.removePriceLine(line);for(const s of series)chart.removeSeries(s)}
 },[layeredMacd,chanParams,executions,showDays,filtered,panePlan,periodUrls,independentData,dailyUrl,dailySeed,closedTick,pythonResults,drawings,trends,fibos,drawingsHidden,selectedDrawing,key,loadedKey,resonanceName,resonanceValues,theme,appearance.showWicks]);
 useEffect(()=>{
  if(loadedKey!==key)return;
  let issueChanged=false;
  for(const ind of capitalIndicators){
   const controller=capitalControllers.current.get(ind.id);
   if(controller?.update(filtered,ind,capitalResults[ind.id],tile.symbol,tile.period,priceBasis))issueChanged=true;
  }
  if(issueChanged)setCapitalHosts(old=>[...old]);
 },[capitalResults,filtered,capitalIndicators,loadedKey,key,priceBasis]);
 useEffect(()=>{
  const chart=chartRef.current,candle=candleRef.current;if(!chart||!candle||loadedKey!==key||!openingEnabled)return;
  const primitives:ReturnType<typeof openingRangeLines>[]=[];let issue='';
  if(opening.key===key&&opening.data?.status==='ready')for(const ind of openingIndicators)try{
   const primitive=openingRangeLines(opening.data,ind.params,ind.colors,time=>drawingTimeCoordinate(geometry,chart,time,barTimes,drawingStep),geometry);
   candle.attachPrimitive(primitive);primitives.push(primitive);
  }catch(e){issue=String(e)}
  setOpeningStyleError(issue);
  return()=>{if(chartRef.current===chart)for(const primitive of primitives)candle.detachPrimitive(primitive)};
 },[filtered,openingIndicators,opening,key,loadedKey,openingEnabled]);
 useEffect(()=>{
  const chart=chartRef.current,candle=candleRef.current;
  if(!chart||!candle||loadedKey!==key||drawingsHidden)return;
  const overlays=measures.filter(line=>line.visible!==false).map(line=>measureLine(geometry,line,selectedDrawing?.kind==='measure'&&line.id===selectedDrawing.id,timeToDrawingX,gridTimes,formatGridTime));
  if(trendStart&&measureAxis){
   measurePreview.current=measureLine(geometry,{id:'draft',axis:measureAxis,points:[trendStart,trendStart]},false,timeToDrawingX,gridTimes,formatGridTime);
   overlays.push(measurePreview.current);
  }
  for(const overlay of overlays)candle.attachPrimitive(overlay);
  return ()=>{measurePreview.current=null;if(chartRef.current===chart)for(const overlay of overlays)candle.detachPrimitive(overlay)};
 },[measures,selectedDrawing,trendStart,measureAxis,drawingsHidden,gridTimes,drawingStep,loadedKey,key]);
 useEffect(()=>{if(!selectedDrawing)return;const rows=selectedDrawing.kind==='horizontal'?drawings:selectedDrawing.kind==='trend'?trends:selectedDrawing.kind==='measure'?measures:fibos;if(!rows.some(row=>row.id===selectedDrawing.id))setSelectedDrawing(null)},[drawings,trends,fibos,measures,selectedDrawing]);
 useEffect(()=>{setHoverTime(null);setDrawingIssue('');setDraw('off');setAnchors([]);setTrendStart(null);setDrawingUndo(null);setSelectedDrawing(null);setHoveredDrawing(null);setDateTarget(fillHistory?.day||'');setHistoryNotice('')},[key]);
 useEffect(()=>{const escape=(event:KeyboardEvent)=>{if(event.key==='Escape'){cancelDrag.current();setDraw('off');setAnchors([]);setTrendStart(null);setSelectedDrawing(null);setHoveredDrawing(null)}};window.addEventListener('keydown',escape);return()=>window.removeEventListener('keydown',escape)},[]);
 const findDrawing=(p:any)=>{const candle=candleRef.current,chart=chartRef.current;return !candle||!chart||!p.point||drawingsHidden||(p.paneIndex!==undefined&&p.paneIndex!==0)?null:hitTestDrawing(geometry,p.point,drawings,trends,fibos,v=>candle.priceToCoordinate(v),timeToDrawingX,measures)};
 const zoneTool=draw in zoneNames?draw as ZoneKind:null;
 const magnetBars=useMemo(()=>new Map((magnet?filtered:[]).map(b=>[b.time,b])),[magnet,filtered]);
 const magnetPoint=(x:number,y:number)=>{
  const candle=candleRef.current,chart=chartRef.current;
  if(!magnet||!candle||!chart||loadedKey!==key)return null;
  const time=timeAtX(geometry,chart.timeScale(),x);
  const bar=typeof time==='number'?magnetBars.get(time):undefined;
  if(!bar)return null;
  const values=[bar.open,bar.high,bar.low,bar.close];
  const pixels=values.map(v=>candle.priceToCoordinate(v)??Infinity);
  const ptr=geometry.magnet_positions(4);
  new Float64Array(geometry.memory.buffer,ptr,4).set(pixels);
  const best=geometry.magnet_nearest(y);
  return Math.abs(best-y)<=12?{time:bar.time,price:values[pixels.indexOf(best)]}:null;
 };
 const actionAt=(point:{x:number;y:number},eventTime?:unknown,preview=false)=>{
  const chart=chartRef.current,candle=candleRef.current;
  if(!chart||!candle||draw==='off'||draw==='parallel'||draw==='penCompare')return null;
  const snapped=draw==='text'?null:magnetPoint(point.x,point.y);
  if(snapped)eventTime=snapped.time;
  const scale=chart.timeScale(),price=snapped?.price??candle.coordinateToPrice(point.y);
  if(draw==='text'){
   const t=typeof eventTime==='number'?eventTime:timeAtX(geometry,scale,point.x);
   return typeof t==='number'?drawingAction('text',price,t,null):null;
  }
  if(isPattern(draw)||measureAxis){
   if(!barTimes.length||loadedKey!==key)return null;
   const time=timeAtX(geometry,scale,point.x);
   const grid=typeof time!=='number'&&isPattern(draw)?{
    logical:indexAtX(geometry,scale,point.x),first:gridTimes[0],last:gridTimes[gridTimes.length-1],
    lastIndex:gridTimes.length-1,step:drawingStep
   }:undefined;
   return drawingAction(draw,price,typeof time==='number'?time:null,trendStart,anchors,grid,preview);
  }
  if(draw==='horizontal')return drawingAction(draw,price,null,null);
  if(typeof eventTime==='number')return drawingAction(draw,price,eventTime,trendStart);
  const samples=gridTimes.flatMap(time=>{const x=scale.timeToCoordinate(toTime(time));return x===null?[]:[{time,x}]});
  return drawingAction(draw,price,drawingTimeAtX(geometry,point.x,samples,drawingStep,scale.options().barSpacing),trendStart);
 };
 drawingHover.current=(p:any)=>{
  if(measurePreview.current&&measureAxis&&trendStart&&p.point&&(p.paneIndex??0)===0){
   const action=actionAt(p.point,undefined,true);
   if(action?.action==='measure')measurePreview.current.update(action.points);
  }
  const next=draw==='off'?findDrawing(p):null;setHoveredDrawing(old=>old?.id===next?.id&&old?.kind===next?.kind?old:next)};
 function finishPattern(tool:Pattern,points:TrendPoint[]){
  const id=newDrawingId();
  const segments=patternSegments(tool,points).map((pair,i)=>({id:id+'-'+tool+'-'+i,points:pair,...drawingStyle({},'trend')}));
  const next=[...trends,...segments];
  if(!edits.save('trend',next,true))return;
  setAnchors([]);setDraw('off');
 }
 useEffect(()=>{
  const candle=candleRef.current,chart=chartRef.current;
  if(!candle||!chart||(!isPattern(draw)&&draw!=='parallel')||loadedKey!==key||!anchors.length)return;
  const paths=draw==='parallel'?(anchors.length===2?[anchors]:[]):patternSegments(draw,anchors);
  if(!paths.length)paths.push([anchors[0],anchors[0]]);
  const preview=paths.map(points=>trendExtension(geometry,{id:'pattern-preview',points,color:'#72a8ed'},true,time=>drawingTimeCoordinate(geometry,chart,time,barTimes,drawingStep)));
  for(const item of preview)candle.attachPrimitive(item);
  return ()=>{if(chartRef.current===chart)for(const item of preview)candle.detachPrimitive(item)};
 },[anchors,draw,key,loadedKey,barTimes,drawingStep]);
 const drawingClick=useRef<(p:any)=>void>(()=>{}),drawingPointerStart=useRef<{x:number;y:number}|null>(null);
 drawingClick.current=(p:any)=>{
  const candle=candleRef.current,chart=chartRef.current;if(performance.now()<suppressDrawingClick.current||dragState.current||!candle||!chart||!p.point||(p.paneIndex!==undefined&&p.paneIndex!==0))return;
  if(draw==='off'){
   const points=[chanPrimitive.current,...archiveLayers.current].flatMap(layer=>layer?.inspect(p.point!)??[]);
   if(points?.length){setChanPoints(points);return}
   setSelectedDrawing(findDrawing(p));return
  }
  if(!pointerKernel.inside_chart(p.point.x,p.point.y,chart.paneSize().width,chart.panes()[0].getHeight()))return;
  if(draw==='penCompare'){
   // Chart subscriptions and the DOM both report a tap. Consume only the
   // captured canvas click so a single endpoint cannot start the next pen.
   if(!p.canvasTap)return;
   const pen=[chanPrimitive.current,...archiveLayers.current].map(layer=>layer?.pickPen(p.point)).find(Boolean);
   const time=timeAtX(geometry,chart.timeScale(),p.point.x);
   penPicker.current?.pick(pen??null,typeof time==='number'?time:null,candle.coordinateToPrice(p.point.y));
   return;
  }
  if(draw==='parallel'){
   const t=typeof p.time==='number'?p.time:timeAtX(geometry,chart.timeScale(),p.point.x);
   const price=magnetPoint(p.point.x,p.point.y)?.price??candle.coordinateToPrice(p.point.y);
   if(!t||price===null||price<=0)return;
   if(anchors.length<2){
    if(anchors[0]?.time===t){setDrawingIssue('请在另一根 K 线上选择方向点');return}
    setDrawingIssue('');setAnchors([...anchors,{time:t,price}]);return;
   }
   const [a,b]=anchors,coord=(v:TrendPoint)=>drawingTimeCoordinate(geometry,chart,v.time,barTimes,drawingStep);
   const x1=coord(a),x2=coord(b);
   if(x1===null||x2===null||x1===x2)return;
   const offset=Number((price-a.price-(b.price-a.price)*(p.point.x-x1)/(x2-x1)).toPrecision(8));
   if(!Number.isFinite(offset)||!offset||Math.min(a.price,b.price)+offset<=0){setDrawingIssue('请选择有效通道宽度');return}
   const id='parallel.'+String(offset).replace('+','').replace('.','_')+'.'+newDrawingId();
   if(!edits.save('trend',[...trends,{id,points:anchors,extend:'none',...drawingStyle({color:'#8d73e5'},'trend')}],true))return;
   setSelectedDrawing({kind:'trend',id});setDrawingIssue('');setAnchors([]);setDraw('off');return;
  }
  const action=actionAt(p.point,p.time);
  if(!action)return;
  if(action.action==='issue'){setDrawingIssue(action.message);return}
  if(action.action==='anchor'){
   const next=[...anchors,action.point];setDrawingIssue('');
   if(action.finish&&isPattern(draw))finishPattern(draw,next);else setAnchors(next);
   return;
  }
  if(draw==='text'&&action.action==='start'){
   const text=window.prompt('输入文字标注（最多 60 字节，约 20 个汉字）');
   if(!text?.trim())return;
   const id=noteId(newDrawingId(),text);
   if(!id){setDrawingIssue('标注过长，请缩短后重试');return}
   const point=action.point;
   saveTrends([...trends,{id,points:[point,{...point,time:point.time+1}],extend:'none',...drawingStyle({color:'#387bd6'},'trend')}]);
   setSelectedDrawing({kind:'trend',id});setDrawingIssue('');setDraw('off');return;
  }
  if(action.action==='start'){setTrendStart(action.point);return}
  const style=zoneStyle(draw),id=style.prefix+newDrawingId();
  switch(action.action){
   case 'measure':saveMeasures([...measures,{id,axis:action.axis,points:action.points,...drawingStyle({},'measure')}]);break;
   case 'horizontal':saveHorizontal([...drawings,{id,price:action.price,...drawingStyle({},'horizontal')}]);break;
   case 'fib':saveFibos([...fibos,{id,points:action.points,...drawingStyle({},'fib')}]);break;
   case 'trend':saveTrends([...trends,{id,points:action.points,extend:'none',...drawingStyle({color:style.color},'trend')}]);break;
  }
  setSelectedDrawing({kind:action.action,id});setTrendStart(null);setDraw('off');
 };
 useEffect(()=>{const chart=chartRef.current;if(!chart)return;const handler=(p:any)=>drawingClick.current(p);chart.subscribeClick(handler);return()=>chart.unsubscribeClick(handler)},[index]);
 useEffect(()=>{const candle=candleRef.current,chart=chartRef.current;if(!candle||priceBasis==='hfq')return;const lines=depthLines.map(l=>candle.createPriceLine({price:l.price,color:l.side==='buy'?'#42d4a3':'#ff718b',lineWidth:2,lineStyle:l.cached?2:0,axisLabelVisible:true,title:`${l.cached?'缓存':'当前'}挂${l.side==='buy'?'买':'卖'} ${new Intl.NumberFormat('en-US',{notation:'compact',maximumFractionDigits:1}).format(l.qty)}股`}));return()=>{if(chartRef.current===chart)for(const line of lines)candle.removePriceLine(line)}},[depthLines,key,priceBasis]);
 const stopTrendDrag=(commit:boolean)=>{
  const state=dragState.current;if(!state)return;dragState.current=null;suppressDrawingClick.current=performance.now()+350;
  const chart=chartRef.current;if(chart){chart.applyOptions({handleScroll:state.scroll,handleScale:state.scale});chart.priceScale('right').applyOptions({autoScale:state.autoScale});}
  if(box.current?.hasPointerCapture(state.pointerId))box.current.releasePointerCapture(state.pointerId);
  setDraggingTrend(false);setHoveredHandle(false);
  const a=state.original.points[state.index],b=state.draft.points[state.index];
  if(pointerKernel.drag_end(state.handle,commit,a.time,a.price,b.time,b.price)){saveTrends(trends.map(line=>line.id===state.id?{...line,points:state.draft.points}:line))}
  else trendVisuals.current.get(state.id)?.updateDrawing(state.original);
 };
 cancelDrag.current=()=>stopTrendDrag(false);
 useEffect(()=>{const cancel=()=>cancelDrag.current();window.addEventListener('blur',cancel);return()=>{window.removeEventListener('blur',cancel);cancel()}},[]);
 useEffect(()=>()=>cancelDrag.current(),[key]);
 useEffect(()=>{if(drawingsHidden||draw!=='off'||selectedDrawing?.kind!=='trend'||selectedDrawing.id!==dragState.current?.id)cancelDrag.current()},[drawingsHidden,draw,selectedDrawing?.id]);
 const selectedTrend=selectedDrawing?.kind==='trend'?trends.find(v=>v.id===selectedDrawing.id&&v.visible!==false):undefined;
 const pointerPoint=(event:ReactPointerEvent<HTMLDivElement>)=>{const rect=event.currentTarget.getBoundingClientRect();return {x:event.clientX-rect.left,y:event.clientY-rect.top}};
 const startTrendDrag=(event:ReactPointerEvent<HTMLDivElement>)=>{
  if((event.target as Element).closest('.execution-dot'))return;
  if(event.button===0)drawingPointerStart.current={x:event.clientX,y:event.clientY};
  if(event.button!==0||draw!=='off'||drawingsHidden||!selectedTrend||dragState.current)return;
  const chart=chartRef.current,candle=candleRef.current;if(!chart||!candle)return;
  const point=pointerPoint(event),height=chart.panes()[0]?.getHeight()||0,width=chart.paneSize().width;if(!pointerKernel.inside_chart(point.x,point.y,width,height))return;
  const index=hitTestTrendEndpoint(geometry,point,selectedTrend,v=>candle.priceToCoordinate(v),timeToDrawingX);if(index===null||textNote(selectedTrend.id))return;
  const samples=gridTimes.flatMap(time=>{const x=chart.timeScale().timeToCoordinate(toTime(time));return x===null?[]:[{time,x}]});if(!samples.length)return;
  event.preventDefault();event.stopPropagation();onActivate();historyInteraction.current=false;
  const options=chart.options();dragState.current={id:selectedTrend.id,index,pointerId:event.pointerId,original:selectedTrend,draft:selectedTrend,samples,step:drawingStep,spacing:chart.timeScale().options().barSpacing,scroll:JSON.parse(JSON.stringify(options.handleScroll)),scale:JSON.parse(JSON.stringify(options.handleScale)),autoScale:chart.priceScale('right').options().autoScale,handle:pointerKernel.drag_begin(event.pointerId,point.x,point.y)};
  chart.applyOptions({handleScroll:false,handleScale:false});chart.priceScale('right').applyOptions({autoScale:false});event.currentTarget.setPointerCapture(event.pointerId);setDraggingTrend(true);
 };
 const moveTrendDrag=(event:ReactPointerEvent<HTMLDivElement>)=>{
  const state=dragState.current,chart=chartRef.current,candle=candleRef.current,point=pointerPoint(event);
  if(!state){setHoveredHandle(Boolean(selectedTrend&&draw==='off'&&!drawingsHidden&&candle&&chart&&pointerKernel.inside_chart(point.x,point.y,chart.paneSize().width,chart.panes()[0]?.getHeight()||0)&&hitTestTrendEndpoint(geometry,point,selectedTrend,v=>candle.priceToCoordinate(v),timeToDrawingX)!==null));return}
  if(!chart||!candle||!pointerKernel.drag_move(state.handle,event.pointerId,point.x,point.y,chart.paneSize().width,chart.panes()[0]?.getHeight()||0))return;
  event.preventDefault();event.stopPropagation();
  const x=pointerKernel.drag_coord(state.handle,false),y=pointerKernel.drag_coord(state.handle,true);
  const time=drawingTimeAtX(geometry,x,state.samples,state.step,state.spacing),raw=candle.coordinateToPrice(y);if(time===null||raw===null)return;
  const price=Number(Number(raw).toFixed(Number(raw)>=1?2:4));state.draft=moveTrendEndpoint(geometry,state.original,state.index,magnetPoint(x,y)??{time,price});trendVisuals.current.get(state.id)?.updateDrawing(state.draft);
 };
 const endTrendDrag=(event:ReactPointerEvent<HTMLDivElement>,commit:boolean)=>{if(dragState.current?.pointerId!==event.pointerId)return;event.preventDefault();event.stopPropagation();stopTrendDrag(commit)};
 const createDrawingFromClick=(event:React.MouseEvent<HTMLDivElement>)=>{if(draw==='off'||(event.target as Element).closest('.execution-dot'))return;event.preventDefault();event.stopPropagation();const start=drawingPointerStart.current;if(start&&!pointerKernel.drawing_tap(event.clientX-start.x,event.clientY-start.y))return;const rect=event.currentTarget.getBoundingClientRect();drawingClick.current({canvasTap:true,point:{x:event.clientX-rect.left,y:event.clientY-rect.top},paneIndex:0})};
 const change=snapshot?.change_percent??null;
 const {hoverIndex,projected,quoteIndex,quoteChange}=feedModel.readout(filtered,hoverTime,loadedKey===key);
 const quoteBar=filtered[quoteIndex];
 const canFinish=useMemo(()=>isPattern(draw)&&canFinishPattern(draw,anchors.length),[draw,anchors.length]);
 const hint=draw==='penCompare'?'':draw==='parallel'?['点击通道起点','点击方向点','点击另一侧确定宽度'][anchors.length]:draw==='text'?'点击 K 线位置输入文字':zoneTool?(trendStart?'点击另一个对角点':'点击区间起点'):isPattern(draw)?'第 '+(anchors.length+1)+' 点 · '+anchorHint(draw,anchors.length):draw==='off'?'':draw==='horizontal'?'点击价格':!trendStart?'点击起点':'点击终点';
 const candleReadout=<div className="candle-readout" role="group" aria-label={projected?'预测时间格':hoverIndex>=0?'所指 K 线行情':'最新 K 线行情'}>

  {projected&&<time>{typeof hoverTime==='number'?'预计 '+formatGridTime(hoverTime):forecast.issue}</time>}
  {!projected&&<time>{quoteBar?.trade_date??'—'}{quoteBar&&!isLongPeriod(tile.period)&&' '+displayTime.clock.format(quoteBar.time*1000)}</time>}
  <span>开 <b>{quoteBar?.open.toFixed(digits)??'—'}</b></span>
  <span>高 <b>{quoteBar?.high.toFixed(digits)??'—'}</b></span>
  <span>低 <b>{quoteBar?.low.toFixed(digits)??'—'}</b></span>
  <span>收 <b>{quoteBar?.close.toFixed(digits)??'—'}</b></span>
  <span title="相对上一根 K 线收盘价的涨跌幅">单根涨跌 <b style={{color:quoteChange?quoteChange>0?appearance.upColor:appearance.downColor:undefined}}>{quoteChange===null?'—':`${quoteChange>0?'+':''}${quoteChange.toFixed(2)}%`}</b></span>
  {showFills&&(tile.period==='1w'||tile.period==='1mo'||fillHistory?.contract)&&<span>成交标注适用于正股和 ETF 分钟线、日线</span>}
  {(chanError||archiveIssue)&&<span role="status">{chanError||archiveIssue}</span>}
  {fillError&&<span role="status">{fillError}</span>}
  <div className="chart-line-readout">{lineSets.filter(group=>group.overlay).map(group=>group.lines.filter(line=>!line.hidden).map(line=>{
   const value=line.values[quoteIndex];
   return <span className="chart-line-value" key={group.id+':'+line.key}><i style={{background:line.color}}/>{line.label} <b>{value==null||!Number.isFinite(value)?'—':value.toFixed(digits)}</b></span>;
  }))}</div>
  {hint&&<span role="status" className="draw-instruction">{hint} · Esc 取消</span>}{isPattern(draw)&&canFinish&&<button onClick={()=>finishPattern(draw,anchors)}>完成形态</button>}
 </div>;
 const resetView=()=>{const chart=chartRef.current;if(!chart||loadedKey!==key)return;historyInteraction.current=false;chartGroup.defer(index);resetChartViewport(chart,filtered.length,geometry,tile.period)};
 const locateResonance=()=>{
  if(!resonanceBar||loadedKey!==key)return;
  const from=Math.max(0,resonanceIndex-25);
  historyInteraction.current=true;
  chartRef.current?.timeScale().setVisibleLogicalRange({from,to:Math.min(filtered.length+3,Math.max(resonanceIndex+10,from+35))});
 };
 const resonanceInfo=resonanceUnavailable?<div className="chart-resonance-info">主力共振仅用于个股价量分析，此标的暂不显示。</div>:resonanceName?<div className="chart-resonance-info" aria-label="主力共振图例">
  <strong>主力共振 · 不复权</strong>
  {route.mainSignal&&<span><i style={{background:resonanceColors.strong}}/>金线＝动能 · 金点＝放量突破</span>}
  {route.paneSignal&&<>
   <span><i style={{background:resonanceColors.below}}/>低于 0%</span><span><i style={{background:resonanceColors.neutral}}/>0–5%</span><span><i style={{background:resonanceColors.strong}}/>超过 5%</span>
  </>}
  <span><i style={{background:resonanceColors.buy}}/>共振买点</span>
  {resonanceBar?<button type="button" onClick={locateResonance}>定位最近买点 · {resonanceBar.trade_date}{!isLongPeriod(tile.period)&&` ${((isUS?etClock:cnClock).format(resonanceBar.time*1000))}`}</button>:<span>{resonanceValues?.['共振'].includes(0)?'已载入 K 线暂无共振':'等待有效量价数据'}</span>}
 </div>:null;
 const toolsList={off:'选择',horizontal:'水平线',trend:'趋势线',parallel:'平行通道',text:'文字标注',...zoneNames,fib:'斐波那契',measureTime:'水平测量',measurePrice:'垂直测量',penCompare:'区间力度对比',...patternNames} as const;
 const watchedLine=selectedDrawing?.kind==='horizontal'?drawings.find(l=>l.id===selectedDrawing.id):
  selectedTrend&&!textNote(selectedTrend.id)&&!zoneKind(selectedTrend.id)&&!channelOffset(selectedTrend.id)?selectedTrend:undefined;
 const toolButtons=(keys:(keyof typeof toolsList)[])=>keys.map(tool=><button key={tool} aria-pressed={draw===tool} onClick={()=>startTool(tool)}>{toolsList[tool]}</button>);
 const startTool=(tool:typeof draw)=>{
  setDraw(tool);setAnchors([]);setDrawingIssue('');setTrendStart(null);setSelectedDrawing(null);
  if(tool!=='off')onDrawingsHidden(false);
 };
 const copyDrawing=()=>{
  const clip=copyDrawingRow(drawingSnapshot,selectedDrawing,tile.symbol);
  if(!clip)return false;
  setDrawingClipboard(clip);
  return true;
 };
 const pasteDrawing=()=>{
  const paste=pasteDrawingRow(drawingSnapshot,drawingClipboard,tile.symbol,candleRef.current,loadedKey===key,newDrawingId,setDrawingIssue);
  if(!paste)return false;
  edits.save(paste.selection.kind,paste.rows);
  setDrawingClipboard(paste.clipboard);onDrawingsHidden(false);setDraw('off');setSelectedDrawing(paste.selection);
  return true;
 };
 const undoDrawing=()=>edits.undo(drawingUndo);
 const onDrawingKey=(e:React.KeyboardEvent)=>{
  const target=e.target as HTMLElement;
  if(!active||e.defaultPrevented||e.altKey||e.shiftKey||e.nativeEvent.isComposing||target.closest('input,textarea,select,[contenteditable]:not([contenteditable=false]),[role=dialog]'))return;
  if(e.ctrlKey||e.metaKey){
   if(window.getSelection()?.toString())return;
   const key=e.key.toLowerCase();
   if((key==='c'&&copyDrawing())||(key==='v'&&!e.repeat&&pasteDrawing()))e.preventDefault();
  }else if(selectedDrawing&&(e.key==='Delete'||e.key==='Backspace')){
   e.preventDefault();if(!e.repeat)deleteSelectedDrawing();
  }
 };

 const dateControl=<form className="chart-date-jump" aria-label="历史日期定位" onSubmit={e=>{e.preventDefault();if(dateTarget&&!loadingOlder)void jumpToDate()}}>
  <input type="date" aria-label="定位日期" value={dateTarget} onChange={e=>setDateTarget(e.target.value)}/>
  <button type="submit" disabled={!dateTarget||loadingOlder||loadedKey!==key}>{loadingOlder?'定位中':'定位'}</button>
 </form>;
 const tools=<div className="compact-chart-tools" role="toolbar" aria-label="图表工具">
  <ChartMenu icon={<PenLine/>} label={draw==='off'?'画线':toolsList[draw]} active={draw!=='off'}>
   {toolButtons(['off'])}
   <button aria-pressed={magnet} title="靠近 K 线时吸附开高低收" onClick={()=>{snap(!magnet);try{localStorage.setItem('drawing-magnet',magnet?'off':'on')}catch{}}}>磁吸 · {magnet?'开':'关'}</button>
   {toolButtons(['horizontal','trend'])}
   <button disabled={!watchedLine||!!fillHistory?.contract} title="选中一条水平线或趋势线后设置" onClick={()=>watchOpen(true)}>画线提醒</button>
   {toolButtons(['text'])}
   <strong className="drawing-section">测量与计划</strong>
   {toolButtons(['measureTime','measurePrice','penCompare'])}
   <button disabled={!filtered.length||!!fillHistory?.contract} onClick={()=>riskOpen(true)}>风险收益</button>
   {toolButtons(['fib'])}
   <strong className="drawing-section">区间与形态</strong>
   {toolButtons(['parallel','center','band','channel',...Object.keys(patternNames) as (keyof typeof patternNames)[]])}
   <strong className="drawing-section">管理</strong>
   <button disabled={!selectedDrawing} onClick={()=>setEditorRequest(n=>n+1)}>编辑选中画线</button>
   <button disabled={!selectedDrawing} onClick={copyDrawing}>复制 <kbd>Ctrl+C</kbd></button>
   <button disabled={drawingClipboard?.symbol!==tile.symbol} onClick={pasteDrawing}>粘贴 <kbd>Ctrl+V</kbd></button>
   <button disabled={!selectedDrawing} onClick={deleteSelectedDrawing}>删除 <kbd>Del</kbd></button>
   <button disabled={!drawingUndo} onClick={undoDrawing}>撤销</button>
  </ChartMenu>
  {watchedLine&&!simulation&&<button disabled={!!fillHistory?.contract} onClick={()=>watchOpen(true)} title="设置选中画线的突破提醒" aria-label="选中画线提醒"><Bell/><span>画线提醒</span></button>}
  <DrawingsPanel onWatch={watchedLine&&!simulation&&!fillHistory?.contract?()=>watchOpen(true):undefined} groupView={folders} onGroup={action=>{onGroup(action);if(action.op==='delete'){setDrawingUndo(null);setSelectedDrawing(null)}}} onClear={()=>{onClearLines();setDrawingUndo(null);setSelectedDrawing(null);setHoveredDrawing(null)}} period={tile.period} hidden={drawingsHidden} onHidden={toggleAllDrawings} selected={selectedDrawing} onSelect={setSelectedDrawing} editorRequest={editorRequest} measures={measures} onMeasures={saveMeasures} barTimes={gridTimes} formatTime={formatGridTime} horizontal={drawings} trends={trends} fibos={fibos} onHorizontal={saveHorizontal} onTrends={saveTrends} onFibos={saveFibos}/>
  <QuickIndicators onLines={onLines} lineSets={lineSets} move={onPaneMove} indicators={indicators} index={index} period={tile.period} symbol={tile.symbol} onToggle={onIndicatorToggle}/>
  <ChartMenu icon={<PanelsTopLeft/>} label="视图">
   <button disabled={!!fillHistory} aria-pressed={!fillHistory&&!tile.adjustment} onClick={()=>onBasis(undefined)}>价格口径 · 自动{needsRaw?'（主力共振使用不复权）':''}</button>
   <button disabled={!!fillHistory} aria-pressed={!!fillHistory||tile.adjustment==='none'} onClick={()=>onBasis('none')}>价格口径 · 固定不复权</button>
   <button disabled={fillHistory?.contract} onClick={()=>{if(fillHistory){onFillHistory(undefined);return}setHistoryNotice('');setDateTarget('');window.dispatchEvent(new CustomEvent('market-return-live',{detail:index}))}}>返回实时</button>
   <button disabled={loadedKey!==key||!filtered.length} onClick={resetView}>重置视图</button>
   <button aria-pressed={showExtremes} onClick={()=>{const value=!showExtremes;setShowExtremes(value);try{localStorage.setItem('chart-visible-extremes',value?'on':'off')}catch{}}}>区间高低</button>
  </ChartMenu>
  {!isUS&&!replay&&<button type="button" title="重要事件" aria-label="重要事件" aria-pressed={newsOn} onClick={()=>{toggleNews(!newsOn);try{localStorage.setItem('chart-news-events',newsOn?'off':'on')}catch{}}}><CalendarDays/><span>重要事件</span></button>}
  <button type="button" disabled={fillHistory?.contract} onClick={()=>setShowPlan(true)} title="交易计划" aria-label="交易计划"><ClipboardList/><span>交易计划</span></button>
  <button type="button" disabled={fillHistory?.contract} onClick={()=>onWatch(tile)} title="盯盘" aria-label="盯盘"><Radio/><span>盯盘</span></button>
  <button type="button" disabled={fillHistory?.contract} className="chart-analysis-tool" aria-haspopup="dialog" onClick={()=>onAnalysis({...tile,adjustment:raw?'none':undefined},mode)} title="AI分析" aria-label="AI分析"><Sparkles/><span>AI分析</span></button>
 </div>;
 return <div className={`chart-card ${capitalIndicators.length?'has-capital':''} ${active?'selected':''}`} tabIndex={0} onFocus={onActivate} onKeyDown={onDrawingKey} onMouseDown={e=>{onActivate();if(box.current?.contains(e.target as Node))e.currentTarget.focus({preventScroll:true})}}><div className="chart-head" onDoubleClick={e=>{if(!(e.target as Element).closest("button,summary,input,select"))zoom?.()}}>
  <div className="instrument-quote"><div className="instrument-summary">
   <div className="instrument-name"><strong>{chartName}</strong>{chartName!==tile.symbol&&chartName!==tile.symbol.replace('US.','')&&<span>{tile.symbol}</span>}</div>
   <div className="instrument-meta" title={feed.description}>
    <span>{isUS?'美股':'沪深 A 股'}</span><span>{periodLabel(tile.period)}</span>{feed.basis&&<span>{feed.basis}</span>}
    {active&&<span className="multi-chart-active">当前图</span>}
   </div>
   {feed.notice&&<small className="instrument-notice">{feed.notice}</small>}
   {stale&&<span className="warning">NAS 缓存 · 未同步最新行情{cacheSyncTime>0?' · 上次同步 '+new Date(cacheSyncTime*1000).toLocaleString('zh-CN'):''}</span>}
  </div><div className="quote" aria-label={simulation?'模拟报价':snapshot?.price==null?'暂无报价':cachedQuote?'缓存报价':'行情快照'} title={snapshot?.update_time}>{!simulation&&<small className="quote-freshness">{snapshot?.price==null?'暂无报价':cachedQuote?'缓存报价':'快照'}{snapshot?.update_time&&snapshot.price!=null&&' · '+snapshot.update_time.replace(/^\d{4}-/,'').replace('T',' ').slice(0,14)}</small>}<strong className={change===null?'':change>=0?'up':'down'}>{priceText(replay?.at(-1)?.close??snapshot?.price??null,isUS?'US':'CN',digits)}</strong><span className={change===null?'':change>=0?'up':'down'}>{percent(change)}</span></div></div>{active&&!simulation&&(toolsHost?createPortal(tools,toolsHost):tools)}</div>{active&&dateHost&&createPortal(dateControl,dateHost)}{active&&streamHost&&createPortal(<span id="active-chart-stream" className="stream-link" role="img" aria-label={live?'图表行情已连接':'图表行情未实时连接'} title={live?'实时订阅成功':'实时行情未连接；可能正在重试或等待权限'}>{live?<Wifi size={14} className="up"/>:<WifiOff size={14} className="down"/>}</span>,streamHost)}{isUS&&priceBasis==='hfq'&&depthLines.length>0&&<span className="warning">盘口使用实际报价，后复权图隐藏盘口价格线</span>}{!simulation&&isUS&&!fillHistory?.contract&&<DepthPanel symbol={tile.symbol} onLines={setDepthLines} settingsHost={depthHost}/>}
 {draw==='penCompare'&&loadedKey===key&&candleRef.current&&<PenMeasure key={key} ref={penPicker} canvas={box.current} chart={chartRef.current} bands={measureBands} series={candleRef.current} bars={filtered} auto={chanEnabled&&chanOptions.pens!==false&&!history} us={isUS} close={()=>setDraw('off')}/>}
 {chanPoints.length>0&&<ChanPointDialog points={chanPoints} symbol={tile.symbol} period={tile.period} close={()=>setChanPoints([])}/>}
{showWatch&&watchedLine&&<Suspense fallback={null}><LineWatchDialog key={tile.symbol+tile.period+watchedLine.id} line={watchedLine} symbol={tile.symbol} period={tile.period} bars={filtered} restricted={!!raw||loadedKey!==key||('points' in watchedLine&&isUS&&plan.mode!=='regular')} close={()=>watchOpen(false)}/></Suspense>}
{showRisk&&<Suspense fallback={null}><RiskMeasure symbol={tile.symbol} price={watchedLine&&'price' in watchedLine?watchedLine.price:filtered.at(-1)?.close??0} close={()=>riskOpen(false)} apply={d=>{measure(d);riskOpen(false);setShowPlan(true)}}/></Suspense>}
{showPlan&&<Suspense fallback={<p role="status">正在打开交易计划…</p>}><ChartPlanDialog market={isUS?'US':'CN'} symbol={tile.symbol} period={tile.period} mode={mode} indicators={activeIndicators} bars={filtered} stockName={stockName} measured={measurement} onClose={()=>{setShowPlan(false);measure(undefined)}}/></Suspense>}{resonanceInfo}{paneReadouts.map(readout=>createPortal(<>{grip(readout.indicator.id)}<IndicatorReadout layered={layeredMacd} toggleLayers={toggleMacdLayers} simulation={simulation} readout={readout} index={quoteIndex} title={readout.indicator.title||indicatorLabels[readout.indicator.name]||readout.indicator.name}/></>,readout.element,readout.indicator.id))}{capitalHosts.map(host=>{const ind=capitalIndicators.find(ind=>ind.id===host.id);return ind?createPortal(<>{grip(host.id)}<CapitalReadout indicator={ind} result={capitalResults[ind.id]} symbol={tile.symbol} bars={filtered} period={tile.period} hoverIndex={hoverTime===null?null:hoverIndex} issue={host.issue}/></>,host.element,host.id):null})}{(drawingIssue||error||formulaError||pythonError||(openingEnabled&&(openingStyleError||(opening.key===key&&opening.error))))&&<div className="chart-error"><Issue message={[drawingIssue,error,formulaError,pythonError,openingEnabled&&(openingStyleError||opening.error)].filter(Boolean).join('；')} hint="图表数据读取失败，请检查行情服务后重试。"/>{error&&retryBars.current&&<button type="button" onClick={()=>retryBars.current?.()}>重试行情</button>}</div>}{executionDetail&&(showFills||showOptions)&&<ExecutionDetails value={executionDetail} symbol={tile.symbol} onClose={()=>showExecution(null)}/>}<div className="chart-pane-scroll" tabIndex={separateCount?0:undefined} aria-label={separateCount?'行情图与指标副图，可上下滚动':undefined}>{candleReadout}{newsOn&&!isUS&&!replay&&<NewsEvents key={key} target={newsTarget} chart={chartRef} bars={filtered} symbol={tile.symbol}/>}<div title={hint?`${toolsList[draw]} · ${hint} · Esc 取消`:selectedDrawing?`已选 ${drawingLabel(selectedDrawing)}`:undefined} className={`chart-canvas ${draw!=='off'?'drawing-mode':hoveredDrawing?'drawing-hit':''} ${draggingTrend?'trend-dragging':hoveredHandle?'trend-handle-hover':''}`} ref={box} style={separateCount?{minHeight:minChartHeight}:undefined} onClickCapture={createDrawingFromClick} onPointerDownCapture={startTrendDrag} onPointerMoveCapture={moveTrendDrag} onPointerUpCapture={e=>endTrendDrag(e,true)} onPointerCancelCapture={e=>endTrendDrag(e,false)} onLostPointerCapture={()=>{if(dragState.current)cancelDrag.current()}} onPointerLeave={()=>{setHoverTime(null);setHoveredDrawing(null);setHoveredHandle(false)}} onPointerDown={()=>{historyInteraction.current=true}} onWheel={()=>{historyInteraction.current=true}}/></div><div className="chart-foot"><span>{replay?'模拟回放':'NAS 缓存'} · {filtered.length} 根 K 线{live?' · 实时更新中':''}</span><button className="older-button" disabled={!hasMore||loadingOlder||historyCursor===null} onClick={()=>void readHistory(true)}>{loadingOlder?'加载中…':hasMore?'← 更早 K 线':'已到历史保留范围'}</button><span>{historyError||historyNotice||(openingEnabled&&opening.key===key&&opening.data?.message)}</span></div></div>
}
type Market = 'US' | 'CN';
type WatchGroup = {id:string; name:string; symbols:string[]};
type MarketWorkspace = {
  chanCatalogVersion?:number;
  drawingFolders?:Record<string,Folder[]>;
  chartAppearance:CandleAppearance;groups:WatchGroup[]; selectedGroupId:string; layout:number; mode:Mode; tiles:Tile[];
  indicators:Indicator[]; drawings:Record<string,HorizontalDrawing[]>; trends:Record<string,TrendDrawing[]>;fibos:Record<string,FibDrawing[]>;measures:Record<string,MeasureDrawing[]>;drawingsHidden:Record<string,boolean>;
};
type WorkspaceV2 = {activeMarket:Market; markets:Record<Market,MarketWorkspace>};

function migrateChan(rows:Indicator[],version:unknown):Indicator[]{
  if(version===1||rows.some(i=>i.name==='CHANLUN'))return rows;
  let visible=false;
  try{visible=localStorage.getItem('chart-marks-chan')==='true'}catch{}
  return [...rows,{id:'builtin-chanlun',name:'CHANLUN',pane:'main',params:'{}',visible}];
}
const freshMarket = (market:Market):MarketWorkspace => {
  const base=projectWorkspace<Omit<MarketWorkspace,'chartAppearance'>>('defaults',{market});
  return {...base,chanCatalogVersion:1,indicators:migrateChan(base.indicators,0),chartAppearance:defaultCandleAppearance(market)};
};
const initialV2:WorkspaceV2={activeMarket:'US',markets:{US:freshMarket('US'),CN:freshMarket('CN')}};
function restoreMarket(raw:any,market:Market):MarketWorkspace {
  const base=freshMarket(market);
  const watchlist=restoreWatchlist(raw,market,base,periods);
  return {
    ...base,chartAppearance:normalizeCandleAppearance(raw?.chartAppearance,market),...watchlist,
    ...marketDisplay(market,raw),
    indicators:Array.isArray(raw?.indicators)?migrateChan(distinctIndicators(raw.indicators.filter((ind:Indicator)=>tdxAvailable(ind.name,market)),periods),raw.chanCatalogVersion):base.indicators,
    ...readWorkspaceDrawings(raw),
  };
}
function readWorkspaceDrawings(raw:any){
  return {
    drawingFolders:raw?.drawingFolders&&typeof raw.drawingFolders==='object'?raw.drawingFolders:{},
    drawings:normalizeDrawingRecords(raw?.drawings,'horizontal'),
    trends:normalizeDrawingRecords(raw?.trends,'trend'),
    fibos:normalizeDrawingRecords(raw?.fibos,'fib'),
    measures:normalizeDrawingRecords(raw?.measures,'measure'),
    drawingsHidden:raw?.drawingsHidden&&typeof raw.drawingsHidden==='object'?raw.drawingsHidden:{},
  };
}
function restoreWorkspace(raw:any):WorkspaceV2 {
  return recoverWorkspace(raw,restoreMarket);
}
function mergeRemoteDrawings(current:WorkspaceV2,raw:any):WorkspaceV2{
  return mergeDrawingMarkets<MarketWorkspace>(current,raw,readWorkspaceDrawings);
}
function App({onSessionEnd}:{onSessionEnd?:()=>void}={}){
  const [entry]=useState(()=>workspaceEntry(location.search,secureChart,periods));
  const [newsParams]=useState(()=>new URLSearchParams(location.search));
  const [newsOpen,newsDrawer]=useState(newsParams.get('news')==='feed');
  const [focusNews,focusStory]=useState<FocusStory|null>(null);
  const [workspaceView,setWorkspaceView]=useState<Page>(newsParams.get('news')==='plans'?'desk':entry.view);
  const [watchTile,setWatchTile]=useState<Tile|null>(null);
  const [scanSelection,setScanSelection]=useState<{id:string;name:string;symbols:string[]}|null>(null);
  const [showStrategies,setShowStrategies]=useState(entry.strategies);
  const [manageGroups,setManageGroups]=useState(false);
  const groupRail=useRef<HTMLDivElement>(null);
  const [tradeDock,setTradeDock]=useState(entry.dock);
  const [dockRequest,setDockRequest]=useState<{product:'stocks'|'options'}>(()=>({product:entry.product}));
  const [dockSymbol,setDockSymbol]=useState(entry.symbol);
  const tradeDockRef=useRef<HTMLElement>(null);
  useEffect(()=>{if(tradeDock)tradeDockRef.current?.scrollIntoView({block:'start'})},[tradeDock,dockRequest]);
  const [appearanceMarket,setAppearanceMarket]=useState<Market>('US');
  const [installedFilter,setInstalledFilter]=useState('');
  const [paneFilter,setPaneFilter]=useState<'all'|'main'|'separate'>('all');
  const [authenticated,setAuthenticated]=useState(secureSettings);
  const [settingsTab,setSettingsTab]=useState<SettingsTab|null>(entry.settings),[depthHost,setDepthHost]=useState<HTMLDivElement|null>(null);
 const [drawingClipboard,setDrawingClipboard]=useState<DrawingClipboard>(null);
 const [streamHost,setStreamHost]=useState<HTMLSpanElement|null>(null);
 const [toolsHost,setToolsHost]=useState<HTMLDivElement|null>(null);
 const [links,setLinks]=useState(defaultLinks);
 const [dateExpanded,setDateExpanded]=useState(false);
 const [zoomed,setZoomed]=useState(false);
 const [reviewWatch,setReviewWatch]=useState(false);
 const macdLayerSetting=useSyncExternalStore(listenMacdLayers,getMacdLayers);
 const [dense,setDense]=useState(()=>{try{return localStorage.getItem('watch-density')==='compact'}catch{return false}});
 const [dateHost,setDateHost]=useState<HTMLDivElement|null>(null);
  const [snapCrosshairTime,setSnapCrosshairTime]=useState(()=>{
    try{return localStorage.getItem('chart-snap-crosshair-time-v2')!=='off'}catch{return true}
  });
  const changeCrosshairSnap=(enabled:boolean)=>{
    setSnapCrosshairTime(enabled);
    try{localStorage.setItem('chart-snap-crosshair-time-v2',enabled?'on':'off')}catch{}
  };
 const [watchCollapsed,setWatchCollapsed]=useState(()=>{try{return localStorage.getItem('chart-watch-collapsed')==='yes'}catch{return false}});
 const [compactHeader,setCompactHeader]=useState(()=>matchMedia('(max-width:700px)').matches);
 useEffect(()=>{
   const media=matchMedia('(max-width:700px)');
   const update=()=>setCompactHeader(media.matches);
   update();
   media.addEventListener('change',update);
   return ()=>media.removeEventListener('change',update);
 },[]);
 const toggleWatch=()=>{
   if(compactHeader){setMobileWatchOpen(v=>!v);return}
   if(workspaceView==='review'){setReviewWatch(v=>!v);return}
   setWatchCollapsed(v=>{
     try{localStorage.setItem('chart-watch-collapsed',v?'no':'yes')}catch{}
     return !v;
   });
 };
  const [mobileWatchOpen,setMobileWatchOpen]=useState(false);
  const [stockNames,setStockNames]=useState<Record<string,string>>({});
  const tradingUrl=new URL('/trade',tradingOrigin).href;
  const openTrading=(symbol:string,action='overview')=>{
    const entry=tradingEntry(symbol,action,secureChart);
    if(entry.kind==='strategy'){setShowStrategies(v=>!v);return}
    if(entry.kind==='dock'){
      setDockSymbol(symbol);setDockRequest({product:entry.product});setTradeDock(true);
      return;
    }
    const url=new URL(entry.path,tradingUrl);
    for(const [key,value] of entry.query)url.searchParams.set(key,value);
    location.assign(url.toString());
  };
  const [state,setState]=useState<WorkspaceV2>(initialV2),[ready,setReady]=useState(false),[active,setActive]=useState(0);
  const [loadError,setLoadError]=useState('');
  const [loadAttempt,setLoadAttempt]=useState(0);
  const [templatesReady,setTemplatesReady]=useState(false);
  const [templateError,setTemplateError]=useState(false);
  const [savingTemplate,setSavingTemplate]=useState(false),[templateSaveError,setTemplateSaveError]=useState('');
  const [templateAttempt,setTemplateAttempt]=useState(0);
  const [savedScanGroups,setSavedScanGroups]=useState<Record<Market,string>>({US:'',CN:''});
  const [analysisChart,setAnalysisChart]=useState<AnalysisChart|null>(null);
  const [openedReport,setOpenedReport]=useState<OpenReport|null>(null);
  function showReport(report:OpenReport) {
    setOpenedReport(report);
    setAnalysisChart(report.chart);
  }
  const backgroundReport=useBackgroundReport(showReport);
  function openAnalysis(tile:Tile,mode:Mode){
    const chart:AnalysisChart={...tile,mode:analysisMode(tile.symbol,tile.period,mode)};
    setOpenedReport(last=>last?.result&&last.chart.symbol===chart.symbol&&last.chart.period===chart.period&&
      last.chart.mode===chart.mode&&last.chart.adjustment===chart.adjustment?last:null);
    setAnalysisChart(chart);
  }
  function viewArchiveChart(chart:AnalysisChart){
    setAnalysisChart(null);
    openRadar({symbol:chart.symbol,name:stockNames[chart.symbol]||chart.symbol},chart.period,chart.mode);
  }
  function applyAnalysisDrawings(source:AnalysisDrawingBatch,chart:AnalysisChart) {
    const {symbol,period}=chart;
    const target=folderId(),run='r'+target+'.',batch=stampBatch(source,run);
    const stamp=new Date().toLocaleString('zh-CN',{month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false});
    const name='AI · '+(source.groupTitle||'画线')+' · '+period+' · '+stamp;
    const market=symbolMarket(symbol);
    const key=symbol+':'+period;
    let full=false;
    flushSync(()=>setState(previous=>{
      const workspace=previous.markets[market];
      const current={horizontal:drawingsForPeriod(workspace.drawings,symbol,period),trends:drawingsForPeriod(workspace.trends,symbol,period),fibos:drawingsForPeriod(workspace.fibos,symbol,period)};
      const selected=drawingSelection(current,batch);
      if(!selected){full=true;return previous}
      const drawings=updateDrawingRecords(workspace.drawings,symbol,period,[...current.horizontal,...selected.horizontal.map(i=>batch.horizontal[i])]);
      const trends=updateDrawingRecords(workspace.trends,symbol,period,[...current.trends,...selected.trends.map(i=>batch.trends[i])]);
      const fibos=updateDrawingRecords(workspace.fibos,symbol,period,[...current.fibos,...selected.fibos.map(i=>batch.fibos[i])]);
      if(drawings===workspace.drawings||trends===workspace.trends||fibos===workspace.fibos){full=true;return previous}
      return {...previous,markets:{...previous.markets,[market]:changeGroup({...workspace,drawings,trends,fibos,
        drawingsHidden:{...workspace.drawingsHidden,[key]:false},
      },symbol,{op:'create',target,name,run})}};
    }));
    if(full) throw Error('当前周期的画线已达容量上限，请在画线管理中整理后再添加。');
  }
  const chartLinkApplied=useRef(false);
  useEffect(()=>{
    if(!ready||chartLinkApplied.current)return;
    chartLinkApplied.current=true;
    if(newsParams.get('news')==='plans'){switchMarket('CN');setWorkspaceView('desk');return}
    if(!entry.link)return;
    const {symbol,period,mode,analysis}=entry.link;
    openRadar({symbol,name:symbol},period,mode);
    if(newsParams.get('news')==='event')focusStory({symbol,title:newsParams.get('title')||'',day:newsParams.get('day')||''});
    if(analysis){
      setAnalysisChart({symbol,period,mode});
      const url=new URL(location.href);url.searchParams.delete('analysis');history.replaceState(null,'',url);
    }
  },[ready,entry]);
  function openRadar(item:RadarItem,period?:Period,mode?:Mode,fillHistory?:FillChartTarget,review=false){
    const target=chartTarget(item.symbol,period,mode,fillHistory,review);
    setPreviewSymbol(item.symbol);
    setStockNames(names=>({...names,[item.symbol]:item.name}));
    setState(previous=>{
      const ws=previous.markets[target.market];
      const tiles=patchChart(ws.tiles,0,{symbol:item.symbol,period:target.period,fillHistory});
      return {...previous,activeMarket:target.market,markets:{...previous.markets,[target.market]:{...ws,mode:target.mode,tiles}}};
    });
    setActive(0);openTab('chart');
  }
  function favoriteRadar(item:RadarItem){
    const target=symbolMarket(item.symbol);
    setStockNames(names=>({...names,[item.symbol]:item.name}));
    setState(previous=>{
      const workspace=previous.markets[target];
      const updated=watchlistAction(workspace,{kind:'radar',target:item.symbol});
      return {...previous,markets:{...previous.markets,[target]:updated}};
    });
  }
  function scanRadar(name:string,items:RadarItem[]){
    setStockNames(names=>({...names,...Object.fromEntries(items.map(item=>[item.symbol,item.name]))}));
    setScanSelection(radarScope(name,items,Date.now(),market));
    setWorkspaceView(transition(workspaceView,market,'scan').page);
  }
  const [sync]=useState(createWorkspaceSync);
  const currentWorkspace=useRef(state),saveQueue=useRef(Promise.resolve()),syncMounted=useRef(true);
  currentWorkspace.current=state;
  const [drawingSyncNotice,setDrawingSyncNotice]=useState(''),[workspaceRetry,setWorkspaceRetry]=useState(0);
  const saveRetryTimer=useRef<number|undefined>(undefined);
  useEffect(()=>{
    syncMounted.current=true;
    return()=>{syncMounted.current=false;clearTimeout(saveRetryTimer.current)};
  },[]);
  const [newSymbol,setNewSymbol]=useState(''),[symbolError,setSymbolError]=useState(''),[previewSymbol,setPreviewSymbol]=useState<string|null>(null);
  const [newGroupName,setNewGroupName]=useState(''),[groupError,setGroupError]=useState('');
  const [importingGroups,setImportingGroups]=useState(false),[importMessage,setImportMessage]=useState('');
  const [editingGroup,setEditingGroup]=useState(''),[groupDraft,setGroupDraft]=useState('');
  const [newIndicator,setNewIndicator]=useState('EMA'),[newIndicatorPane,setNewIndicatorPane]=useState<'main'|'separate'>('main'),[refresh,setRefresh]=useState(0),[status,setStatus]=useState<any>({});
  const [templates,setTemplates]=useState<Templates>({}),[templateName,setTemplateName]=useState('');
  const [customName,setCustomName]=useState(''),[customFormula,setCustomFormula]=useState(catalog.formula),[customInputs,setCustomInputs]=useState(catalog.inputs),[customLanguage,setCustomLanguage]=useState<'formula'|'python'>('formula'),[customPane,setCustomPane]=useState<'main'|'separate'>('separate'),[customError,setCustomError]=useState('');
  const [quotes,setQuotes]=useState<Record<string,StockQuote>>({}),[quotesStale,setQuotesStale]=useState(false),[quoteError,setQuoteError]=useState('');
  const market=state.activeMarket,ws=state.markets[market];
  const panel=useMemo(()=>panelView(workspaceView,market,ws.groups,scanSelection),
    [workspaceView,market,ws.groups,scanSelection]);
  const {showReview,showScanner,showRadar}=panel;
  const hideWatch=showReview?!reviewWatch:watchCollapsed;
  const multi=ws.layout>1;
  useEffect(()=>{setZoomed(false)},[market,ws.layout,workspaceView]);
  useEffect(()=>{setMobileWatchOpen(false)},[workspaceView]);
  useEffect(()=>{
    const search=(e:KeyboardEvent)=>{
      if(e.key!=='/'||e.repeat||e.altKey||e.metaKey||e.ctrlKey||e.isComposing||e.defaultPrevented||
         (e.target as Element)?.closest('input,textarea,select,[contenteditable]')||
         document.querySelector('dialog[open],[role="dialog"]'))return;
      e.preventDefault();
      if(compactHeader)setMobileWatchOpen(true);
      else if(showReview)setReviewWatch(true);
      else setWatchCollapsed(false);
      requestAnimationFrame(()=>document.querySelector<HTMLInputElement>('.stock-search input')?.focus());
    };
    window.addEventListener('keydown',search);
    return ()=>window.removeEventListener('keydown',search);
  },[compactHeader,showReview]);
  function openSettings(tab:SettingsTab){
    if(tab==='appearance')setAppearanceMarket(market);
    setSettingsTab(tab);
  }
  const [archive,setArchive]=useState<{target?:import('./tradeBookClient').RecordTarget}>();
  const desk=workspaceView==='desk';
  function locateStory(e:FocusStory){
    openRadar({symbol:e.symbol,name:stockNames[e.symbol]||e.symbol},'1d','regular');
    focusStory(e);
  }
  function openTab(next:Page){
    newsDrawer(false);focusStory(null);
    setArchive(undefined);
    const plan=transition(workspaceView,market,'tab',next);
    if(plan.clearScan)setScanSelection(null);
    setWorkspaceView(plan.page);
  }

  const focus=useMemo(()=>chartFocus(market,ws,active,secureChart),[market,ws.groups,ws.selectedGroupId,ws.tiles,ws.mode,active]);
  const selectedGroup=ws.groups[focus.selected],featured=ws.groups[focus.featured];
  const current=ws.tiles[focus.current];
  const drawingViews=useMemo(()=>ws.tiles.map(tile=>({groups:groupView(ws,tile.symbol,tile.period),horizontal:drawingsForPeriod(ws.drawings,tile.symbol,tile.period),trends:drawingsForPeriod(ws.trends,tile.symbol,tile.period),fibos:drawingsForPeriod(ws.fibos,tile.symbol,tile.period),measures:drawingsForPeriod(ws.measures,tile.symbol,tile.period)})),[ws.drawings,ws.trends,ws.fibos,ws.measures,ws.tiles,ws.drawingFolders]);
  const searchNames=useMemo(()=>searchStockNames(ws.groups,quotes,stockNames),[ws.groups,quotes,stockNames]);
  const requestedSymbols=useMemo(()=>quoteSymbols(
    ws.tiles.map(t=>({symbol:t.symbol,contract:!!fillHistoryFor(t)?.contract})),ws.layout,selectedGroup.symbols
  ),[ws.tiles,ws.layout,selectedGroup.symbols]);
  const quotePlan=useMemo(()=>quoteRequests(market,requestedSymbols),[market,requestedSymbols]);
  useEffect(()=>{
    if(!ready||!quotePlan.batches.length)return;
    return lookupNames(quotePlan,names=>setStockNames(old=>({...old,...names})));
  },[ready,quotePlan]);
  useEffect(()=>{
    setQuotes({});setQuotesStale(false);setQuoteError('');
    if(!ready||!quotePlan.batches.length)return;
    return subscribeQuotes(quotePlan,({quotes,stale})=>{
      setQuotes(quotes);setQuotesStale(stale);setQuoteError('');
    },setQuoteError);
  },[ready,selectedGroup.id,quotePlan]);


  useEffect(()=>{
    const controller=new AbortController();
    setLoadError('');
    fetch('/api/settings/workspace',{signal:controller.signal}).then(async r=>{
      if(!r.ok)throw Error('工作区读取失败');
      const data=await r.json();
      if(controller.signal.aborted)return;
      const restored=restoreWorkspace(data.value);
      const groups={US:JSON.stringify(restored.markets.US.groups),CN:JSON.stringify(restored.markets.CN.groups)};
      const groupsOnDisk=data.value.markets;
      const same=JSON.stringify(groupsOnDisk?.US?.groups)===groups.US&&JSON.stringify(groupsOnDisk?.CN?.groups)===groups.CN;
      sync.loaded(JSON.stringify(restored),Number(data.drawing_revision)||0,same);
      if(same)setSavedScanGroups(groups);
      setState(restored);setReady(true);
    }).catch(()=>{if(!controller.signal.aborted)setLoadError('工作区读取失败，请重试。')});
    return ()=>controller.abort();
  },[loadAttempt]);
  useEffect(()=>{
    const controller=new AbortController();
    setTemplateError(false);
    fetch('/api/settings/templates',{signal:controller.signal}).then(async r=>{
      if(!r.ok)throw Error('模板读取失败');
      const data=await r.json();
      if(!controller.signal.aborted){
        setTemplates(readTemplates(data.value,distinctIndicators));setTemplatesReady(true);
      }
    }).catch(()=>{if(!controller.signal.aborted)setTemplateError(true)});
    return ()=>controller.abort();
  },[templateAttempt]);
  useEffect(()=>{
    let stopped=false;
    const loadStatus=()=>fetch('/api/status?market='+market).then(r=>r.json()).then(s=>{if(!stopped)setStatus(s)}).catch(()=>{});
    loadStatus();
    const t=setInterval(loadStatus,5000);
    return()=>{stopped=true;clearInterval(t)};
  },[market]);
  useEffect(()=>{
    clearTimeout(saveRetryTimer.current);
    if(!ready)return;
    const snapshot=state,payload=JSON.stringify(snapshot);
    const delay=sync.delay(payload);
    if(!delay)return;
    const timer=window.setTimeout(()=>{
      saveQueue.current=saveQueue.current.catch(()=>{}).then(async()=>{
        if(!syncMounted.current||currentWorkspace.current!==snapshot)return;
        const revision=sync.begin(payload);
        if(revision<0)return;
        try{
          const response=await fetch('/api/settings/workspace',{method:'PUT',headers:{'Content-Type':'application/json'},
            body:JSON.stringify({value:snapshot,drawing_revision:revision})});
          const data=await response.json();
          if(!response.ok)throw Error(data.detail||'工作区保存失败');
          if(!syncMounted.current)return;
          if(data.drawings_conflict&&data.value){
            const next=mergeRemoteDrawings(currentWorkspace.current,data.value);
            sync.commit(data.drawing_revision,JSON.stringify(mergeRemoteDrawings(snapshot,data.value)));
            setState(next);setDrawingSyncNotice('画线已被外部更新，已保留远端版本；本次修改请重新操作。');
          }else{
            sync.commit(data.drawing_revision);setDrawingSyncNotice('');
          }
          const US=JSON.stringify(snapshot.markets.US.groups),CN=JSON.stringify(snapshot.markets.CN.groups);
          setSavedScanGroups(old=>old.US===US&&old.CN===CN?old:{US,CN});
        }catch(e){
          const retry=sync.failed();
          if(!syncMounted.current)return;
          setDrawingSyncNotice(e instanceof TypeError?'工作区设置保存时连接中断，修改尚未确认保存。':String(e));
          clearTimeout(saveRetryTimer.current);
          if(retry)saveRetryTimer.current=window.setTimeout(()=>setWorkspaceRetry(v=>v+1),retry);
        }
      });
    },delay);
    return()=>clearTimeout(timer);
  },[state,ready,workspaceRetry,sync]);
  useEffect(()=>{
    if(!ready)return;
    let stopped=false,busy=false;
    const revision=()=>sync.poll(JSON.stringify(currentWorkspace.current),document.hidden,!!document.querySelector('.trend-dragging'));
    const poll=async()=>{
      if(stopped||busy)return;
      const since=revision();
      if(since<0)return;
      busy=true;
      const snapshot=currentWorkspace.current;
      try{
        const response=await fetch('/api/settings/workspace?drawings_only=true&since='+since);
        if(!response.ok)return;
        const data=await response.json();
        if(stopped||!data.changed||currentWorkspace.current!==snapshot||revision()!==since)return;
        const next=mergeRemoteDrawings(snapshot,data.value);
        if(sync.receive(JSON.stringify(next),data.drawing_revision))setState(next);
      }catch{}finally{busy=false}
    };
    const timer=setInterval(poll,3000);
    document.addEventListener('visibilitychange',poll);
    return()=>{stopped=true;clearInterval(timer);document.removeEventListener('visibilitychange',poll)};
  },[ready,sync]);
  const updateMarket=(fn:(w:MarketWorkspace)=>MarketWorkspace)=>setState(old=>({...old,markets:{...old.markets,[old.activeMarket]:fn(old.markets[old.activeMarket])}}));
  const importGroups=()=>{
    if(!ready||importingGroups)return;
    const before=ws.groups;
    setImportingGroups(true);setImportMessage('');
    // A pending PUT must finish before the server merges the imported lists.
    // Publish the merge before allowing subsequent autosaves to run.
    saveQueue.current=saveQueue.current.catch(()=>{}).then(async()=>{
      if(!syncMounted.current)return;
      try{
        const r=await fetch('/api/watchlists/import?market='+market,{method:'POST'});
        const data=await r.json();
        if(!r.ok)throw Error(data.detail||'读取失败');
        if(!syncMounted.current)return;
        const incoming=data.value?.markets?.[market];
        if(!Array.isArray(incoming?.groups)||!Array.isArray(data.providers))throw Error('自选分组格式无效');
        const remote=restoreWatchlist(incoming,market,freshMarket(market),periods).groups;
        sync.retry();
        flushSync(()=>setState(current=>{
          const local=current.markets[market];
          const groups=mergeImportedGroups(before,local.groups,remote,data.providers);
          return {...current,markets:{...current.markets,[market]:{...local,groups}}};
        }));
        setSavedScanGroups(old=>({...old,[market]:JSON.stringify(remote)}));
        setImportMessage(`已导入：美股 ${data.summary.US.groups} 组 / ${data.summary.US.symbols} 只，A 股 ${data.summary.CN.groups} 组 / ${data.summary.CN.symbols} 只`);
      }catch(e:any){if(syncMounted.current)setImportMessage(String(e.message||e))}
      finally{if(syncMounted.current)setImportingGroups(false)}
    });
  };
  const switchMarket=(next:Market)=>{
    const plan=transition(workspaceView,market,'market',next);
    if(plan.clearScan)setScanSelection(null);
    if(!plan.changeMarket)return;
    focusStory(null);
    if(plan.page!==workspaceView)setWorkspaceView(plan.page);
    setState(old=>{
      const target=old.markets[next];
      const workspace=watchlistAction(target,{kind:'switchMarket',fallback:freshMarket(next).tiles[0].symbol});
      return {...old,activeMarket:next,markets:{...old.markets,[next]:workspace}};
    });
    setActive(0);setNewSymbol('');setSymbolError('');setPreviewSymbol(null);
  };
  const selectGroup=(id:string)=>{
    updateMarket(w=>watchlistAction(w,{kind:'select',target:id}));
    setActive(0);
  };
  // Keep each period and price basis under the existing WASM tile patch rules.
  function linkedSelection(w:MarketWorkspace,symbol:string){
    if(!links.symbol||w.layout===1||w.tiles[active]?.symbol!==symbol)return w;
    let tiles=w.tiles;
    for(let i=0;i<w.layout;i++)if(i!==active)tiles=patchChart(tiles,i,{symbol});
    return {...w,tiles};
  }
  const viewSymbol=(candidate=newSymbol,name?:string)=>{
    const symbol=watchSymbol(candidate,market);if(!symbol){setSymbolError(market==='US'?'请输入 AAPL 或 US.AAPL':'请输入 SH.600519 或 SZ.000001');return}
    if(name)setStockNames(old=>({...old,[symbol]:name}));
    setPreviewSymbol(symbol);
    updateMarket(w=>linkedSelection(watchlistAction(w,{kind:'viewSymbol',target:symbol,active}),symbol));setNewSymbol('');setSymbolError('');
  };
  const addSymbol=(candidate=newSymbol,name?:string)=>{
    const s=watchSymbol(candidate,market);
    if(!s){setSymbolError(market==='US'?'请输入 AAPL 或 US.AAPL':'请输入 SH.600519 或 SZ.000001');return}
    if(name)setStockNames(old=>({...old,[s]:name}));
    updateMarket(w=>linkedSelection(watchlistAction(w,{kind:'addSymbol',target:s,active}),s));
    setNewSymbol('');setSymbolError('');
  };
  const removeSymbol=(symbol:string)=>updateMarket(w=>watchlistAction(w,{kind:'removeSymbol',target:symbol}));
  const toggleFeatured=(symbol:string)=>updateMarket(w=>watchlistAction(w,{kind:'toggleFeatured',target:symbol}));
  const addGroup=()=>{
    const name=watchGroupName(newGroupName,ws.groups);
    if(!name){setGroupError('请输入不重复的分组名称');return}
    const id=`g-${Date.now()}-${Math.random().toString(36).slice(2,6)}`;
    updateMarket(w=>watchlistAction(w,{kind:'addGroup',target:id,name}));
    setActive(0);setNewGroupName('');setGroupError('');
  };
  const renameGroup=()=>{
    const name=watchGroupName(groupDraft,ws.groups,editingGroup);
    if(!name){setGroupError('请输入不重复的分组名称');return}
    updateMarket(w=>watchlistAction(w,{kind:'renameGroup',target:editingGroup,name}));
    setEditingGroup('');setGroupError('');
  };
  const deleteGroup=(id:string)=>{
    if(id==='featured'||!window.confirm('删除这个分组？分组内的股票不会从其他分组移除。'))return;
    updateMarket(w=>watchlistAction(w,{kind:'deleteGroup',target:id}));
    setActive(0);
  };
  const setTile=(patch:Partial<Tile>,index=active)=>updateMarket(w=>({...w,tiles:patchChart(w.tiles,index,patch)}));
  const changeLayout=(size:number)=>{
    const {active:next,layout,tiles}=gridLayout(ws.tiles,size,active);
    setActive(next);
    updateMarket(w=>({...w,layout,tiles:w.tiles===ws.tiles?tiles:gridLayout(w.tiles,size,active).tiles}));
  };
  const addCustom=async()=>{try{
    const spec=prepareCustom(ws.indicators,customLanguage,customName,customFormula,customInputs);
    let inputs:Record<string,number>={};
    if(spec.name==='PYTHON'){
      inputs=JSON.parse(customInputs);
      const response=await fetch('/api/python-indicator/validate',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({code:customFormula,inputs})});
      if(!response.ok)throw Error((await response.json()).detail||'Python 代码不受支持');
    }else formula(customFormula);
    const item:Indicator={id:`i-${Date.now()}-${Math.random().toString(36).slice(2)}`,name:spec.name,
      title:spec.title,pane:customPane,visible:true,
      params:JSON.stringify(spec.name==='PYTHON'?{code:spec.code,inputs}:{formula:spec.code})};
    // Validation can finish after switching markets. Keep the original destination.
    setState(old=>{
      const target=old.markets[market];
      return {...old,markets:{...old.markets,[market]:{...target,indicators:appendIndicator(target.indicators,item)}}};
    });
    setCustomError('');setCustomName('');
  }catch(e){setCustomError(String(e))}};
  const saveTemplate=async()=>{
    const next=templateUpdate(templates,templateName,ws.indicators,templatesReady,savingTemplate);
    if(!next)return;
    setSavingTemplate(true);setTemplateSaveError('');
    try{
      setTemplates(await putTemplates(next));
      setTemplateName(value=>value===templateName?'':value);
    }catch(e){
      setTemplateSaveError(e instanceof Error?e.message:'模板保存失败，请重试');
    }finally{setSavingTemplate(false)}
  };
  const patchIndicator=(id:string,patch:Partial<Indicator>)=>updateMarket(w=>({...w,indicators:w.indicators.map(ind=>ind.id===id?{...ind,...patch}:ind)}));
  const selectCustomLanguage=(next:'formula'|'python')=>{
    if(next===customLanguage)return;
    setCustomFormula(languageExample(next,customFormula));
    setCustomLanguage(next);setCustomError('');
  };

  const hasDepthIndicator=focus.depth;
  const matchesInstalled=(ind:Indicator)=>[ind.name,ind.title,indicatorLabels[ind.name],ind.name==='MACD'?macdSearchTerms:''].join(' ').toLowerCase().includes(installedFilter.trim().toLowerCase());
  const paneOrder:PaneOrder={
    ids:ws.indicators.filter(i=>indicatorPane(i)==='separate'&&matchesInstalled(i)).map(i=>i.id),
    move:(from,to)=>updateMarket(w=>({...w,indicators:movePane(w.indicators,paneOrder.ids,from,to)}))
  };
  const groups=(['main','separate'] as const).map(pane=>{
    const items=ws.indicators.filter(ind=>indicatorPane(ind)===pane&&matchesInstalled(ind));
    const depth=pane==='main'&&hasDepthIndicator&&'盘口密集线'.includes(installedFilter.trim());
    return {pane,items,depth,total:items.length+Number(depth)};
  });
  const total=groups[0].total+groups[1].total;
  const shownGroups=groups.filter(g=>paneFilter==='all'||g.pane===paneFilter);
  const indicatorSettings=<div className="indicator-panel"><div className="settings-section-heading"><div className="settings-indicator-title"><h3>{market==='CN'?'A 股':'美股'} · 已添加 {ws.indicators.length+Number(hasDepthIndicator)} 项</h3><a className="guide-library-link" href="?view=indicator-guide" target="_blank" rel="noopener" aria-label="指标说明" title="指标说明"><BookOpen size={15} aria-hidden="true"/><span>指标说明</span></a></div></div>
  <div className="indicator-tools"><div className="indicator-tabs" role="group" aria-label="按绘制位置筛选">
   {(['all','main','separate'] as const).map((id,i)=><button key={id} aria-pressed={paneFilter===id} onClick={()=>setPaneFilter(id)}>{['全部','主图','副图'][i]} <b>{i?groups[i-1].total:total}</b></button>)}
  </div><input type="search" value={installedFilter} aria-label="查找已添加指标" placeholder="查找指标，如 MACD" onChange={e=>{setInstalledFilter(e.target.value);setPaneFilter('all')}}/>
  <details className="add-indicator-panel"><summary>＋ 添加指标</summary><IndicatorPicker installed={ws.indicators.map(ind=>ind.name)} onConfigureDepth={hasDepthIndicator?()=>{
    setInstalledFilter('');setPaneFilter('main');
    const options=depthHost?.querySelector('details');
    if(options){options.open=true;options.querySelector('summary')?.focus()}
  }:undefined} marketLabel={market==='CN'?'A 股':'美股'} names={names.filter(name=>tdxAvailable(name,market)&&(name!=='INSTITUTION_TREND'||status.historical_chips===true))} value={newIndicator} pane={newIndicatorPane} onSelect={name=>{setNewIndicator(name);setNewIndicatorPane(indicatorPane({name}))}} onPaneChange={setNewIndicatorPane} onAdd={(name,pane)=>{setInstalledFilter('');setPaneFilter(pane);updateMarket(w=>({...w,indicators:appendIndicator(w.indicators,{id:`i-${Date.now()}-${Math.random().toString(36).slice(2)}`,name,title:name==='MSIGM8'?'MACD突破':undefined,pane,params:JSON.stringify(isCapitalIndicator(name)?capitalDefaults(name,market==='US'?'US.AAPL':'SH.600519'):indicatorDefaults[name]||{}),visible:true})}))}}/></details></div>
  <div className="indicator-list">{groups.map(({pane,items,depth,total})=><section className="indicator-pane-group" key={pane} hidden={!total||(paneFilter!=='all'&&paneFilter!==pane)}>
   <h3>{pane==='main'?'主图叠加':'独立副图'} <small>{total}</small>{pane==='separate'&&items.length>1&&<small>拖动手柄调整顺序</small>}</h3>
   {pane==='main'&&hasDepthIndicator&&<div ref={setDepthHost} hidden={!depth}/>}
   {items.map(ind=><IndicatorSettings key={ind.id} order={pane==='separate'?paneOrder:undefined} indicator={ind} period={current?.period} onPatch={patch=>patchIndicator(ind.id,patch)} onDelete={()=>updateMarket(w=>({...w,indicators:w.indicators.filter(x=>x.id!==ind.id)}))}/>)}</section>)}
   {!shownGroups.some(g=>g.total>0)&&<p className="settings-empty">{installedFilter.trim()?'未找到匹配的指标':'暂无此类指标，可从上方添加。'}</p>}
  </div><details className="indicator-advanced-tools" ><summary>自定义指标与模板</summary><div className="custom-editor"><h3>新建自定义指标</h3>
  <div className="custom-language" role="tablist" aria-label="自定义指标语言"><button role="tab" aria-selected={customLanguage==='formula'} className={customLanguage==='formula'?'chosen':''} onClick={()=>selectCustomLanguage('formula')}>简易公式</button><button role="tab" aria-selected={customLanguage==='python'} className={customLanguage==='python'?'chosen':''} onClick={()=>selectCustomLanguage('python')}>Python</button></div>
  <input placeholder="名称，如双均线差" value={customName} onChange={e=>setCustomName(e.target.value)}/>
  <textarea aria-label={customLanguage==='python'?'Python 指标代码':'指标公式'} value={customFormula} onChange={e=>setCustomFormula(e.target.value)} spellCheck={false}/>
  {customLanguage==='python'&&<label className="custom-inputs-label">参数默认值（JSON）<input aria-label="Python 参数默认值" value={customInputs} onChange={e=>setCustomInputs(e.target.value)} spellCheck={false}/></label>}
  <div className="custom-options"><select value={customPane} onChange={e=>setCustomPane(e.target.value as 'main'|'separate')}><option value="separate">独立副图</option><option value="main">叠加主图</option></select><button onClick={addCustom}><Plus size={14}/> 添加</button></div>
  <small>{customLanguage==='python'?'Python：示例用 PARAMS["fast"] 等读取可调参数；支持 O/H/L/C/V、SMA、EMA、REF、HHV、LLV、math 和 statistics。添加后可直接调整参数数值；语法错误显示在此，运行错误显示在图表。':'简易公式：支持 O/H/L/C/V、SMA、EMA、REF、HHV、LLV、ABS、MAX、MIN 和四则运算。'}</small>
  {customError&&<p className="custom-error">{customError}</p>}
</div><div className="template"><h3>指标模板</h3>{templateError&&<button onClick={()=>setTemplateAttempt(n=>n+1)}>模板读取失败，重试</button>}<div className="template-save"><input placeholder="模板名称" value={templateName} onChange={e=>setTemplateName(e.target.value)}/><button disabled={!templatesReady||savingTemplate} onClick={saveTemplate}><Save size={14}/> {savingTemplate?'保存中…':'保存'}</button></div>{templateSaveError&&<p role="alert" className="side-error">{templateSaveError}</p>}{Object.entries(templates).map(([name,value])=><button className="template-item" key={name} onClick={()=>updateMarket(w=>({...w,indicators:value}))}>{name} <span>{value.length} 项</span></button>)}</div></details></div>;
  if(!ready)return <main className="trade-login" role="status">{loadError||'正在读取工作区…'}{loadError&&<button onClick={()=>setLoadAttempt(n=>n+1)}>重新读取</button>}</main>;
  return <div style={{'--market-up':ws.chartAppearance.upColor,'--market-down':ws.chartAppearance.downColor} as CSSProperties} className={`shell chart-workspace ${hideWatch?'watch-collapsed':''} ${dense?'dense-watch':''}`}>
    <header><div className="brand"><div className="brand-mark"><Activity size={20}/></div><div><strong>NAS MARKET</strong><small>私人多市场看盘终端</small></div></div>
      <nav className="market-navigation" aria-label="工作区视图">
        <select className="workspace-view-select" aria-label="切换工作区" value={newsOpen?'news':showRadar?'radar':workspaceView} onChange={e=>e.target.value==='news'?newsDrawer(true):openTab(e.target.value as Page)}>
          <option value="chart">图表</option>{workspaceView==='flow'&&<option hidden value="flow">订单流与期权成交量</option>}<option value="radar">市场雷达</option><option value="news">新闻中心</option><option value="scanner">行情监控</option><option value="paper">模拟交易</option><option value="desk">交易台</option><option value="review">每日复盘</option>
        </select>
        <button aria-pressed={workspaceView==='chart'} onClick={()=>openTab('chart')}>图表</button>
        <button aria-pressed={showRadar} onClick={()=>openTab('radar')}>市场雷达</button>
        <button aria-pressed={newsOpen} onClick={()=>newsDrawer(v=>!v)}>新闻中心</button>
        <button aria-pressed={showScanner} onClick={()=>openTab('scanner')}>行情监控</button>
        <button aria-pressed={workspaceView==='paper'} onClick={()=>openTab('paper')}>模拟交易</button>
        <button aria-pressed={desk} onClick={()=>openTab("desk")}>交易台</button>
        <button aria-pressed={showReview} onClick={()=>openTab('review')}>每日复盘</button>
      </nav>
      <div className="workspace-actions"><button className="secondary" title="设置" aria-label="设置" disabled={!ready} onClick={()=>setSettingsTab('indicators')}><Settings2 size={17}/></button>{workspaceView==='chart'&&<div className="layout-picker" role="group" aria-label="图表布局">{([[1,Square],[2,Columns2],[4,LayoutGrid]] as const).map(([n,Icon])=>{
        return <button key={n} aria-label={n+' 图布局'} aria-pressed={ws.layout===n} title={n+' 图布局'} className={ws.layout===n?'chosen':''} onClick={()=>changeLayout(n)}><Icon size={15}/></button>})}</div>}</div><div className="header-right"><button className="watch-toggle" title="切换自选侧栏" aria-label="切换自选侧栏" aria-expanded={compactHeader?mobileWatchOpen:!hideWatch} onClick={toggleWatch}><Star/></button>{ready&&<MonitorInbox monitors={()=>openTab("scanner")} chart={h=>h.news_title?locateStory({symbol:h.symbol,title:h.news_title,day:h.news_day||""}):openRadar({symbol:h.symbol,name:h.name||h.symbol},h.period as Period)}/>}<button className="connection" aria-label="OpenD 连接与登录" aria-describedby="active-chart-stream" title={status.opend_connected?'OpenD 已连接':status.last_error?'OpenD 连接异常':'OpenD 按需连接'} onClick={()=>openSettings('connection')}>
        <span className="opend-symbol"><Server size={16}/><span className={'dot '+(status.opend_connected?'green':status.last_error?'red':'idle')}/></span><span className="header-stream-host" ref={setStreamHost}/></button><ThemeToggle/><button className="icon-button" aria-label="刷新行情" title="刷新行情" onClick={()=>setRefresh(x=>x+1)}><RotateCw size={17}/></button></div>
    </header>
    <div className="app-body"><aside className={mobileWatchOpen?'mobile-open':''}>
      <div className="side-title"><span>自选行情</span></div>
      <div className="market-tabs" role="tablist" aria-label="市场">
        <button role="tab" aria-selected={market==='US'} className={market==='US'?'on':''} onClick={()=>switchMarket('US')}>美股</button>
        <button role="tab" aria-selected={market==='CN'} className={market==='CN'?'on':''} onClick={()=>switchMarket('CN')}>A 股</button>
      </div>
      <div className="side-group">
        <StockSearch knownNames={searchNames} key={market} market={market} query={newSymbol} onQuery={value=>{setNewSymbol(value);setSymbolError('')}} onView={viewSymbol} onAdd={addSymbol}/>
        {symbolError&&<div className="side-error">{symbolError}</div>}
        <div className="watch-rail">
        <div className="watch-groups" ref={groupRail} role="tablist" aria-label="自选分组">{ws.groups.map(g=><button key={g.id} role="tab" aria-selected={g.id===selectedGroup.id} className={`group-chip ${g.id===selectedGroup.id?'active':''}`} title={g.name} onClick={e=>{selectGroup(g.id);setEditingGroup('');e.currentTarget.scrollIntoView({block:'nearest',inline:'nearest',behavior:'smooth'})}}>{g.id==='featured'&&<span className="group-star">★</span>}<span>{g.name.replace(/^(美股|A股|A 股)\s*[|｜]\s*/, '')}</span><small>{g.symbols.length}</small></button>)}</div>
        <div className="group-heading"><div>{ws.groups.length>1&&<><button aria-label="向左滚动分组" onClick={()=>groupRail.current?.scrollBy({left:-200,behavior:'smooth'})}>‹</button><button aria-label="向右滚动分组" onClick={()=>groupRail.current?.scrollBy({left:200,behavior:'smooth'})}>›</button></>}<button className={manageGroups?'active':''} aria-expanded={manageGroups} onClick={()=>setManageGroups(v=>!v)}>管理</button></div></div>
        </div>
        {manageGroups&&<div className="group-manager">
          <div className="group-manager-current"><span>{selectedGroup.name}</span>{selectedGroup.id!=='featured'&&<div><button onClick={()=>{setEditingGroup(selectedGroup.id);setGroupDraft(selectedGroup.name)}}>重命名</button><button onClick={()=>deleteGroup(selectedGroup.id)}>删除</button></div>}</div>
          {editingGroup===selectedGroup.id&&<input className="group-edit" aria-label="分组名称" value={groupDraft} autoFocus onChange={e=>setGroupDraft(e.target.value)} onKeyDown={e=>{if(e.key==='Enter')renameGroup();if(e.key==='Escape')setEditingGroup('')}} onBlur={renameGroup}/>}
          <div className="add-group"><input aria-label="新分组名称" value={newGroupName} onChange={e=>setNewGroupName(e.target.value)} onKeyDown={e=>e.key==='Enter'&&addGroup()} placeholder="新建分组"/><button title="创建分组" onClick={addGroup}><Plus size={15}/></button></div>
          <button className="moomoo-import" onClick={importGroups} disabled={!ready||importingGroups||status.capabilities?.watchlists===false} title={status.capabilities?.watchlists===false?'当前数据源未提供自选分组':undefined}>{importingGroups?'正在同步…':'从 '+(status.routes?.[market]?.watchlists||'行情源')+' 同步分组'}</button>
          {importMessage&&<div className="quote-notice" title={importMessage}>{importMessage}</div>}
          {groupError&&<div className="side-error">{groupError}</div>}
        </div>}
        <div className="quote-columns"><span>标的</span><span>现价</span><span>涨跌幅</span></div>
        {quoteError&&<div className="quote-notice" title={quoteError}>报价暂不可用，图表仍可查看</div>}
        {quotesStale&&<div className="quote-notice">报价为上次缓存数据</div>}
        {!selectedGroup.symbols.includes(current.symbol)&&(selectedGroup.symbols.length>0||previewSymbol===current.symbol)&&<div className="preview-instrument" aria-label="临时查看股票"><span>正在查看 · 未加入当前分组</span><strong>{stockNames[current.symbol]||quotes[current.symbol]?.name||current.symbol.replace('US.','')}</strong><div><code>{current.symbol}</code><button onClick={()=>addSymbol(current.symbol,stockNames[current.symbol]||quotes[current.symbol]?.name)}>＋ 加入本组</button></div></div>}
        <WatchQuotes symbols={selectedGroup.symbols} market={market} names={stockNames} quotes={quotes}
          current={current.symbol} featured={featured.symbols} onSelect={symbol=>{updateMarket(w=>linkedSelection({...w,tiles:patchChart(w.tiles,active,{symbol})},symbol));setMobileWatchOpen(false)}}
          onFavorite={toggleFeatured} onRemove={symbol=>{if(window.confirm('从「'+selectedGroup.name+'」移除 '+symbol+'？'))removeSymbol(symbol)}}/>
      </div>
      <div className="side-bottom"><div className="resource"><span>实时订阅</span><strong>{status.active_streams||0} / {status.max_streams||32}</strong></div><p>行情来源：{status.provider||'加载中'}。美股交易使用独立 HTTPS 入口。</p></div>
    </aside><main className={workspaceView!=='chart'?"workspace-panel-view":undefined}>

      {panel.showFlow&&<MarketFlowPanel symbol={current.symbol} onBack={()=>openTab('chart')}/>}
      {desk&&ready&&<Suspense fallback={<p role="status">正在打开交易台…</p>}><TradeDesk key={market} onLocate={locateStory} initialNews={newsParams.get('news')==='plans'} market={market} symbol={current.symbol} monitors={()=>openTab('scanner')} chart={(symbol,period)=>openRadar({symbol,name:stockNames[symbol]||symbol},period as Period)} ledger={target=>{openTab('review');setArchive({target})}}/></Suspense>}
      {workspaceView==='paper'&&<Suspense fallback={<p>正在打开模拟交易…</p>}>
       <PaperDesk key={market} market={market} symbol={current.symbol} defaults={ws.indicators} names={names}
        chart={(symbol,replay,session,period,index,active,activate,plots,quote)=><div className="charts-grid cols-1 paper-chart">
         <ChartPane key={session+symbol} simulation replay={replay} tile={{symbol,period,adjustment:'none'}} snapshot={quote} cachedQuote={false}
          mode="regular" index={index} version={refresh} appearance={ws.chartAppearance} snapCrosshairTime={snapCrosshairTime}
          {...plots} active={active} onActivate={activate}

          groupView={groupView({drawings:{},trends:{},fibos:{},measures:{}},symbol,period)} onGroup={ignorePaperAction}
          drawings={[]} trends={[]} fibos={[]} measures={[]} drawingsHidden onDraw={ignorePaperAction} onTrend={ignorePaperAction}
          onFibos={ignorePaperAction} onMeasures={ignorePaperAction} onClearLines={ignorePaperAction} onDrawingsHidden={ignorePaperAction}
          onWatch={ignorePaperAction} onBasis={ignorePaperAction} onFillHistory={ignorePaperAction} onAnalysis={ignorePaperAction}
          drawingClipboard={null} setDrawingClipboard={ignorePaperAction} streamHost={null} dateHost={null} depthHost={null}/>
        </div>}/>
      </Suspense>}
      {showReview&&ready&&<Suspense fallback={<p role="status">正在打开每日复盘…</p>}><DailyReview reports={<Suspense fallback={<p role="status">正在打开归档…</p>}><AllReports onApply={applyAnalysisDrawings} onChart={viewArchiveChart}/></Suspense>} archive={archive} key={market} market={market} currentSymbol={current.symbol} names={stockNames} onMarketChange={switchMarket} onOpen={(symbol,name,target)=>openRadar({symbol,name},target?.period,undefined,target,true)}/></Suspense>}
      {showRadar&&<MarketRadar key={market} market={market} favorites={panel.favorites} onFavorite={favoriteRadar} onOpen={openRadar} onScan={scanRadar}/>}
      {showScanner&&<ScannerPanel key={panel.scannerKey} market={market} groups={panel.scanGroups} savedGroups={savedScanGroups[market]} initialScope={panel.initialScope??undefined} onNotifications={()=>setSettingsTab('notifications')} names={stockNames} onClose={()=>openTab('chart')} onOpen={(symbol,period)=>openRadar({symbol,name:stockNames[symbol]||symbol},period as Period)}/>}
      {newsOpen&&<MarketNews symbol={current?.symbol||''} onLocate={locateStory} close={()=>newsDrawer(false)}/>}
      <NewsFocus.Provider value={focusNews}><div className="chart-view" hidden={workspaceView!=='chart'}>



      {market==='CN'&&status.permission_errors?.CN&&<div className="market-permission-note" role="status"><strong>A 股实时行情权限不足</strong><span>继续显示 NAS 已有历史数据。请在 OpenD 检查 A 股行情授权及登录网络地区；moomoo App 的权限不一定等同于 API。</span><button onClick={async()=>{await fetch('/api/quote/retry?symbol='+encodeURIComponent(current?.symbol||'SH.600584'),{method:'POST'});setRefresh(x=>x+1)}}>已检查权限，重试</button></div>}
      <div className="toolbar chart-command-bar">
       <PeriodSwitcher current={current.period} onSelect={period=>setTile({period})}/>
       {compactHeader&&focus.hasCharts&&<button className="date-toggle" aria-expanded={dateExpanded} onClick={()=>setDateExpanded(v=>!v)}>日期</button>}
       <div className="chart-date-host" hidden={compactHeader&&!dateExpanded} ref={setDateHost}/>
       <div className="toolbar-section market-session">{market==='US'?<select aria-label="图表交易时段" title="美东时间" disabled={focus.sessionLocked} value={focus.session} onChange={e=>updateMarket(w=>({...w,mode:e.target.value as Mode}))}>
        <option value="all">24H 全时段</option><option value="extended">盘前盘后</option><option value="regular">常规时段</option>
       </select>:<small title="沪深常规交易时段">北京时间</small>}</div>
       {multi&&<><LinkOptions links={links} change={setLinks}/><button className="pane-zoom" aria-pressed={zoomed} onClick={()=>setZoomed(v=>!v)}>{zoomed?'还原布局':compactHeader?'放大':'放大当前图'}</button></>}
      </div>
      {multi&&focus.hasCharts&&<div className="shared-actions">
        <strong>{current.symbol} · {periodLabel(current.period)}</strong>
        <div className="shared-tools" ref={setToolsHost}/>
      </div>}
      {drawingSyncNotice&&<div className="drawing-sync-notice" role="status"><Issue message={drawingSyncNotice} hint="工作区更改尚未确认保存，请重试。"/><button onClick={()=>{sync.retry();setWorkspaceRetry(v=>v+1)}}>重试保存</button><button onClick={()=>setDrawingSyncNotice('')}>知道了</button></div>}{workspaceView==='chart'&&(focus.hasCharts?<div className={`charts-grid cols-${ws.layout} ${multi&&zoomed?'zoomed':''}`}>{ws.tiles.slice(0,ws.layout).map((tile,i)=><ChartPane links={links} toolsHost={multi?toolsHost:null} zoom={multi?()=>setZoomed(v=>!v):undefined} snapshot={quotes[tile.symbol]} cachedQuote={quotesStale||!!quoteError} onBasis={adjustment=>setTile({adjustment},i)} onFillHistory={fillHistory=>setTile({fillHistory},i)} onWatch={setWatchTile} dateHost={dateHost} drawingClipboard={drawingClipboard} setDrawingClipboard={setDrawingClipboard} streamHost={streamHost} onAnalysis={openAnalysis} key={`${market}-${i}-${tile.symbol}`} index={i} tile={tile} mode={fillHistoryFor(tile)?.contract?'regular':ws.mode} appearance={ws.chartAppearance} snapCrosshairTime={snapCrosshairTime} indicators={ws.indicators} onPaneMove={(ids,from,to)=>updateMarket(w=>({...w,indicators:movePane(w.indicators,ids,from,to)}))} onLines={(id,hiddenLines)=>patchIndicator(id,{hiddenLines})} onIndicatorToggle={(id,visible)=>patchIndicator(id,{visible})} active={active===i} onActivate={()=>setActive(i)} groupView={drawingViews[i].groups} onGroup={action=>updateMarket(w=>changeGroup(w,tile.symbol,action))} drawings={drawingViews[i].horizontal} onDraw={v=>updateMarket(w=>syncGroups(w,tile.symbol,{drawings:updateDrawingRecords(w.drawings,tile.symbol,tile.period,v)}))} trends={drawingViews[i].trends} onTrend={v=>updateMarket(w=>syncGroups(w,tile.symbol,{trends:updateDrawingRecords(w.trends,tile.symbol,tile.period,v)}))} fibos={drawingViews[i].fibos} onFibos={v=>updateMarket(w=>syncGroups(w,tile.symbol,{fibos:updateDrawingRecords(w.fibos,tile.symbol,tile.period,v)}))} measures={drawingViews[i].measures} onMeasures={v=>updateMarket(w=>syncGroups(w,tile.symbol,{measures:updateDrawingRecords(w.measures,tile.symbol,tile.period,v)}))} drawingsHidden={ws.drawingsHidden[`${tile.symbol}:${tile.period}`]===true} onClearLines={()=>updateMarket(w=>clearSymbolDrawings(w,tile.symbol))} onDrawingsHidden={value=>updateMarket(w=>({...w,drawingsHidden:{...w.drawingsHidden,[`${tile.symbol}:${tile.period}`]:value}}))} version={refresh} stockName={stockNames[tile.symbol]||quotes[tile.symbol]?.name} depthHost={active===i?depthHost:null}/>)}</div>:
        <div className="empty-watchlist"><strong>{selectedGroup.name}还是空的</strong><p>在左侧输入股票代码，就能开始看盘。</p><small>{market==='US'?'示例：AAPL、US.SNDK':'示例：SH.600519、SZ.000001'}</small></div>)}
      {focus.quick&&<div className="market-trade-strip"><div><strong>{current?.symbol||'US.SNDK'}</strong><span>当前图表 · 快捷交易</span></div><div className="market-trade-buttons"><button className="buy" onClick={()=>openTrading(current?.symbol||'US.SNDK','buy')}>买入</button><button className="close" onClick={()=>openTrading(current?.symbol||'US.SNDK','close')}>平仓</button><button className="stop" onClick={()=>openTrading(current?.symbol||'US.SNDK','stop')}>设置止损</button><button onClick={()=>openTrading(current?.symbol||'US.SNDK','options')}>期权</button><button className="strategy-entry" onClick={()=>openTrading(current?.symbol||'US.SNDK','strategy')}>自定义策略</button><button aria-label="订单流与期权成交量" title="订单流与期权成交量" onClick={()=>openTab('flow')}>订单流<span className="flow-entry-detail">与期权成交量</span></button></div><small>图内交易面板 · 自定义快捷方案 · 实盘需解锁</small></div>}
      {focus.dock&&showStrategies&&<Suspense fallback={<p>正在打开策略编辑器…</p>}><StrategyPanel symbol={current?.symbol||'US.SNDK'} period={current?.period||'5m'} mode={ws.mode} indicators={ws.indicators} onClose={()=>setShowStrategies(false)} onOpenTrading={()=>openTrading(current?.symbol||'US.SNDK','overview')}/></Suspense>}
      {market==='CN'&&<div className="market-trade-strip market-trade-readonly"><strong>A 股 · 看盘模式</strong><small>当前平台未开放 A 股交易</small></div>}
    {focus.dock&&tradeDock&&<section ref={tradeDockRef} className="chart-trade-dock" aria-label="图内交易面板"><div className="chart-trade-dock-head"><strong>快捷交易</strong><button onClick={()=>setDockSymbol(current?.symbol||dockSymbol)} disabled={market!=='US'}>带入当前图表</button><button onClick={()=>setTradeDock(false)} aria-label="关闭图内交易">×</button></div><TradeTerminal embedded productRequest={dockRequest} chartSymbol={dockSymbol} onSessionEnd={onSessionEnd}/></section>}

      </div></NewsFocus.Provider>
    </main></div>

    {backgroundReport.busy&&!analysisChart&&<div className="background-report-status" role="status">AI分析进行中，完成后自动打开报告</div>}
    {analysisChart&&<Suspense fallback={<p role="status">正在打开AI分析…</p>}><MarketAnalysis key={[analysisChart.symbol,analysisChart.period].join(':')} chart={analysisChart}
      onMode={mode=>{setOpenedReport(null);setAnalysisChart({...analysisChart,mode})}}
      busy={backgroundReport.busy} opened={openedReport} onChart={viewArchiveChart}
      onStart={(refs,indicators,expanded,selection)=>{setOpenedReport(null);void backgroundReport.start(analysisChart,refs,indicators,expanded,selection)}} onApply={applyAnalysisDrawings} onClose={()=>setAnalysisChart(null)} onSettings={()=>{setAnalysisChart(null);setSettingsTab('agents')}}/></Suspense>}
    {workspaceView!=='chart'&&workspaceView!=='paper'&&hasDepthIndicator&&depthHost&&<DepthPanel key={current.symbol} symbol={current.symbol} settingsHost={depthHost}/>}
    {watchTile&&<Suspense fallback={<p role="status">正在打开盯盘…</p>}><StockWatchDialog symbol={watchTile.symbol} initialPeriod={watchTile.period} stockName={stockNames[watchTile.symbol]||quotes[watchTile.symbol]?.name} onClose={()=>setWatchTile(null)}/></Suspense>}
    {settingsTab&&<SettingsPanel onSession={setAuthenticated} secure={authenticated&&location.protocol==='https:'} loginUrl={missingGateway?undefined:new URL('/chart?settings='+settingsTab,tradingUrl).href} tab={settingsTab} onTab={openSettings} onClose={()=>setSettingsTab(null)}>{!authenticated&&requiresLogin(settingsTab)?<section className="access-prompt"><h3>{settingsTab==='connection'?'OpenD 连接':settingsTab==='notifications'?'消息推送':'AI 助手'}</h3>{missingGateway?<p role="status">{gatewayNotice}</p>:<><p>登录后可查看和修改私有配置。</p><a href={new URL('/chart?settings='+settingsTab,tradingOrigin).href}>登录后管理</a></>}</section>:settingsTab==='api'?<ApiManagement key={String(authenticated)} mode="settings"/>:settingsTab==='notifications'?<NotificationSettings secureUrl={new URL('/chart?settings=notifications',secureChart?location.origin:tradingUrl).href}/>:settingsTab==='agents'?<AgentSettings secureUrl={new URL('/chart?settings=agents',secureChart?location.origin:tradingUrl).href}/>:settingsTab==='connection'?<><p>{market==='US'?'美股':'沪深'}历史行情 {status.routes?.[market]?.history} · 报价 {status.routes?.[market]?.snapshots} · 实时 {status.routes?.[market]?.live}</p>{status.historical_chips===false&&<p>机构动向需要逐根历史筹码；当前历史源未声明提供这项数据。</p>}{status.capabilities?.chip_summary&&<ChipSummary key={market} market={market}/>}{status.opend_configured&&<OpenDPanel tradingUrl={tradingUrl} onReady={()=>setRefresh(v=>v+1)}/>}</>:settingsTab==='appearance'?<>
      <section className="market-appearance"><h3>自选列表</h3>
       <label><span>紧凑自选<small>缩小行距，在侧栏显示更多标的</small></span>
        <input type="checkbox" checked={dense} onChange={e=>{const next=e.target.checked;setDense(next);try{localStorage.setItem('watch-density',next?'compact':'standard')}catch{}}}/></label>
       <h3>图表显示</h3>
       <label><span>MACD 信号分层<small>将柱数、图标和信号文字分行显示</small></span>
        <input type="checkbox" checked={macdLayerSetting} onChange={toggleMacdLayers}/></label>
      </section><CandleSettings snapCrosshairTime={snapCrosshairTime} onCrosshairSnapChange={changeCrosshairSnap} market={appearanceMarket} onMarket={setAppearanceMarket} appearance={state.markets[appearanceMarket].chartAppearance} onChange={patch=>setState(old=>({...old,markets:{...old.markets,[appearanceMarket]:{...old.markets[appearanceMarket],chartAppearance:{...old.markets[appearanceMarket].chartAppearance,...patch}}}}))}/></>:settingsTab==='indicators'?indicatorSettings:<CachePanel embedded symbol={current?.symbol} onClose={()=>setSettingsTab(null)}/>}</SettingsPanel>}

  </div>;
}
function SecureChart({initialAuth}:{initialAuth?:import('./operatorLogin').LoginAuth}){
 const [auth,setAuth]=useState<boolean|null>(initialAuth?!!initialAuth.authenticated:null);
 useEffect(()=>{if(initialAuth)return;fetch('/api/trade/auth').then(r=>r.json()).then(a=>{setChartCsrf(a.csrf||'');setAuth(!!a.authenticated)}).catch(()=>setAuth(false))},[]);
 if(auth===null)return <div className="trade-login">正在检查交易平台登录状态…</div>;
 return auth?<App onSessionEnd={()=>{setChartCsrf('');setAuth(false)}}/>:<TradeTerminal onAuthenticated={token=>{setChartCsrf(token);setAuth(true)}}/>;
}
function Entry({initialAuth}:{initialAuth?:import('./operatorLogin').LoginAuth}){
 const path=location.pathname.replace(/\/$/,'');
 return path==='/trade'?<TradeTerminal initialAuth={initialAuth}/>:secureChart?<SecureChart initialAuth={initialAuth}/>:<App/>;
}
export function mountMain(initialAuth?:import('./operatorLogin').LoginAuth){
 createRoot(document.getElementById('root')!).render(<ThemeProvider><Entry initialAuth={initialAuth}/></ThemeProvider>);
}

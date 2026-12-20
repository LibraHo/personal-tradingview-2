import {advancedFields,advancedValues,signalSettings} from './indicatorParameterModel';
import {tdxCatalog} from './tdxIndicators';
type Field={key:string;label:string;value:number;step?:number;max?:number;min?:number};
type Entry={label:string;pane:'main'|'separate';description:string;fields:Field[]};
export const advancedCatalog:Record<string,Entry>={
 NINE:{label:'神奇九转 · NINE',pane:'main',description:'将收盘价与前 4 根 K 线比较，连续高于时在主图上方计数，连续低于时在下方计数。第 6 根开始显示 1–6，第 9 根完成一组。中断时撤去未完成的一组；完成后若同向延续，从 1 重新计数。',fields:[]},
 MSIGM8:{label:'MACD突破',pane:'main',description:'MACD 柱拐点后的价位突破。默认用绿箭头标突破、红箭头标跌破，连线从前一根拐点 K 线到信号当根；未收线时会变化。默认有效 8 根（含拐点确认当根），缓冲比例 0.0003 = 0.03%。BUY/SELL 输出是原始突破触发，箭头另经有效期、扩张及重复过滤。',fields:advancedFields.MSIGM8},
 SIXPULSE:{label:'六脉神剑 · 六项共振',pane:'separate',description:'按 Mai 版本计算：MACD、KDJ、RSI、LWR、BBI、MTM 六排圆点或箭头。红色表示满足条件，绿色表示未满足，可改颜色。相等归绿，算不出的值显示灰点。递推平滑从首个有效值初始化，窗口不足不出信号。分数不是胜率，未收线时会变化。可在下方选择显示周期。',fields:advancedFields.SIXPULSE},
 KDJ:{label:'KDJ · 随机指标',pane:'separate',description:'K、D 按 1/N 递归平滑，初值 50；J=3K−2D，可超过 0–100。',fields:advancedFields.KDJ},
 MFI:{label:'MFI · 资金流量指标',pane:'separate',description:'典型价涨跌结合成交量，范围 0–100；不是账户资金净流入。',fields:advancedFields.MFI},
 KC:{label:'KC · Keltner 通道',pane:'main',description:'收盘价 EMA ± Wilder ATR 倍数，可分别调整均线与 ATR 周期。',fields:advancedFields.KC},
 SUPERTREND:{label:'Supertrend · 超级趋势',pane:'main',description:'Wilder ATR 趋势线，收盘越过最终边界时翻转；未收线时会随行情变化。',fields:advancedFields.SUPERTREND},
 SAR:{label:'SAR · 抛物线转向',pane:'main',description:'以圆点显示追踪价位；第二根确定初始方向，反转时重置加速因子。',fields:advancedFields.SAR},
 STOCHRSI:{label:'Stoch RSI · 随机 RSI',pane:'separate',description:'使用 Wilder RSI，再计算随机位置与 K/D 平滑；以 0–100 显示。',fields:advancedFields.STOCHRSI},
 HMA:{label:'HMA · Hull 均线',pane:'main',description:'WMA(2×WMA(C,N/2)−WMA(C,N),√N)，半周期向下取整，根号周期四舍五入。',fields:advancedFields.HMA},
 EXPMA:{label:'EXPMA · 指数平均线',pane:'main',description:'在主图叠加两条收盘价的指数移动平均线（EMA），默认快线 12 根、慢线 50 根。每条线以首根收盘价起算，随后每根按 2/(周期+1) 的权重向新收盘价更新。',fields:advancedFields.EXPMA},
 DEMA:{label:'DEMA · 双重指数均线',pane:'main',description:'2×EMA(C,N)−EMA(EMA(C,N),N)，减少平滑滞后。',fields:advancedFields.DEMA},
 TEMA:{label:'TEMA · 三重指数均线',pane:'main',description:'3×一级 EMA−3×二级 EMA+三级 EMA。',fields:advancedFields.TEMA},
 TRIX:{label:'TRIX · 三重平滑动量',pane:'separate',description:'三级 EMA 的单根变化率（%），附带 EMA 信号线。',fields:advancedFields.TRIX},
 PPO:{label:'PPO · 百分比价格振荡',pane:'separate',description:'快慢 EMA 差 / 慢 EMA ×100，含信号线与差值柱。',fields:advancedFields.PPO},
 AO:{label:'AO · 动量振荡',pane:'separate',description:'中间价 (H+L)/2 的快慢简单均线差；柱色按相邻值升降。',fields:advancedFields.AO},
 BIAS:{label:'BIAS · 乖离率',pane:'separate',description:'(收盘价 / 简单均线−1)×100。',fields:advancedFields.BIAS},
 ADL:{label:'ADL · 累积派发线',pane:'separate',description:'累计收盘在高低区间的位置×成交量；起点随加载历史变化。',fields:[]},
 CHO:{label:'CHO · 蔡金振荡',pane:'separate',description:'累积派发线的快慢 EMA 差。',fields:advancedFields.CHO},
 PVT:{label:'PVT · 价量趋势',pane:'separate',description:'累计收盘变动率×成交量，从已加载第一根的 0 开始。',fields:[]},
 BOP:{label:'BOP · 多空力量',pane:'separate',description:'(收盘−开盘)/(最高−最低)，平价 K 线记 0。',fields:[]},
 BBW:{label:'BBW · 布林带宽',pane:'separate',description:'(布林上轨−下轨)/中轨×100，使用总体标准差。',fields:advancedFields.BBW},
 BBP:{label:'%B · 布林位置',pane:'separate',description:'(收盘−下轨)/(上轨−下轨)，下轨为 0，上轨为 1。',fields:advancedFields.BBP},
 AROON:{label:'Aroon · 趋势时效',pane:'separate',description:'最近高低点距当前的根数，范围 0–100；相同极值取最近一根。',fields:advancedFields.AROON},
};
advancedCatalog.KDJ_CANDLE = {
 ...advancedCatalog.KDJ, fields:advancedFields.KDJ_CANDLE, label:'KDJ · 主图信号染色', pane:'main',
 description:'默认在低位金叉、高位死叉当根染色。主图标识可调整交点门槛、显示方式和颜色。交点按前后两根的 K、D 值线性插值，未收线时可能变化。',
};
advancedCatalog.KDJ = {
 ...advancedCatalog.KDJ,
 description:advancedCatalog.KDJ.description+' 副图同时检查三线间距（最高值减最低值）。K、D 同在高位（≥75）或低位（≤25），且间距连续达标时，在确认当根标注粘合，底色延续到最后一根符合条件的收线。下一根出现后确认前一根。',
};
advancedCatalog.SIXPULSE_SIGNAL={...advancedCatalog.SIXPULSE,label:'六脉神剑 · 主图上下车',pane:'main',description:'独立设置本指标的各项周期。红色代表满足该项条件，不是 K 线涨跌色。已确认信号仍会受历史补齐或行情校正影响。'};
Object.assign(advancedCatalog,Object.fromEntries(Object.entries(tdxCatalog).map(([name,item])=>[name,{label:item.label,pane:item.pane,description:item.description,fields:[]}])));
export const advancedDefaults=Object.fromEntries(Object.entries(advancedCatalog).map(([name,v])=>[name,Object.fromEntries(v.fields.map(f=>[f.key,f.value]))]));
export function advancedParams(name:string,input:Record<string,unknown>):Record<string,number>|null{
 if(!Object.hasOwn(advancedCatalog,name))return null;
 const result=advancedValues(name,input);
 if(name==='SIXPULSE_SIGNAL')signalSettings(input);
 return result;
}

export function editAdvanced(name:string,current:Record<string,unknown>,key:string,text:string){
 const next={...current,[key]:Number(text)};
 advancedValues(name,next,!text);
 if(name==='SIXPULSE_SIGNAL')signalSettings(next);
 // Defaults are for computation. Persist only the user edit and existing keys.
 return JSON.stringify(next);
}

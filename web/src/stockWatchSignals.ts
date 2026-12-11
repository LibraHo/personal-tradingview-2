import {operand,type Rule} from './scanner';

type Signal={label:string;detail:string;rule:Rule};
function compare(label:string,detail:string,name:string,line:string,op:string,rightLine:string|number,rightName=name):Signal {
  const right=typeof rightLine==='number'?{...operand('NUMBER'),value:rightLine}:{...operand(rightName),line:rightLine};
  return {label,detail,rule:{left:{...operand(name),line},op,right}};
}
const structure=(line:string,detail:string)=>compare(line,detail,'MACD',line,'eq',1);
function crosses(name:string,a:string,b:string,left:string,right:string){
  return [compare('金叉',left+' 上穿 '+right,name,a,'cross_above',b),compare('死叉',left+' 下穿 '+right,name,a,'cross_below',b)];
}
function channel(name:string){
  return [compare('突破上轨','收盘价上穿上轨','PRICE','close','cross_above','upper',name),compare('跌破下轨','收盘价下穿下轨','PRICE','close','cross_below','lower',name)];
}
export const signalGroups:Record<string,Signal[]>={
  MACD:[
    compare('金叉','DIF 上穿 DEA','MACD','macd','cross_above','signal'),
    compare('死叉','DIF 下穿 DEA','MACD','macd','cross_below','signal'),
    structure('顶背离','价格高点抬高，DIF 高点降低'),
    structure('底背离','价格低点降低，DIF 低点抬高'),
    structure('底部钝化','收盘价创新低，DIF 低点未同步降低'),
    structure('顶部钝化','收盘价创新高，DIF 高点未同步抬高'),
    structure('底部结构','底部钝化后，DIF 转升确认'),
    structure('顶部结构','顶部钝化后，DIF 转降确认'),
    structure('底部钝化消失','DIF 跌破参考低点'),
    structure('顶部钝化消失','DIF 突破参考高点'),
  ],
  KDJ:[
    compare('超卖','K 值 ≤ 20','KDJ','k','lte',20),
    compare('超买','K 值 ≥ 80','KDJ','k','gte',80),
    compare('金叉','K 线上穿 D 线','KDJ','k','cross_above','d'),
    compare('死叉','K 线下穿 D 线','KDJ','k','cross_below','d'),
  ],
  '均线':[
    compare('上穿均线','收盘价上穿 MA20','PRICE','close','cross_above','main','SMA'),
    compare('下穿均线','收盘价下穿 MA20','PRICE','close','cross_below','main','SMA'),
  ],
  RSI:[
    compare('超卖','RSI ≤ 30','RSI','main','lte',30),
    compare('超买','RSI ≥ 70','RSI','main','gte',70),
  ],
  EMA:[
    compare('上穿 EMA20','收盘价上穿 EMA20','PRICE','close','cross_above','main','EMA'),
    compare('下穿 EMA20','收盘价下穿 EMA20','PRICE','close','cross_below','main','EMA'),
  ],
  '布林带':channel('BOLL'), '肯特纳通道':channel('KC'),
  '成交量':[
    compare('突破均量','成交量上穿 20 根均量','VOLUME','volume','cross_above','average'),
    compare('跌破均量','成交量下穿 20 根均量','VOLUME','volume','cross_below','average'),
  ],
  'DMI':crosses('DMI','plus_di','minus_di','+DI','−DI'),
  'Vortex':crosses('VORTEX','VI+','VI-','VI+','VI−'),
  'Aroon':crosses('AROON','up','down','Aroon Up','Aroon Down'),
  TRIX:crosses('TRIX','main','signal','TRIX','信号线'),
  PPO:crosses('PPO','main','signal','PPO','信号线'),
  MFI:[compare('超买','MFI ≥ 80','MFI','main','gte',80),compare('超卖','MFI ≤ 20','MFI','main','lte',20)],
  AO:[compare('上穿零轴','动量柱由负转正或由零转正','AO','hist','cross_above',0),compare('下穿零轴','动量柱由正转负或由零转负','AO','hist','cross_below',0)],
  '六脉':[
    compare('刚变六红','红灯数达到 6','SIXPULSE','REDS','reach',6),
    compare('刚变六绿','绿灯数达到 6','SIXPULSE','GREENS','reach',6),
  ],
};


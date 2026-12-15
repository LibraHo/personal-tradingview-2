import type {GuideBlock} from './indicatorSearch';

type Entry = {title:string; keywords:string; blocks:GuideBlock[]};
const heading=(text:string):GuideBlock=>({tag:'strong',text});
const paragraph=(text:string):GuideBlock=>({tag:'p',text});
const usage:GuideBlock[]=[
 heading('在哪里打开'),
 paragraph('在 A 股日线下，进入「指标管理 → 指标模板」，选择「A股日线 · 妖启通道（量价版）」。套用模板会替换当前指标组合，如有自定义调整，请先另存模板。'),
 {tag:'a',text:'查看通达信原版介绍',href:'https://www.haoyundada.com/59180.html'},
];

// These are template guides only. They are not built-in indicators or scanner rules.
export const templateGuides:Record<string,Entry>={
 YAOQI_CHANNEL:{
  title:'妖股通道 · 日线主图',keywords:'妖启通道 妖股通道Z 上轨 下轨 强弱分水岭',
  blocks:[
   paragraph('主图用两组通道观察价格位置。先看 25 日下轨的方向，再看收盘价相对短期分水岭的位置。潜伏和加速信号显示在「潜伏主升」副图。'),
   heading('五条线怎么算'),
   paragraph('每天取最高价与最低价的平均值，再取最近 25 日的简单平均。上轨取这个均值的 115%，下轨取 95%。'),
   paragraph('每天取开盘价与收盘价的平均值，再取最近 5 日的简单平均。次上轨取这个均值的 106%，次下轨取 98%，两线的中点就是强弱分水岭（102%）。'),
   heading('读图示例'),
   paragraph('如果 25 日均值为 10 元，上下轨分别为 11.50 元和 9.50 元。收盘站上下轨只满足潜伏条件中的一项，还要看下轨是否抬升及近期强势日的分布。'),
   ...usage,
  ],
 },
 YAOQI_SIGNAL:{
  title:'潜伏主升 · 1 潜伏 / 2 加速',keywords:'妖启通道 妖启潜伏 主升加速 潜伏主升X',
  blocks:[
   paragraph('副图中，1 表示妖启潜伏，2 表示主升加速。两条线都为 0 时，当日没有触发。数字只区分类型，不能用来比较涨幅或成功率。'),
   heading('1 · 妖启潜伏'),
   paragraph('强势日指收盘等于当日最高价、较前收盘上涨至少 9.8% 的交易日。最近 2 日至少有 1 个强势日，最近 3 日少于 2 个。通过去重后，还要求收盘高于 25 日下轨，且下轨高于前一日。'),
   heading('2 · 主升加速'),
   paragraph('最近 3 日至少有 2 个强势日，最近 4 日少于 3 个。通过去重后，当天还须收在最高价且涨幅严格大于 9.7%。这一路不要求下轨抬升。'),
   heading('为什么有时没有信号'),
   paragraph('两类候选分别去重。保留一次后跳过接下来 13 根日线，并要求含当天的最近 18 根中只有这一次保留记录。去重先于最后的价格判断，因此未显示的候选也可能影响后续信号。'),
   paragraph('固定涨幅门槛不会随板块或 ST 状态调整。盘中信号可能变化，请按收盘结果核对。模板只提供图表信号，未接入自动选股或预警。'),
   ...usage,
  ],
 },
 YAOQI_VOLUME:{
  title:'妖股资金流 · 量价估算（万手）',keywords:'妖启通道 妖股资金流F 估买 估卖 成交量 底部抄底 WINNER',
  blocks:[
   paragraph('副图显示成交万手、估买万手和估卖万手。估卖以负值画在零线下方。估买与估卖的绝对值相加等于总成交量。'),
   heading('如何估算'),
   paragraph('OpenD 成交量按股计，除以 100 万换算为万手。按当日高低价差与开收盘价差分配成交量。阳线偏向买方，阴线偏向卖方，开收相同时各分一半。'),
   paragraph('例如总量 12 万手，最高 11 元、最低 10 元，开盘 10.2 元、收盘 10.7 元，图中估买为 8 万手、估卖为 −4 万手。'),
   heading('数据限制'),
   paragraph('这些数值由日线估算，不能当作逐笔主动成交、真实资金净流入或主力持仓。量价版未包含原版的实时预测量、流通盘和筹码提示。'),
   paragraph('另一个指标「底部抄底」需要逐日计算四个价位的获利筹码比例（WINNER）。当前 OpenD 仅提供筹码汇总快照，无法还原历史信号，因此未安装。'),
   ...usage,
  ],
 },
};

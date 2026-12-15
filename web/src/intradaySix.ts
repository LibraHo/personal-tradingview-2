import type {TdxEntry} from './tdxIndicators';

const red='#ef5350',green='#26a69a',gold='#e9ab32',pink='#ec62bc',blue='#498ddd';
const plot=(color:string,kind='line')=>({kind,color});
const signal=(text:string,color:string,down=false)=>({text,color,down});
function entry(label:string,description:string,plots:TdxEntry['plots'],signals:TdxEntry['signals']={},main=false,extra:string[]=[]):TdxEntry {
 return {label:label+' · 分时六件套',market:'CN',symbolPattern:'^(SH[.]6|SZ[.][03])[0-9]{5}$',period:'1m',
  source:'https://www.haoyundada.com/24954.html',pane:main?'main':'separate',
  description:'沪深 A 股 1 分钟适配版，按北京时间逐日重算。'+description,
  plots,signals,outputs:Object.fromEntries([...Object.keys(plots),...Object.keys(signals),...extra].map(k=>[k,null]))};
}
// Order and line names match intraday_six in the Rust chart engine.
export const intradaySix:Record<string,TdxEntry>={
 FS_BURST:entry('分时抓涨','黄线为收盘价按股数加权的均价。价量齐创新高、均量连升且涨幅不超过 2.5% 时标记起爆。需前日 15:00 收盘及当日连续数据。省略回填线和筹码评分。',{分时均价:plot(gold)},{起爆:signal('起爆',red)},true),
 FS_EYE:entry('分时鹰眼','粉柱反映近 38 根最低价异动及其衰减，不能判断主力身份。分母为零时留空。',{低点异动:plot(pink,'hist')}),
 FS_MACD:entry('分时 MACD','采用 12、26、9 参数。对比两次同向交叉的价格和 DIF，零轴下看底背离，零轴上看顶背离。',{柱值:plot(red,'hist'),DIF:plot(blue),DEA:plot(gold)},{底背离:signal('底背离',red),顶背离:signal('顶背离',green,true)}),
 FS_STRENGTH:entry('分时强弱','上涨分钟成交额减下跌分钟成交额。差额为正时现价标红，为负标绿。黄虚线为运行最高收盘价。未使用通达信安全评分。',{现价:plot(blue),最高收盘:plot(gold,'dotted')},{},false,['涨跌额差万']),
 FS_ENERGY:entry('分时量能','按手数除以价格再除以 3 分组，能量为大额涨跌权重差占比。起爆要求量增至少 10% 且有昨收。攻击仅取上涨量突破当日此前下跌量峰值且成交超 1200 万，未使用安全评分。',{暴涨能量:plot(gold)},{强起爆:signal('强起爆',pink),攻击:signal('攻击',red)}),
 FS_AMOUNT:entry('分时成交量','柱高为实际成交额（万元），红涨绿跌，灰色持平。两条线分别为当日和最近 60 根的最高成交额。',{成交额万:plot(blue,'hist'),日内峰值:plot(pink,'dotted'),近60峰值:plot(gold,'dotted')}),
};


# NAS Market 图表库

独立 Rust crate，编译为 WebAssembly。当前调用方包括交易账本的成交日图、看盘主图和蜡烛着色叠加层。Rust 管理 OHLC、可见范围、价格变换、刻度、蜡烛和十字光标。浏览器绑定负责 Canvas、交易所时区文本和指针事件。各主图的手势状态独立；指标折线路径和信号文字筛选在同步绘制时复用 WASM 工作内存。看盘主图从本 crate 的默认配置创建 V2 价格轴、时间轴和窗格。Rust 负责横向坐标变换、指针命中、初始可见范围、自由视口的滚轮导航和主窗格双指缩放、延长交易时段底色的分组与裁剪、可见高低价标签的筛选与定位、主图桌面拖动与右侧线性价格轴的缩放，以及普通、对数、百分比和以 100 为基准的 OHLC 投影和位图绘制。宿主提供参考价格对应的屏幕端点，保留窗格边距和各序列的可见基准。对数模式还使用三个固定参考价格识别共用价格轴当前的对数偏移。参考点退化或轴模式无法校准时，绑定使用原有价格坐标。指标柱状图使用 Rust 对齐相邻柱的像素边界并绘制正负柱体。直线、阶梯线、曲线和散点的绘制与命中、单点宽度、变色虚线的相位以及信号文字的避让由 Rust 计算。浏览器提供价格轴位置、文字宽度和序列颜色。画线的时间投影和吸附、趋势线延长与端点校验、对象命中选择和测量标签布局也使用该 crate。多图共享的 Rust 状态记录哪些视图已加载、何时传播时间范围以及是否正在处理其他视图的事件。主看盘图的迁移范围见 [设计文档](../../docs/DESIGN.md)。

在仓库根目录重建嵌入前端的引擎：

```bash
rustup target add wasm32-unknown-unknown
cargo build --manifest-path native/chart/Cargo.toml --release --locked --target wasm32-unknown-unknown
cp native/chart/target/wasm32-unknown-unknown/release/nas_market_chart.wasm web/src/wasm/candles.wasm
node web/test-rust-candles.mjs
(cd web && npm run build)
```


在安装前端依赖和 Chromium 或 Google Chrome 的云环境运行 `python scripts/check_main_candles.py`。脚本用同一浏览器并排创建旧版蜡烛序列和 Rust 序列，在 1×、2× 像素比下逐像素比较整图，并核对指定 K 线的时间和价格坐标。独立图表库的位图规则沿用 Lightweight Charts 5.2.1 的蜡烛宽度与像素对齐约定。许可证见 [Apache 2.0](LICENSE-lightweight-charts)。

主图由 `web/src/chartState.ts` 和 `timeAxis.ts` 启动。`paneSurface.ts`、`priceWidget.ts`、`timeWidget.ts` 和 `chartInput.ts` 分别管理窗格、价格轴、时间轴与浏览器事件。`seriesPane.ts` 接入指标和蜡烛序列。生产页面保留 fancy-canvas，Lightweight Charts 仅用于开发期类型和对照。构建插件检查最终模块清单。

`python scripts/check_main_candles.py --series-only` 可单独验证序列、主副图操作、订阅、点击和移除，不启动完整像素回放。

主图时间轴通过 web/src/timeAxis.ts 使用 Rust 计算 UTC 日历边界和刻度权重，并按当前间距筛选可见标签的候选位置。Rust 同时处理交易日 UTC 转换、刻度类型及日期模板。浏览器提供地区月份名称、Intl 刻度格式和标签回调。对照包括跨年、世纪闰年、亚秒、历史前插、尾部截断、空白槽与均匀分布设置。

主副窗格网格和十字光标线使用 pane_lines.rs。宿主提供每个窗格的刻度、指针位置和样式。Rust 对齐位图坐标、计算线宽和虚线，再由 Canvas 描边。浏览器测试切换线型、粗细、显隐和光标模式，并核对程序联动与鼠标移动。

磁吸模式按可见序列的屏幕距离选择候选价格。OHLC 模式保留原始开盘价；直方柱只提供柱值。相同距离保留 V1 的序列和 OHLC 顺序。对照包括主副图、隐藏序列、独立价格轴和真实鼠标移动。

价格轴按最小报价单位、窗格高度和标签密度选择刻度，支持十进制和分数报价、对数轴的间距重算、负价格以及边缘刻度。Rust 计算和筛选候选值，浏览器提供坐标投影、数字格式和文本绘制。逐像素对照额外比较传给价格格式化函数的数值序列。

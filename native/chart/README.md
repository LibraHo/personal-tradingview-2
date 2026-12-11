# NAS Market 图表库

独立 Rust crate，编译为 WebAssembly。当前调用方为交易账本的成交日图。Rust 管理 OHLC、可见范围、价格变换、刻度、蜡烛和十字光标。浏览器绑定负责 Canvas、交易所时区文本和指针事件。每张图独享一个 WASM 实例。主看盘图的迁移范围见 [设计文档](../../docs/DESIGN.md)。

在仓库根目录重建嵌入前端的引擎：

```bash
rustup target add wasm32-unknown-unknown
cargo build --manifest-path native/chart/Cargo.toml --release --locked --target wasm32-unknown-unknown
cp native/chart/target/wasm32-unknown-unknown/release/nas_market_chart.wasm web/src/wasm/candles.wasm
node web/test-rust-candles.mjs
(cd web && npm run build)
```

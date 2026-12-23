# NAS Market 开发规范

默认开发 NAS Market V2。V1 停止开发，只有用户明确指定时才处理 V1。保留已发布的版本标签。

## Rust 优先

- 服务端计算、数据校验、指标、业务规则和性能敏感逻辑优先使用 Rust，浏览器端优先复用 Rust/WASM。
- 新增 Python 或 TypeScript 实现前，需要说明具体优势并提供可验证的依据。可以是现有接口的运行时要求、浏览器 DOM 与 React 生命周期约束、跨边界开销或对比测试。仅凭熟悉某种语言不足以作为依据。
- 已有 Python 和 TypeScript 适配层保持精简。迁移后用边界样例和回归测试对照既有结果，核实部署产物确实加载新 Rust 模块。
- NAS 只维护 8088 的 V2 行情服务，保留数据挂载和 OpenD。发布不得带入私有配置、凭据和个人数据。

## 缠论画线验收

- 切换 8088 前运行 `node web/test-chan-geometry.mjs` 和 `python scripts/review_features.py --check-chan-image`。测试失败时保留当前服务，修复并复测。切换前核对候选镜像 ID 与测试输出一致。
- 修改缠论算法或画线时，补充能够复现原问题的回归样例。对实际行情逐根遮挡未来数据，检查端点、框线和候选信号的依据。真实行情样本仅在本地使用。

## 版本发布

- 首页只保留项目用途、界面预览、快速开始和文档入口。操作说明放在 [使用指南](docs/GUIDE.md)，每个正式版本的更新说明发布到 [GitHub Releases](https://github.com/LibraHo/personal-tradingview-2/releases)。
- 版本号以 `web/package.json` 为准。在 `web/` 执行 `npm version <版本号> --no-git-tag-version` 和 `npm run build:static`。修复递增修订号，兼容功能递增次版本，不兼容变更递增主版本。
- 验收通过后核对页面、Git 标签和镜像版本一致。推送发布提交和对应的 `v主版本.次版本.修订号` 标签，使用 `gh release create <标签> --verify-tag --title <标题> --notes-file <更新说明文件>` 发布正式 Release。用中文说明用户能做什么、从哪里打开，以及默认行为或升级注意事项。核对 Release 已公开且指向本次提交。

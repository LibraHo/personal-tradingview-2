# NAS Market V2

把 A 股和美股看盘工具部署在自己的 NAS 上。连接 [moomoo OpenD](https://github.com/LibraHo/moomoo-opend-docker) 后，用电脑或手机浏览器就能看行情、设提醒、做复盘。

[部署指南](docs/GUIDE.md#部署) · [从 V1 迁移](docs/GUIDE.md#从-v1-迁移) · [使用手册](docs/GUIDE.md#功能与交互) · [更新说明](https://github.com/LibraHo/personal-tradingview-2/releases)

![NAS Market 看盘界面，使用模拟行情展示自选列表、K 线、均线和 MACD](docs/market-demo.png)

## 能做什么

- **看盘**　同屏对照多个周期的 K 线，画支撑和压力线，保存常用指标组合。
- **盯盘**　按条件扫描自选股或板块，关闭网页后，NAS 仍能持续监控并发送提醒。
- **复盘**　把交易计划、图表和成交记录放在一起，回看每天和每周的执行情况。

## 快速开始

准备好 Docker Compose 和已登录的 OpenD。在仓库根目录复制 `.env.example` 为 `.env`，按[部署指南](docs/GUIDE.md#从零部署看盘)配置网络、密钥和访问地址。没有 `moomoo-opend:local` 基础镜像时，在 [Compose 文件](docker-compose.yml) 中将 `Dockerfile.nas` 改为 `Dockerfile`。

```sh
docker compose up -d --build market
```

默认在本机打开 `http://127.0.0.1:8088`。局域网访问需配置 `WEB_BIND`。**请勿将看盘端口直接暴露到公网。**

[可选交易台](TRADING.md) · [行情源与权限](docs/GUIDE.md#opend-行情与权限) · [API](docs/GUIDE.md#数据与-api) · [开发与验收](docs/GUIDE.md#开发与验收)

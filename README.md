# CLO Mac · 家庭财富终端

Compound Life 的 macOS 菜单栏客户端。屏幕右上方显示组合盈亏，涨红跌绿，点一下查看净资产、可投资资产、估值状态与待办。账本、网页工作台和 API 由 [CLO WEB](https://github.com/briskkk/compounding-life-os) 提供。

[本机安装](#本机安装) · [日常使用](#日常使用) · [本地开发](#本地开发) · [连接本地或自托管服务](#连接本地或自托管服务)

## 本机安装

### 1. 准备环境并获取源码

需要 macOS 12 或更新版本、Xcode Command Line Tools、[Rust](https://rustup.rs/) 1.90 或更新版本、[Node.js](https://nodejs.org/) 22 或 24。没有安装 Command Line Tools 时，先运行 `xcode-select --install`。构建出来的 `.app` 使用当前 Mac 的架构。

```bash
git clone https://github.com/briskkk/clo-mac.git
cd clo-mac
npm ci
npm run build
```

构建包位于 `src-tauri/target/release/bundle/macos/家庭财富终端.app`。日常使用推荐安装到个人应用目录 `~/Applications`，这样 Finder 和 Spotlight 都有固定的启动位置。

### 2. 安装并启动

如果已有版本在运行，先在菜单栏金额上右键，选择底部的「退出」。在仓库根目录运行以下命令。它会复制构建包、做本机临时签名、备份旧版并在后台启动新版。

```bash
(
  set -e
  CLO_SOURCE="src-tauri/target/release/bundle/macos/家庭财富终端.app"
  CLO_APP_DIR="$HOME/Applications"
  CLO_INSTALLED="$CLO_APP_DIR/家庭财富终端.app"
  mkdir -p "$CLO_APP_DIR"

  CLO_STAGE_DIR="$(mktemp -d "$CLO_APP_DIR/.clo-stage.XXXXXX")"
  CLO_STAGED="$CLO_STAGE_DIR/家庭财富终端.app"
  ditto "$CLO_SOURCE" "$CLO_STAGED"
  codesign --force --sign - "$CLO_STAGED"
  codesign --verify --strict "$CLO_STAGED"

  if [ -e "$CLO_INSTALLED" ]; then
    mkdir -p "$CLO_APP_DIR/.clo-backups.noindex"
    CLO_BACKUP="$(mktemp -d "$CLO_APP_DIR/.clo-backups.noindex/previous.XXXXXX")"
    mv "$CLO_INSTALLED" "$CLO_BACKUP/"
    printf '旧版本备份在 %s\n' "$CLO_BACKUP"
  fi

  mv "$CLO_STAGED" "$CLO_INSTALLED"
  rmdir "$CLO_STAGE_DIR"
  open -g "$CLO_INSTALLED"
)
```

以后可以在 Finder 按 `⌘⇧G` 输入 `~/Applications`，双击「家庭财富终端」，或运行 `open -g "$HOME/Applications/家庭财富终端.app"`。升级时在仓库里先运行 `git pull --ff-only`，再运行 `npm ci`、`npm run build` 并重复安装步骤。安装成功后，可在 Finder 将仓库里的构建包移到废纸篓，避免 Spotlight 显示多个同名应用。

本机临时签名适用于在自己 Mac 上从源码构建并安装。公开分发需要另外处理 Developer ID 签名与公证。

## 日常使用

1. 在屏幕右上角找到「请登录」或盈亏金额。默认使用 [CLO WEB 正式服务](https://www.huayanpei.com)，直接使用现有 CLO 账号即可。
2. 左键打开概览，点「打开工作台」登录。同步成功后，概览底部的「家庭资产」打开总览，「看盘」打开当前投资工作台。点击待核对事项可打开对应处理页。
3. 右键可继续浏览已打开的工作台，也可以「立即刷新」、切换服务器或退出登录。选择「退出」可关闭应用。

A 股、港股、美股任一市场处于常规交易时段时，客户端每 60 秒拉取一次摘要。三个市场都休市时，每 15 分钟拉取一次，临近开盘会提前拉取。交易时段按工作日计算，包含美股夏令时调整。摘要读取失败时，菜单栏显示上一次结果并标「旧」，按 5 秒、15 秒、30 秒、之后 60 秒的间隔重试。成功后恢复正常刷新节奏。实际行情时间和同步时间可以在概览中分别查看。

## 投资日报

菜单栏概览和「工具 → 投资日报」（`⌘⇧D`）打开本地投资日报窗口。网页看盘已不再提供日报预览。日报包含当日盈亏、分时曲线、收益 TOP 5 和当日买卖操作，使用宋体与衬线数字。点击「复制图片」或「保存 PNG」即可用于视频附图；操作区不显示交易时间，图片不含净资产、账户和份额。

实时口径读取 `GET /api/desktop/daily-report`。自选日期读取 `GET /api/desktop/daily-report-snapshot`，在本机按市场交易日或北京归属日重算，并用快照里的分钟点画分时。缺行情不补零，分钟点不足或曲线末点对不上总收益时不画假线。估算、估值缺口和跨归属日状态保留短提示。待确认操作单独标注。切换家庭、服务器或退出登录后，旧日报不可导出。多笔操作和长名称自动扩展图片高度。

「保存 PNG」使用系统保存面板，「复制图片」写入剪贴板。详见[需求与接口](docs/investment-daily.md)。本机浏览器设计预览可运行 `node scripts/dev-server.mjs` 后访问 `http://127.0.0.1:31420/report.html?demo=1`，明确标记演示数据。

## 本地开发

在仓库根目录运行。调试包与安装版使用相同的应用标识，先退出已运行的安装版。

```bash
npm ci
npm test
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
npm run dev
```

开发脚本构建并打开 `src-tauri/target/debug/bundle/macos/家庭财富终端.app`。修改 Rust 源码后会重新构建，按 `Ctrl+C` 停止调试。通过 `.app` 启动可以使用 macOS 菜单栏功能。开发脚本的静态页面默认用 `127.0.0.1:31420`，端口冲突时运行 `CLO_DEV_PORT=31421 npm run dev`。

## 连接本地或自托管服务

- **本机开发服务**。在另一个终端按 [CLO WEB 快速开始](https://github.com/briskkk/compounding-life-os#快速开始)启动 Web 服务，地址为 `http://localhost:3000`。正式安装版可在菜单栏右键选「本机开发 localhost:3000」，调试版也可用 `CLO_BASE_URL=http://localhost:3000 npm run dev` 启动。切换服务器后，需要使用该服务器的账号登录。
- **自托管 HTTPS 服务**。按 [CLO WEB 部署指南](https://github.com/briskkk/compounding-life-os/blob/main/DEPLOY-TENCENT-CLOUD.md)部署后，把你的 HTTPS 域名加入 [桌面会话白名单](src-tauri/capabilities/remote-session.json)的 `remote.urls`，然后重新构建并安装。先退出已运行的客户端，再运行 `open -g --env CLO_BASE_URL=https://clo.example.com "$HOME/Applications/家庭财富终端.app"`。将示例域名替换为你的地址。使用域名和有效 HTTPS 证书。
- **兼容旧服务端**。桌面摘要接口尚未部署时，客户端会尝试读取移动端摘要，并显示「估值状态未提供」。升级 CLO WEB 后可使用完整的桌面估值和待办信息。

登录态按服务器地址保存在系统钥匙串。应用配置目录中的 `config.json` 保存服务器地址及各家庭最近的待办提醒基线。

## 服务端接口

| 用途 | 接口 |
| --- | --- |
| 盈亏、资产与估值证据 | `GET /api/desktop/glance`（`dayPct` 为百分数，`1` = `1%`），旧服务端兼容 `/api/mobile/summary` |
| 实时投资日报 | `GET /api/desktop/daily-report` |
| 自选日期日报输入 | `GET /api/desktop/daily-report-snapshot?date=YYYY-MM-DD` |
| 基金确认、定投核对和账户对账待办 | `GET /api/desktop/tasks` |
| 登录与登出 | `POST /api/auth/login`、`POST /api/auth/logout` |
| 切换家庭 | `POST /api/family/switch` |

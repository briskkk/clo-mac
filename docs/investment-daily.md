# 投资日报

用于「复利生活」视频附图的截图功能。设计参考：[最终设计稿](design/investment-daily-reference.png)，实际渲染见[导出示例](design/investment-daily-preview.png)；图片均为演示数据。

## 已确认内容

- 纸白底、宋体标题及正文、衬线数字；克制的字号和字重，细分隔线。
- 复利生活、日报日期、投资日报标题、当日盈亏及收益率。
- 沿用 Web 看盘的组合当日盈亏分时曲线，放在摘要下方：细线、淡填充、零轴及精简坐标。
- 收益 TOP 5：按当日盈利金额降序，资产名、人民币收益额、当日收益率；同资产跨账户合并。正收益不足五项不补齐，亏损日无正收益显示空态。
- 其余持仓收益，与榜单合计对上组合总收益。
- 今日操作：买入/卖出、资产名、人民币成交额；**不显示操作时间**。没有操作显示空态，待确认必须短标注。
- 去掉英文副标题、排序说明、长解释和免责声明，只保留必要的估值状态。
- 预览、刷新、复制图片、保存 PNG。默认 1080×1440；长名称换行，多笔操作增加高度，不静默截断。

## 数据边界

复用真实账本与现有行情，禁止把设计稿数字当作生产兜底。净资产、账户、份额与成本不进入图片。操作金额与收益分离。所有日期显式北京时间；收益所属日与操作自然日不一致时保留短提示。缺失盈亏保持 null。无分钟数据或曲线末点无法与汇总对齐时不伪造走势。

## 当前接口

`GET /api/desktop/daily-report`，仅真实 Cookie / Bearer Session，禁止全局 Key，VIEWER 可读，private/no-store，家庭取会话。

```ts
{
  ok: true,
  scope: { userId: string, familyId: string, familyName?: string },
  report: {
    date: string, // 北京操作自然日 YYYY-MM-DD
    pnl: number | null, // 人民币
    pct: number | null, // 百分数：1 = 1%
    valuation: {
      asOfDate: string | null,
      quoteAsOf: string | null,
      syncedAt: string,
      status: 'LIVE' | 'ESTIMATED' | 'SETTLED' | 'PARTIAL' | 'UNAVAILABLE',
      coveragePct: number | null,
    },
    leaders: { assetId: string, name: string, pnl: number, pct: number | null }[],
    remainingPnl: number | null,
    curve: { t: number, pnl: number }[], // UTC epoch ms，坐标显示北京时间
    curveStatus: 'AVAILABLE' | 'UNAVAILABLE',
    operations: { name: string, side: 'BUY' | 'SELL', amount: number, pending: boolean }[],
  },
}
```

服务端实现在 [CLO WEB](https://github.com/briskkk/compounding-life-os) 的 `src/lib/engine/daily-report.ts`、`src/lib/services/daily-report-series.ts`、`src/app/api/desktop/daily-report/route.ts`。计算复用 `buildDesktopGlance`、`observeLivePortfolio`、`buildIntradayCurves` 与现有分钟行情提供器，无新账本、schema 或交易写入。

自选日期使用 `GET /api/desktop/daily-report-snapshot?date=YYYY-MM-DD`。接口返回同一家庭的场次起末持仓、原币收盘或当前报价、前收、有效流水、汇率及期初现金等数据。客户端从这份快照选择场次，重算金额、百分比和榜单。选市场交易日时用美东同日期场次，选北京归属日时用美东前一日场次。场外基金沿用净值所属日，买卖列表按选中口径归属。

自选日报收益率以选定各场次的期初持仓和北京当日期初现金、手动估值及在途为基准。交易金额从标的损益中剔除，费用和分红计入。场次行情不齐时标出缺口，缺乏期初市值或汇率时留空收益率。自选快照暂不提供分钟曲线。

Mac 预览和 PNG 渲染：`ui/report.html`、`ui/report-renderer.mjs`。`report-renderer.mjs` 可供 Web 端评估复用，包含数据完整性检查、换行与动态图高。Mac 原生导出在 `src-tauri/src/report.rs`，令牌不进本地页面；导出绑定登录、服务器、家庭与快照版本，切换状态后失效。

`report-demo.mjs` 只用于显式 `report.html?demo=1` 的浏览器设计预览，真实客户端不会回落到示例。

## 上线与验证

服务端与[网页日报](https://huayanpei.com/watch/daily)已于2026-11-27上线。2026-11-30复核：安装版包含日报命令，生产接口使用现有会话返回200，数据通过客户端校验。估值不完整或无分钟数据时保留空态，不能把接口可用等同于所有行情齐全。

本地视觉和边界状态验证见仓库根目录 `design-qa.md`。原生系统保存面板和剪贴板粘贴仍需单独做端到端验收；构建、解析校验和浏览器PNG导出不替代该项验证。

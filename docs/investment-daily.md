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

网页看盘不再渲染日报。`/watch/daily` 会跳回看盘，`/watch?report=1` 只打开普通看盘。Mac 在本地窗口绘制，会话令牌不进入日报页面。

`GET /api/desktop/daily-report`，仅真实 Cookie / Bearer Session，禁止全局 Key，VIEWER 可读，private/no-store，家庭取会话。实时口径直接使用这份已经算好的日报。`dayPct` / `pct` 都是百分数（`1` = `1%`）。`simulated: true` 时图片注明模拟行情。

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
    simulated?: boolean,
  },
}
```

服务端实现在 [CLO WEB](https://github.com/briskkk/compounding-life-os) 的 `src/lib/engine/daily-report.ts`、`src/lib/services/daily-report-series.ts`、`src/app/api/desktop/daily-report/route.ts`。计算复用 `buildDesktopGlance`、`observeLivePortfolio`、`buildIntradayCurves` 与现有分钟行情提供器，无新账本、schema 或交易写入。

自选日期使用 `GET /api/desktop/daily-report-snapshot?date=YYYY-MM-DD`。接口返回同一家庭的场次起末持仓、原币收盘或当前报价、前收、有效流水、汇率、期初现金，以及场次分钟点 `{ t, price }`。客户端从这份快照选择场次，重算金额、百分比和榜单。选市场交易日时用美东同日期场次，选北京归属日时用美东前一日场次。场外基金沿用净值所属日，买卖列表按选中口径归属。

自选日报收益率以选定各场次的期初持仓和北京当日期初现金、手动估值及在途为基准。交易金额从标的损益中剔除，费用和分红计入。场次行情不齐时标出缺口，缺乏期初市值或汇率时留空收益率。至少两个分钟点时，末点价格改写为该场收盘，再合成组合分时；末点与总收益对不上，或分钟点不足时留空曲线，不画平线。

菜单和概览打开本地日报窗口，不把主工作台导航到已失效的网页日报。导出前复核用户、家庭及快照版本。主窗口仍只接受当前工作台看盘页上、文件名符合日报规则的 blob PNG。

`report-demo.mjs` 只用于显式 `report.html?demo=1` 的浏览器设计预览，真实客户端不会回落到示例。

## 仍需 CLO WEB 补充的快照字段

自选日期只使用快照里实际返回的场次，不自行补行情。`loadDesktopReportSnapshot` 和实时日报有两处不一致：

1. `asset.manual === true` 的资产不进入价格和场次。按 `assetTracksGoldBenchmark` 用上金所 Au99.99 计价、但 `manual` 仍为 true 的可交易黄金，实时 `GET /api/desktop/daily-report` 会计入盈亏，自选快照没有场次、收盘和分钟点。请纳入 `goldUsesMarketQuote` 为真的黄金，价格和分钟点读 `AU9999`，并且不要把同一市值再放进期初 `capital`。
2. 场次没有休市标记。看盘用 `tradingMarketClosed` 区分休市和缺价。快照缺收盘时客户端只能记成「缺少收益依据」。请在场次上增加 `closed: boolean`，口径与看盘相同。

## 上线与验证

服务端日报接口已于 2026-11-27 上线。2026-11-30 起网页日报预览撤下（ADR-048），`/watch/daily` 跳回看盘；桌面实时接口和自选快照仍由 CLO WEB 提供。估值不完整或无分钟数据时保留空态，不能把接口可用等同于所有行情齐全。

本地演示的视觉和边界状态验证见仓库根目录 `design-qa.md`。

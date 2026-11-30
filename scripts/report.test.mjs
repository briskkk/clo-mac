import { test } from 'node:test'
import assert from 'node:assert/strict'
import { validateReport, amount } from '../ui/report-renderer.mjs'
import { demoReport } from '../ui/report-demo.mjs'
import { calculateReport } from '../ui/report-calculation.mjs'

test('导出前拒绝曲线末点和总收益不一致的快照', () => {
  const report = demoReport()
  assert.equal(validateReport(report), report)
  report.curve.at(-1).pnl++
  assert.throws(() => validateReport(report), /日报数据不完整/)
})
test('TOP5加其余持仓必须与总收益对账', () => {
  const report = demoReport(); report.remainingPnl = 0
  assert.throws(() => validateReport(report), /日报数据不完整/)
})
test('缺行情保留空值，亏损日允许无盈利榜', () => {
  const report = demoReport()
  Object.assign(report, { pnl: null, pct: null, remainingPnl: null, leaders: [], curve: [] })
  assert.equal(validateReport(report), report)
  Object.assign(report, { pnl: -120, pct: -.3, remainingPnl: -120 })
  assert.equal(validateReport(report), report)
  assert.equal(amount(null), '—'); assert.equal(amount(-120), '-120.00')
})
test('重复/倒序时间点和无效成交金额不能导出', () => {
  const report = demoReport(); report.curve[1].t = report.curve[0].t
  assert.throws(() => validateReport(report))
  report.curve = []; report.operations[0].amount = Number.NaN
  assert.throws(() => validateReport(report))
})

const sample = () => ({
  date: '2026-11-27', syncedAt: '2026-11-30T08:00:00Z',
  rates: { CNY: 1, USD: 7 },
  capital: [{ amount: 300, currency: 'CNY' }],
  assets: [
    { id: 'cn', name: '境内', currency: 'CNY', us: false, sessions: [
      { day: '2026-11-27', startQty: 10, endQty: 10, close: 11, previousClose: 10, trades: [] },
    ], operations: [] },
    { id: 'us', name: '美股', currency: 'USD', us: true, sessions: [
      { day: '2026-11-26', startQty: 10, endQty: 10, close: 9, previousClose: 10, trades: [] },
      { day: '2026-11-27', startQty: 10, endQty: 11, close: 11, previousClose: 9,
        trades: [{ type: 'BUY', quantity: 1, price: 10, amount: 10, fee: 1, pending: false }] },
    ], operations: [
      { type: 'BUY', quantity: 1, price: 10, amount: 10, fee: 1, pending: false,
        t: Date.parse('2026-11-28T01:00:00+08:00'), beijingDay: '2026-11-28', exchangeDay: '2026-11-27' },
    ] },
  ],
})

test('市场交易日配对当晚美股，北京归属日用前一场；跨午夜操作随所选口径归属', () => {
  const market = validateReport(calculateReport(sample(), 'market'))
  assert.equal(market.pnl, 150)
  assert.equal(market.pct, 14.563107)
  assert.equal(market.leaders[0].name, '美股')
  assert.equal(market.operations[0].amount, 70)
  const beijing = validateReport(calculateReport(sample(), 'beijing'))
  assert.equal(beijing.pnl, -60)
  assert.equal(beijing.remainingPnl, -70)
  assert.equal(beijing.operations.length, 0)
})

test('休市缺价不借另一场，缺汇率时隐藏无法核实的组合收益率', () => {
  const snapshot = sample()
  snapshot.assets[1].sessions[0].close = null
  assert.equal(calculateReport(snapshot, 'beijing').pnl, 10)
  assert.equal(calculateReport(snapshot, 'beijing').valuation.status, 'PARTIAL')
  snapshot.rates.USD = null
  const report = validateReport(calculateReport(snapshot, 'market'))
  assert.equal(report.pnl, 10)
  assert.equal(report.pct, null)
  assert.equal(report.unknownOperations, 1)
})

test('场外基金用实际成交额及净值日，买入份额舍入不被算作收益', () => {
  const snapshot = sample()
  const fund = snapshot.assets[0]
  snapshot.assets = [fund]
  fund.fund = true
  Object.assign(fund.sessions[0], { endQty: 12, close: 11, trades: [
    { type: 'BUY', quantity: 2, amount: 21.99, price: 11, fee: 0.01, pending: false },
  ] })
  assert.equal(calculateReport(snapshot, 'market').pnl, 10)
  fund.sessions[0].endQty = 13
  assert.equal(calculateReport(snapshot, 'market').pnl, null)
})

import { test } from 'node:test'
import assert from 'node:assert/strict'
import { validateReport, amount, describeReport } from '../ui/report-renderer.mjs'
import { demoReport } from '../ui/report-demo.mjs'
import { calculateReport, curveIfReconciled } from '../ui/report-calculation.mjs'

const syncedAt = '2026-11-27T07:00:00Z'
function snapshot(assets, capital = []) {
  return { date: '2026-11-27', syncedAt, rates: { CNY: 1, USD: 7, HKD: 0.9 }, capital, assets }
}
function session(extra = {}) {
  return {
    day: '2026-11-27', startQty: 10, endQty: 10, close: 12, previousClose: 10,
    unpricedEvent: false, trades: [], minutes: [], ...extra,
  }
}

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
test('快照按口径选择场次，缺收盘不补零，分钟末点改写成收盘后与总收益对账', () => {
  const priced = snapshot([{
    id: 'hs300', name: '沪深300', currency: 'CNY', us: false, fund: false, operations: [],
    sessions: [session({
      minutes: [
        { t: Date.parse('2026-11-27T01:30:00Z'), price: 10 },
        { t: Date.parse('2026-11-27T06:59:00Z'), price: 11 },
      ],
    })],
  }])
  const report = calculateReport(priced, 'market')
  assert.equal(report.pnl, 20)
  assert.equal(report.pct, 20)
  assert.equal(report.leaders[0].pnl, 20)
  assert.equal(report.curve.at(-1).pnl, 20)
  assert.equal(report.curve[0].pnl, 0)
  assert.equal(report.curveAssets, 1)
  assert.equal(validateReport(report), report)
  assert.match(describeReport(report), /分时 1 项/)

  priced.assets[0].sessions[0].minutes = [{ t: Date.parse('2026-11-27T01:30:00Z'), price: 11 }]
  const bare = calculateReport(priced, 'market')
  assert.equal(bare.pnl, 20)
  assert.deepEqual(bare.curve, [])
  assert.equal(bare.curveAssets, undefined)

  priced.assets[0].sessions[0].close = null
  const missing = calculateReport(priced, 'market')
  assert.equal(missing.pnl, null)
  assert.equal(missing.pct, null)
  assert.equal(missing.remainingPnl, null)
  assert.deepEqual(missing.leaders, [])
  assert.equal(missing.uncovered, 1)
  assert.equal(missing.valuation.status, 'UNAVAILABLE')
})
test('北京归属日使用美股前一场，买卖按所选口径过滤', () => {
  const book = snapshot([{
    id: 'us', name: '美股', currency: 'USD', us: true, fund: false,
    operations: [
      { type: 'BUY', amount: 10, quantity: 1, price: 10, fee: 0, pending: false, t: 2, exchangeDay: '2026-11-27', beijingDay: '2026-11-28' },
      { type: 'SELL', amount: 7, quantity: 1, price: 7, fee: 0, pending: true, t: 1, exchangeDay: '2026-11-26', beijingDay: '2026-11-27' },
    ],
    sessions: [
      session({ day: '2026-11-26', close: 11, previousClose: 10 }),
      session({ day: '2026-11-27', close: 9, previousClose: 11 }),
    ],
  }])
  const beijing = calculateReport(book, 'beijing')
  assert.equal(beijing.pnl, 70)
  assert.deepEqual(beijing.operations.map((row) => row.side), ['SELL'])
  assert.equal(beijing.operations[0].pending, true)
  assert.equal(beijing.operations[0].amount, 49)
  const market = calculateReport(book, 'market')
  assert.equal(market.pnl, -140)
  assert.deepEqual(market.leaders, [])
  assert.equal(market.remainingPnl, -140)
  assert.deepEqual(market.operations.map((row) => row.side), ['BUY'])
})
test('曲线末点对不上总收益时不保留分时', () => {
  assert.deepEqual(curveIfReconciled([{ t: 1, pnl: 0 }, { t: 2, pnl: 3 }], 3), [{ t: 1, pnl: 0 }, { t: 2, pnl: 3 }])
  assert.deepEqual(curveIfReconciled([{ t: 1, pnl: 0 }, { t: 2, pnl: 3 }], 4), [])
  assert.deepEqual(curveIfReconciled([{ t: 2, pnl: 1 }, { t: 2, pnl: 1 }], 1), [])
})
test('模拟行情写进文字说明', () => {
  const report = demoReport()
  report.simulated = true
  assert.match(describeReport(report), /模拟行情/)
})

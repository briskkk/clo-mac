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
  assert.equal(missing.closedSessions, undefined)
  assert.equal(missing.valuation.status, 'UNAVAILABLE')
  assert.doesNotMatch(describeReport(missing), /休市/)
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
test('快照里的黄金行情场次与其他场次一样计收益，夜市分钟点不再改日', () => {
  const fridayNight = Date.parse('2026-11-26T16:00:00Z')
  const mondayMorning = Date.parse('2026-11-27T01:01:00Z')
  const book = snapshot([{
    id: 'gold', name: '金条', currency: 'CNY', us: false, fund: false, operations: [],
    sessions: [session({
      startQty: 8, endQty: 8, previousClose: 400, close: 410, closed: false,
      minutes: [
        { t: fridayNight, price: 405 },
        { t: mondayMorning, price: 400 },
      ],
    })],
  }], [{ amount: 100, currency: 'CNY' }])
  const report = calculateReport(book, 'market')
  assert.equal(report.pnl, 80)
  assert.equal(report.pct, 2.424242)
  assert.equal(report.leaders[0].name, '金条')
  assert.equal(report.curve[0].t, fridayNight)
  assert.equal(report.curve.at(-1).t, mondayMorning)
  assert.equal(report.curve.at(-1).pnl, 80)
  assert.equal(report.closedSessions, undefined)
  assert.equal(validateReport(report), report)
})
test('休市与缺价分开，没有 closed 字段时仍按缺价处理', () => {
  const holiday = snapshot([{
    id: 'gold', name: '金条', currency: 'CNY', us: false, fund: false, operations: [],
    sessions: [session({ startQty: 10, endQty: 10, previousClose: 400, close: null, closed: true, minutes: [] })],
  }])
  const closed = calculateReport(holiday, 'market')
  assert.equal(closed.pnl, null)
  assert.equal(closed.pct, null)
  assert.equal(closed.uncovered, 0)
  assert.equal(closed.closedSessions, 1)
  assert.deepEqual(closed.leaders, [])
  assert.deepEqual(closed.curve, [])
  assert.match(describeReport(closed), /休市/)
  assert.doesNotMatch(describeReport(closed), /缺少收益依据/)

  const weekend = snapshot([{
    id: 'gold', name: '金条', currency: 'CNY', us: false, fund: false, operations: [],
    sessions: [session({
      startQty: 10, endQty: 10, previousClose: 410, close: 420, closed: true,
      minutes: [
        { t: Date.parse('2026-11-28T01:00:00Z'), price: 410 },
        { t: Date.parse('2026-11-28T01:30:00Z'), price: 415 },
      ],
    })],
  }])
  const carried = calculateReport(weekend, 'market')
  assert.equal(carried.pnl, null)
  assert.equal(carried.closedSessions, 1)
  assert.deepEqual(carried.curve, [])
  assert.notEqual(carried.pnl, 100)

  const legacy = snapshot([{
    id: 'hs300', name: '沪深300', currency: 'CNY', us: false, fund: false, operations: [],
    sessions: [session({ close: null, previousClose: 10 })],
  }])
  const gap = calculateReport(legacy, 'market')
  assert.equal(gap.uncovered, 1)
  assert.equal(gap.closedSessions, undefined)
  assert.equal(gap.pnl, null)
})
test('休市黄金不把行情缺口算进其他持仓，生产快照没有黄金场次时不补价格', () => {
  const mixed = snapshot([
    {
      id: 'hs300', name: '沪深300', currency: 'CNY', us: false, fund: false, operations: [],
      sessions: [session({ closed: false })],
    },
    {
      id: 'gold', name: '金条', currency: 'CNY', us: false, fund: false, operations: [],
      sessions: [session({ startQty: 8, endQty: 8, previousClose: 400, close: null, closed: true })],
    },
  ])
  const report = calculateReport(mixed, 'market')
  assert.equal(report.pnl, 20)
  assert.equal(report.uncovered, 0)
  assert.equal(report.closedSessions, 1)
  assert.equal(report.valuation.status, 'ESTIMATED')
  assert.equal(report.pct, 0.606061)
  assert.deepEqual(report.leaders.map((row) => row.name), ['沪深300'])
  assert.match(describeReport(report), /1 项休市/)
  assert.doesNotMatch(describeReport(report), /缺少收益依据/)

  const production = snapshot([{
    id: 'hs300', name: '沪深300', currency: 'CNY', us: false, fund: false, operations: [],
    sessions: [session()],
  }], [{ amount: 3000, currency: 'CNY' }])
  const legacy = calculateReport(production, 'market')
  assert.equal(legacy.pnl, 20)
  assert.equal(legacy.pct, 0.645161)
  assert.deepEqual(legacy.leaders.map((row) => row.name), ['沪深300'])
  assert.equal(legacy.closedSessions, undefined)
})

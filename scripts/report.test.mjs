import { test } from 'node:test'
import assert from 'node:assert/strict'
import { validateReport, amount } from '../ui/report-renderer.mjs'
import { demoReport } from '../ui/report-demo.mjs'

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

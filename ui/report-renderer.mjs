const SERIF = '"Songti SC", "STSong", "Noto Serif CJK SC", "SimSun", serif'
const NUMBER = `"Times New Roman", Georgia, ${SERIF}`
const COLOR = { paper: '#fafaf8', ink: '#30352f', muted: '#797d75', rule: '#cfd2cd', up: '#b34f40', down: '#558363' }
const number = new Intl.NumberFormat('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 })
const clock = new Intl.DateTimeFormat('zh-CN', { timeZone: 'Asia/Shanghai', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
export const amount = (value, signed = true) => value == null ? '—' : `${signed && value > 0 ? '+' : ''}${number.format(value === 0 ? 0 : value)}`
const tone = (value) => value == null || value === 0 ? COLOR.ink : value > 0 ? COLOR.up : COLOR.down
const clean = (text) => String(text).replace(/[\u0000-\u001f\u007f]/g, ' ').trim()

export function validateReport(report) {
  const numeric = (value) => value === null || (typeof value === 'number' && Number.isFinite(value))
  const fail = () => { throw new Error('日报数据不完整，请刷新重试') }
  if (!report || !/^\d{4}-\d{2}-\d{2}$/.test(report.date) || !numeric(report.pnl) || !numeric(report.pct)
      || !numeric(report.remainingPnl) || !report.valuation || !['LIVE','ESTIMATED','SETTLED','PARTIAL','UNAVAILABLE'].includes(report.valuation.status)
      || !Array.isArray(report.leaders) || report.leaders.length > 5 || !Array.isArray(report.curve)
      || report.curve.length > 20000 || !Array.isArray(report.operations)) fail()
  if (report.operations.length > 200) throw new Error('今日操作较多，暂时无法生成单张日报')
  for (const row of report.leaders) {
    if (typeof row.name !== 'string' || !row.name.trim() || !numeric(row.pnl) || !(row.pnl > 0) || !numeric(row.pct)) fail()
  }
  for (const row of report.operations) {
    if (typeof row.name !== 'string' || !['BUY','SELL'].includes(row.side) || !numeric(row.amount)
        || row.amount == null || row.amount < 0 || typeof row.pending !== 'boolean') fail()
  }
  for (let i = 0; i < report.curve.length; i++) {
    const point = report.curve[i]
    if (!Number.isFinite(point.t) || !Number.isFinite(point.pnl) || (i > 0 && point.t <= report.curve[i - 1].t)) fail()
  }
  if (report.pnl != null && (report.remainingPnl == null || Math.abs(report.leaders.reduce((sum, r) => sum + r.pnl, 0) + report.remainingPnl - report.pnl) > .02)) fail()
  if (report.curve.length > 0 && (report.curve.length < 2 || report.pnl == null || Math.abs(report.curve.at(-1).pnl - report.pnl) > .02)) fail()
  return report
}

function footer(report) {
  const labels = { LIVE: '实时', ESTIMATED: '估算', SETTLED: '官方净值', PARTIAL: '估值不完整', UNAVAILABLE: '暂无当日收益' }
  const closureOnly = report.valuation.status === 'UNAVAILABLE' && report.closedSessions && !report.uncovered
  const pieces = [closureOnly ? '休市' : labels[report.valuation.status]]
  if (report.basis) pieces.unshift(report.basis === 'market' ? '市场交易日' : '北京归属日')
  if (report.uncovered) pieces.push(`${report.uncovered} 项缺少收益依据`)
  if (report.closedSessions && !closureOnly) pieces.push(`${report.closedSessions} 项休市`)
  if (report.unknownOperations) pieces.push('部分操作缺少金额或汇率')
  if (report.valuation.status === 'PARTIAL' && Number.isFinite(report.valuation.coveragePct)) pieces.push(`行情覆盖 ${report.valuation.coveragePct.toFixed(1)}%`)
  const day = report.valuation.asOfDate
  if (report.pnl != null && !day) pieces.push('收益归属日待核对')
  else if (day && day !== report.date) pieces.push(`收益归属 ${day}`)
  if (report.simulated === true) pieces.push('模拟行情')
  if (report.curve.length > 1 && Number.isInteger(report.curveAssets) && report.curveAssets > 0) {
    pieces.push(`分时 ${report.curveAssets} 项`)
  }
  if (report.demo) pieces.push('演示数据')
  return pieces.join(' · ')
}

export function renderReport(canvas, input) {
  const report = validateReport(input)
  const ctx = canvas.getContext('2d')
  const font = (size, weight = 400, numeric = false) => { ctx.font = `${weight} ${size}px ${numeric ? NUMBER : SERIF}` }
  const split = (value, width) => {
    font(28)
    const lines = ['']
    for (const char of clean(value)) {
      const index = lines.length - 1
      if (ctx.measureText(lines[index] + char).width > width && lines[index]) lines.push(char)
      else lines[index] += char
    }
    return lines
  }
  const leaders = report.leaders.map((row) => ({ ...row, lines: split(row.name, 442) }))
  const operations = report.operations.map((row) => ({ ...row, lines: split(row.name + (row.pending ? '（待确认）' : ''), 590) }))
  const leaderHeight = leaders.length ? leaders.reduce((h, row) => h + Math.max(56, row.lines.length * 34 + 20), 0) : 62
  const operationHeight = operations.length ? operations.reduce((h, row) => h + Math.max(62, row.lines.length * 34 + 20), 0) : 62
  const height = Math.max(1440, 1036 + leaderHeight + operationHeight)
  if (height > 16000) throw new Error('日报过长，暂时无法导出为单张图片')
  canvas.width = 1080; canvas.height = height
  ctx.fillStyle = COLOR.paper; ctx.fillRect(0, 0, 1080, height)
  ctx.textBaseline = 'alphabetic'
  const text = (value, x, y, size = 28, options = {}) => {
    font(size, options.weight ?? 400, options.numeric)
    ctx.fillStyle = options.color ?? COLOR.ink
    ctx.textAlign = options.align ?? 'left'
    ctx.fillText(String(value), x, y)
  }
  const line = (y, x1 = 70, x2 = 1010) => { ctx.beginPath(); ctx.strokeStyle = COLOR.rule; ctx.lineWidth = 1; ctx.moveTo(x1, y); ctx.lineTo(x2, y); ctx.stroke() }
  const figure = (value, x, y, size, width, suffix = '') => {
    const label = amount(value) + (value == null ? '' : suffix)
    while (size > 22) { font(size, 400, true); if (ctx.measureText(label).width <= width) break; size-- }
    text(label, x, y, size, { numeric: true, color: tone(value) })
  }
  text('复利生活', 76, 100, 35, { weight: 600 })
  text(report.date.replaceAll('-', '.'), 1008, 100, 34, { align: 'right', numeric: true })
  text('投资日报', 70, 198, 64, { weight: 600 })
  line(240)
  text('当日盈亏（元）', 70, 298, 30)
  text('当日收益率', 615, 298, 30)
  figure(report.pnl, 70, 374, 68, 455)
  figure(report.pct, 615, 374, 68, 395, '%')
  ctx.beginPath(); ctx.strokeStyle = COLOR.rule; ctx.moveTo(554, 277); ctx.lineTo(554, 384); ctx.stroke()
  line(410)
  drawCurve(ctx, report.curve, text, report.pnl, report.basis ? '自选日期暂无分时数据' : '暂无分时数据')

  text('收益 TOP 5', 70, 688, 42, { weight: 600 })
  text('持仓', 70, 744, 28)
  text('收益（元）', 778, 744, 28, { align: 'right' })
  text('收益率', 1010, 744, 28, { align: 'right' })
  line(766)
  let y = 766
  if (!leaders.length) { text(report.pnl == null ? '暂无收益数据' : '当日暂无盈利持仓', 70, y + 41, 28, { color: COLOR.muted }); y += 62 }
  for (const [index, row] of leaders.entries()) {
    const h = Math.max(56, row.lines.length * 34 + 20)
    text(String(index + 1).padStart(2, '0'), 70, y + 38, 28, { numeric: true, color: COLOR.muted })
    row.lines.forEach((part, i) => text(part, 148, y + 38 + i * 34, 28))
    text(amount(row.pnl), 778, y + 38, 30, { numeric: true, align: 'right', color: tone(row.pnl) })
    text(amount(row.pct) + (row.pct == null ? '' : '%'), 1010, y + 38, 30, { numeric: true, align: 'right', color: tone(row.pct) })
    y += h; line(y)
  }
  y += 52
  text('其余持仓', 70, y, 28)
  text(amount(report.remainingPnl) + (report.remainingPnl == null ? '' : ' 元'), 1010, y, 30, { numeric: true, align: 'right', color: tone(report.remainingPnl) })
  line(y + 26)
  y += 96
  text(report.basis ? '当日操作' : '今日操作', 70, y, 42, { weight: 600 })
  text('金额（元）', 1010, y, 28, { align: 'right' }); y += 30; line(y)
  if (!operations.length) { text(report.unknownOperations ? '暂无可核对的操作金额' : report.basis ? '当日无操作' : '今日无操作', 70, y + 42, 28, { color: COLOR.muted }); y += 62 }
  for (const row of operations) {
    const h = Math.max(62, row.lines.length * 34 + 20)
    text(row.side === 'BUY' ? '买入' : '卖出', 70, y + 42, 30)
    row.lines.forEach((part, i) => text(part, 160, y + 42 + i * 34, 28))
    text(amount(row.amount, false), 1010, y + 42, 30, { numeric: true, align: 'right' })
    y += h; line(y)
  }
  text(footer(report), 1010, height - 62, 24, { align: 'right', color: COLOR.muted })
  return { width: canvas.width, height: canvas.height }
}

function drawCurve(ctx, points, text, pnl, emptyLabel) {
  if (points.length < 2) { text(emptyLabel, 540, 534, 28, { align: 'center', color: COLOR.muted }); return }
  const box = { x: 137, y: 441, w: 873, h: 154 }
  const values = points.map((p) => p.pnl)
  const low = Math.min(0, ...values); const high = Math.max(0, ...values)
  const span = high - low || 100
  const bottom = low < 0 ? low - span * .08 : 0; const top = high + span * .15
  const x = (point) => box.x + (point.t - points[0].t) / (points.at(-1).t - points[0].t) * box.w
  const y = (value) => box.y + (top - value) / (top - bottom) * box.h
  ctx.beginPath(); ctx.strokeStyle = COLOR.rule; ctx.lineWidth = 1; ctx.moveTo(box.x, y(0)); ctx.lineTo(1010, y(0)); ctx.stroke()
  const color = tone(pnl)
  ctx.beginPath(); ctx.moveTo(x(points[0]), y(0))
  for (const point of points) ctx.lineTo(x(point), y(point.pnl))
  ctx.lineTo(x(points.at(-1)), y(0)); ctx.closePath(); ctx.fillStyle = color; ctx.globalAlpha = .07; ctx.fill(); ctx.globalAlpha = 1
  ctx.beginPath(); points.forEach((point, i) => i ? ctx.lineTo(x(point), y(point.pnl)) : ctx.moveTo(x(point), y(point.pnl)))
  ctx.strokeStyle = color; ctx.lineWidth = 2.4; ctx.lineJoin = 'round'; ctx.stroke()
  const rawStep = (top - bottom) / 3
  const magnitude = 10 ** Math.floor(Math.log10(rawStep))
  const step = [1, 2, 2.5, 5, 10].map((n) => n * magnitude).sort((a, b) => Math.abs(a - rawStep) - Math.abs(b - rawStep))[0]
  for (let tick = Math.ceil(bottom / step) * step; tick <= top; tick += step) {
    const label = new Intl.NumberFormat('en-US', { maximumFractionDigits: 2 }).format(tick === 0 ? 0 : tick)
    text(label, 122, y(tick) + 7, 22, { align: 'right', numeric: true, color: COLOR.muted })
  }
  const indices = [...new Set([0, Math.floor((points.length - 1) / 3), Math.floor((points.length - 1) * 2 / 3), points.length - 1])]
  for (const i of indices) text(clock.format(points[i].t), x(points[i]), 625, 22, {
    numeric: true, align: i === 0 ? 'left' : i === points.length - 1 ? 'right' : 'center', color: COLOR.muted,
  })
}

export function describeReport(report) {
  return ['复利生活 投资日报', report.date, `当日盈亏 ${amount(report.pnl)} 元，收益率 ${amount(report.pct)}%`,
    '收益TOP5', ...report.leaders.map((r) => `${r.name} ${amount(r.pnl)}元 ${amount(r.pct)}%`),
    `其余持仓 ${amount(report.remainingPnl)}元`, report.basis ? '当日操作' : '今日操作', ...report.operations.map((r) => `${r.side === 'BUY' ? '买入' : '卖出'} ${r.name} ${amount(r.amount, false)}元${r.pending ? ' 待确认' : ''}`), footer(report)].join('\n')
}

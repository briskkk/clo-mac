const shanghai = new Intl.DateTimeFormat('en-CA', { timeZone: 'Asia/Shanghai', year: 'numeric', month: '2-digit', day: '2-digit' })
const finite = (value) => Number.isFinite(value)
const positive = (value) => finite(value) && value > 0
const round = (value) => Math.round((value + Number.EPSILON) * 1e6) / 1e6
const dayKey = /^\d{4}-\d{2}-\d{2}$/

export function beijingToday(now = new Date()) {
  const parts = Object.fromEntries(shanghai.formatToParts(now).map(({ type, value }) => [type, value]))
  return `${parts.year}-${parts.month}-${parts.day}`
}

function priorDay(date) {
  const instant = new Date(`${date}T00:00:00Z`)
  if (!dayKey.test(date) || !finite(instant.getTime()) || instant.toISOString().slice(0, 10) !== date) {
    throw new Error('请选择有效日期')
  }
  instant.setUTCDate(instant.getUTCDate() - 1)
  return instant.toISOString().slice(0, 10)
}

function tradeGross(trade, fund) {
  if ((fund || trade.pending) && positive(trade.amount)) return trade.amount
  if (positive(trade.quantity) && positive(trade.price)) return trade.quantity * trade.price
  return positive(trade.amount) ? trade.amount : null
}

function cashFlow(trade, fund) {
  if (!finite(trade.amount) || !finite(trade.fee)) return null
  switch (trade.type) {
    case 'BUY':
    case 'SELL': {
      const gross = tradeGross(trade, fund)
      if (!positive(trade.quantity) || gross == null || trade.pending) return null
      const direction = trade.type === 'BUY' ? 1 : -1
      return { quantityDelta: direction * trade.quantity, flow: -direction * gross - trade.fee }
    }
    case 'DIVIDEND':
    case 'INTEREST':
      return { quantityDelta: 0, flow: trade.amount - trade.fee }
    case 'FEE':
      return { quantityDelta: 0, flow: -trade.amount }
    default:
      return null
  }
}

function sessionPnl(session, rate, fund) {
  if (!positive(rate) || !positive(session.close) || !positive(session.previousClose)
      || !finite(session.startQty) || !finite(session.endQty) || session.unpricedEvent) return null
  let flow = 0
  let netQuantity = 0
  const trades = []
  for (const trade of session.trades) {
    if (!finite(trade.t)) return null
    const leg = cashFlow(trade, fund)
    if (!leg) return null
    netQuantity += leg.quantityDelta
    flow += leg.flow
    trades.push({ t: trade.t, quantityDelta: leg.quantityDelta, cashFlowCny: leg.flow * rate })
  }
  if (Math.abs(session.endQty - session.startQty - netQuantity) > 0.00001) return null
  const opening = session.startQty * session.previousClose * rate
  const pnl = round(session.endQty * session.close * rate - opening + flow * rate)
  return { opening, pnl, pct: opening > 0 ? round(pnl / opening * 100) : null, trades }
}

function minutePoints(session) {
  if (!Array.isArray(session.minutes)) return []
  const points = []
  for (const point of session.minutes) {
    if (!finite(point?.t) || !positive(point?.price)) continue
    points.push({ t: point.t, price: point.price })
  }
  points.sort((a, b) => a.t - b.t)
  if (points.length >= 2 && positive(session.close)) points[points.length - 1].price = session.close
  return points
}

/** Drop a curve whose endpoint cannot be reconciled with the daily total. */
export function curveIfReconciled(curve, pnl) {
  if (pnl == null || curve.length < 2 || !curve.every((point, index) => finite(point.t) && finite(point.pnl) && (index === 0 || point.t > curve[index - 1].t))) return []
  return Math.abs(curve.at(-1).pnl - pnl) <= 0.01 ? curve : []
}

function buildCurve(holdings, constantPnl) {
  if (!holdings.length) return []
  const times = [...new Set(holdings.flatMap((holding) => holding.points.map((point) => point.t)))].sort((a, b) => a - b)
  const cursors = new Map(holdings.map((holding) => {
    const trades = [...holding.trades].sort((a, b) => a.t - b.t)
    const openingQty = holding.qty - trades.reduce((sum, trade) => sum + trade.quantityDelta, 0)
    return [holding.id, {
      idx: 0, last: null, reference: holding.prevClose ?? holding.points[0]?.price ?? null,
      trades, tradeIdx: 0, openingQty, qty: openingQty, cashFlowCny: 0, points: holding.points, rate: holding.rate,
    }]
  }))
  return times.map((t) => {
    let pnl = constantPnl
    for (const holding of holdings) {
      const cursor = cursors.get(holding.id)
      while (cursor.idx < cursor.points.length && cursor.points[cursor.idx].t <= t) cursor.last = cursor.points[cursor.idx++].price
      while (cursor.tradeIdx < cursor.trades.length && cursor.trades[cursor.tradeIdx].t <= t) {
        const trade = cursor.trades[cursor.tradeIdx++]
        cursor.qty += trade.quantityDelta
        cursor.cashFlowCny += trade.cashFlowCny
      }
      const price = cursor.last ?? cursor.reference
      const assetValue = price == null ? 0 : cursor.qty * price * cursor.rate
      pnl += cursor.reference == null ? 0 : assetValue - cursor.openingQty * cursor.reference * cursor.rate + cursor.cashFlowCny
    }
    return { t, pnl: round(pnl) }
  })
}

/** Both attribution methods operate on the same raw snapshot. */
export function calculateReport(snapshot, basis) {
  if (!['market', 'beijing'].includes(basis) || !snapshot || !dayKey.test(snapshot.date)
      || !finite(Date.parse(snapshot.syncedAt)) || !Array.isArray(snapshot.assets)
      || !Array.isArray(snapshot.capital) || !snapshot.rates) throw new Error('服务端快照不完整')
  const { date, syncedAt, assets, capital, rates } = snapshot
  const previous = priorDay(date)
  let openingCapital = 0
  let missingCapital = false
  for (const balance of capital) {
    if (balance.amount === 0) continue
    const rate = rates[balance.currency]
    if (positive(rate) && finite(balance.amount)) openingCapital += balance.amount * rate
    else missingCapital = true
  }
  let uncovered = 0
  let closedCount = 0
  let unknownOperations = 0
  let covered = 0
  let pnlSum = 0
  let constantPnl = 0
  const leaders = []
  const operations = []
  const curveHoldings = []
  for (const asset of assets) {
    if (typeof asset.name !== 'string' || !asset.name.trim() || !Array.isArray(asset.sessions)
        || !Array.isArray(asset.operations)) throw new Error('服务端快照缺少资产明细')
    const rate = rates[asset.currency]
    const sessionDay = basis === 'beijing' && asset.us ? previous : date
    const session = asset.sessions.find((item) => item.day === sessionDay)
    for (const trade of asset.operations) {
      if (!['BUY', 'SELL'].includes(trade.type)) continue
      if ((basis === 'market' ? trade.exchangeDay : trade.beijingDay) !== date) continue
      const gross = tradeGross(trade, asset.fund)
      if (!positive(rate) || gross == null) {
        unknownOperations++
        continue
      }
      operations.push({
        name: asset.name, side: trade.type, amount: round(gross * rate), pending: trade.pending === true, t: trade.t,
      })
    }
    if (!session) continue
    if (session.startQty !== 0) {
      if (finite(session.startQty) && positive(session.previousClose) && positive(rate)) {
        openingCapital += session.startQty * session.previousClose * rate
      } else missingCapital = true
    }
    // `closed` matches Watch tradingMarketClosed. A closure is not a missing price,
    // and a bar dated on that closure is not that day's return. Older snapshots omit the field.
    if (session.closed === true) {
      closedCount++
      continue
    }
    const result = sessionPnl(session, rate, asset.fund)
    if (!result) {
      uncovered++
      continue
    }
    covered++
    pnlSum += result.pnl
    if (result.pnl > 0) leaders.push({ assetId: asset.id, name: asset.name, pnl: result.pnl, pct: result.pct })
    const points = minutePoints(session)
    if (points.length >= 2) {
      curveHoldings.push({
        id: asset.id, qty: session.endQty, rate, prevClose: session.previousClose, points, trades: result.trades,
      })
    } else constantPnl += result.pnl
  }

  const pnl = covered ? round(pnlSum) : null
  const top = leaders.sort((a, b) => b.pnl - a.pnl || String(a.assetId).localeCompare(String(b.assetId))).slice(0, 5)
  const curve = curveIfReconciled(buildCurve(curveHoldings, constantPnl), pnl)
  return {
    date, basis, pnl, uncovered, closedSessions: closedCount || undefined, unknownOperations,
    pct: pnl != null && !missingCapital && openingCapital > 0 ? round(pnl / openingCapital * 100) : null,
    valuation: {
      asOfDate: covered ? date : null, syncedAt,
      status: !covered ? 'UNAVAILABLE' : uncovered || missingCapital ? 'PARTIAL' : 'ESTIMATED',
    },
    leaders: top,
    remainingPnl: pnl == null ? null : round(pnl - top.reduce((sum, asset) => sum + asset.pnl, 0)),
    curve,
    curveAssets: curve.length ? curveHoldings.length : undefined,
    operations: operations.sort((a, b) => a.t - b.t),
  }
}

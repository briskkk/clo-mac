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

function sessionPnl(session, rate, fund) {
  if (!positive(rate) || !positive(session.close) || !positive(session.previousClose)
      || !finite(session.startQty) || !finite(session.endQty) || session.unpricedEvent) return null
  let flow = 0
  let netQuantity = 0
  for (const trade of session.trades) {
    if (!finite(trade.amount) || !finite(trade.fee)) return null
    switch (trade.type) {
      case 'BUY':
      case 'SELL': {
        const gross = tradeGross(trade, fund)
        if (!positive(trade.quantity) || gross == null || trade.pending) return null
        const direction = trade.type === 'BUY' ? 1 : -1
        netQuantity += direction * trade.quantity
        flow += -direction * gross - trade.fee
        break
      }
      case 'DIVIDEND':
      case 'INTEREST':
        flow += trade.amount - trade.fee
        break
      case 'FEE':
        flow -= trade.amount
        break
      default:
        return null
    }
  }
  if (Math.abs(session.endQty - session.startQty - netQuantity) > 0.00001) return null
  const opening = session.startQty * session.previousClose * rate
  const pnl = round(session.endQty * session.close * rate - opening + flow * rate)
  return { opening, pnl, pct: opening > 0 ? round(pnl / opening * 100) : null }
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
  let unknownOperations = 0
  let covered = 0
  let pnlSum = 0
  const leaders = []
  const operations = []
  for (const asset of assets) {
    if (typeof asset.name !== 'string' || !asset.name.trim() || !Array.isArray(asset.sessions)
        || !Array.isArray(asset.operations)) throw new Error('服务端快照缺少资产明细')
    const rate = rates[asset.currency]
    const sessionDay = basis === 'beijing' && asset.us ? previous : date
    const session = asset.sessions.find((item) => item.day === sessionDay)
    for (const trade of asset.operations) {
      if ((basis === 'market' ? trade.exchangeDay : trade.beijingDay) !== date) continue
      const gross = tradeGross(trade, asset.fund)
      if (!positive(rate) || gross == null) {
        unknownOperations++
        continue
      }
      operations.push({
        name: asset.name, side: trade.type, amount: round(gross * rate), pending: trade.pending, t: trade.t,
      })
    }
    if (!session) continue
    if (session.startQty !== 0) {
      if (finite(session.startQty) && positive(session.previousClose) && positive(rate)) {
        openingCapital += session.startQty * session.previousClose * rate
      } else missingCapital = true
    }
    const result = sessionPnl(session, rate, asset.fund)
    if (!result) {
      uncovered++
      continue
    }
    covered++
    pnlSum += result.pnl
    if (result.pnl > 0) leaders.push({ assetId: asset.id, name: asset.name, pnl: result.pnl, pct: result.pct })
  }

  const pnl = covered ? round(pnlSum) : null
  const top = leaders.sort((a, b) => b.pnl - a.pnl || a.assetId.localeCompare(b.assetId)).slice(0, 5)
  return {
    date, basis, pnl, uncovered, unknownOperations,
    pct: pnl != null && !missingCapital && openingCapital > 0 ? round(pnl / openingCapital * 100) : null,
    valuation: {
      asOfDate: covered ? date : null, syncedAt,
      status: !covered ? 'UNAVAILABLE' : uncovered || missingCapital ? 'PARTIAL' : 'ESTIMATED',
    },
    leaders: top,
    remainingPnl: pnl == null ? null : round(pnl - top.reduce((sum, asset) => sum + asset.pnl, 0)),
    curve: [],
    operations: operations.sort((a, b) => a.t - b.t),
  }
}

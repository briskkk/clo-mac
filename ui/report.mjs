import { renderReport, describeReport } from './report-renderer.mjs'
import { beijingToday, calculateReport } from './report-calculation.mjs'

const canvas = document.querySelector('#report')
const message = document.querySelector('#message')
const snapshot = document.querySelector('#snapshot')
const copy = document.querySelector('#copy')
const save = document.querySelector('#save')
const refresh = document.querySelector('#refresh')
const basis = document.querySelector('#basis')
const date = document.querySelector('#date')
const dateFilter = document.querySelector('#date-filter')
const native = window.__TAURI__
const demo = !native && new URLSearchParams(location.search).get('demo') === '1'
document.querySelector('#filters').hidden = !native
date.max = date.value = beijingToday()
let current = null
let busy = false
let epoch = 0

function notify(text, error = false) { message.textContent = text; message.classList.toggle('error', error) }
function controls() {
  refresh.disabled = basis.disabled = date.disabled = busy
  copy.disabled = save.disabled = busy || !current
}
function clear() {
  current = null; canvas.hidden = true; canvas.width = 1080; canvas.height = 1440
  document.querySelector('#accessible-report').textContent = ''; controls()
}
async function load() {
  const request = ++epoch
  const mode = basis.value
  date.max = beijingToday()
  dateFilter.hidden = mode === 'live'
  busy = true; clear(); snapshot.textContent = '正在生成…'; notify('正在读取当日投资记录…'); controls()
  try {
    let response
    if (demo) response = { report: (await import('./report-demo.mjs')).demoReport(), revision: 'demo' }
    else if (native) {
      if (mode !== 'live' && (!date.value || !date.validity.valid)) throw new Error('请选择有效的当前或历史日期')
      response = await native.core.invoke('load_daily_report', { date: mode === 'live' ? null : date.value })
      if (mode !== 'live') response.report = calculateReport(response.report, mode)
    }
    else throw new Error('请从家庭财富终端菜单栏打开投资日报')
    await document.fonts.ready
    if (request !== epoch) return
    renderReport(canvas, response.report)
    current = response; canvas.hidden = false
    document.querySelector('#accessible-report').textContent = describeReport(response.report)
    const snapshotTime = new Date(response.report.valuation.syncedAt)
    snapshot.textContent = demo ? '设计预览 · 演示数据' : Number.isFinite(snapshotTime.getTime())
      ? `快照时间 ${new Intl.DateTimeFormat('zh-CN', { timeZone: 'Asia/Shanghai', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).format(snapshotTime)}` : '日报已生成'
    notify('')
  } catch (error) {
    if (request !== epoch) return
    clear(); snapshot.textContent = '生成未完成'; notify(String(error?.message ?? error), true)
  } finally { if (request === epoch) { busy = false; controls() } }
}

async function exportImage(copyImage) {
  if (!current || busy) return
  busy = true; controls(); notify(copyImage ? '正在复制图片…' : '正在保存图片…')
  const original = current
  try {
    const blob = await new Promise((resolve, reject) => canvas.toBlob((blob) => blob ? resolve(blob) : reject(new Error('图片生成失败')), 'image/png'))
    if (original !== current) throw new Error('日报已失效，请重新生成')
    let done = true
    if (native) done = await native.core.invoke('export_daily_report', { revision: current.revision, png: Array.from(new Uint8Array(await blob.arrayBuffer())), copy: copyImage })
    else if (copyImage) {
      if (!navigator.clipboard?.write || !window.ClipboardItem) throw new Error('此浏览器暂不支持复制图片，请保存 PNG')
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })])
    } else {
      const url = URL.createObjectURL(blob)
      const link = document.createElement('a'); link.href = url; link.download = `复利生活-投资日报-${current.report.date}.png`; link.click()
      setTimeout(() => URL.revokeObjectURL(url), 5000)
    }
    notify(done ? copyImage ? '图片已复制' : '图片已保存' : '')
  } catch (error) { notify(String(error?.message ?? error), true) }
  finally { busy = false; controls() }
}

refresh.addEventListener('click', load)
basis.addEventListener('change', load)
date.addEventListener('change', load)
copy.addEventListener('click', () => exportImage(true))
save.addEventListener('click', () => exportImage(false))
if (native) {
  await native.event.listen('report-invalidated', () => { epoch++; busy = false; clear(); snapshot.textContent = '登录状态已变化'; notify('请重新生成当前家庭的日报') })
  await native.event.listen('report-reload', load)
}
load()

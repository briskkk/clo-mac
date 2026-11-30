import { demoReport } from './report-demo.mjs'
import { renderReport, describeReport } from './report-renderer.mjs'

const canvas = document.querySelector('#report')
const message = document.querySelector('#message')
const snapshot = document.querySelector('#snapshot')
const copy = document.querySelector('#copy')
const save = document.querySelector('#save')
const refresh = document.querySelector('#refresh')
const demo = new URLSearchParams(location.search).get('demo') === '1'

async function load() {
  if (!demo) {
    snapshot.textContent = ''
    message.textContent = '请在工作台「投资 → 今日」打开投资日报'
    refresh.disabled = true
    return
  }
  await document.fonts.ready
  const report = demoReport()
  renderReport(canvas, report)
  canvas.hidden = false
  document.querySelector('#accessible-report').textContent = describeReport(report)
  snapshot.textContent = '设计预览 · 演示数据'
  message.textContent = ''
  copy.disabled = save.disabled = false
}

function png() {
  return new Promise((resolve, reject) => {
    canvas.toBlob((blob) => blob ? resolve(blob) : reject(new Error('图片生成失败')), 'image/png')
  })
}

async function exportImage(copyImage) {
  try {
    if (copyImage) {
      if (!navigator.clipboard?.write || !window.ClipboardItem) throw new Error('此浏览器暂不支持复制图片，请保存 PNG')
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': png() })])
    } else {
      const url = URL.createObjectURL(await png())
      const link = document.createElement('a')
      link.href = url
      link.download = '复利生活-投资日报-演示.png'
      link.click()
      setTimeout(() => URL.revokeObjectURL(url), 5000)
    }
    message.textContent = copyImage ? '图片已复制' : '已发起 PNG 下载'
  } catch (error) {
    message.textContent = String(error?.message ?? error)
  }
}

refresh.addEventListener('click', load)
copy.addEventListener('click', () => exportImage(true))
save.addEventListener('click', () => exportImage(false))
load()

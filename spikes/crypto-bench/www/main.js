// 測るページの画面。測る処理は worker.js（裏の処理）で動かし、結果をここに出す。結果はどこにも送らない。
import { formatBytes, formatTime, GROUPS, PLAN, SEND_TARGET_BYTES } from './plan.js'
import { sendSizes, textReport } from './report.js'

const $ = (id) => document.getElementById(id)
const start = $('start')
let worker
let lastText = ''

function showError(message) {
  $('error').textContent = message
  $('error').hidden = false
  $('progress').hidden = true
  start.disabled = false
  start.textContent = 'もう一度測る'
}

function element(tag, className, text) {
  const node = document.createElement(tag)
  if (className) node.className = className
  if (text !== undefined) node.textContent = text
  return node
}

function item(name, note, numbers, target) {
  const box = element('div', 'item')
  box.append(element('div', 'name', name))
  if (note) box.append(element('div', 'note', note))
  const nums = element('div', 'nums')
  for (const [text, className] of numbers) nums.append(element('span', className ?? '', text))
  box.append(nums)
  if (target) box.append(element('div', 'target', target))
  return box
}

function showResult(report) {
  const { facts } = report
  $('summary').textContent = `${facts.letters.toLocaleString('ja-JP')}字・${facts.scenes}場面の作品で測りました。「中央」は真ん中の値、「95%」は遅いほうから5%を除いた最大です。小さいほど速いです。`
  const groups = $('groups')
  groups.replaceChildren()
  for (const group of GROUPS) {
    groups.append(element('h3', '', group.title), element('p', 'about', group.about))
    for (const entry of PLAN.filter((entry) => entry.group === group.id)) {
      const result = report.results.find((r) => r.id === entry.id)
      const numbers = result?.error
        ? [['測れませんでした', 'bad']]
        : [[`中央 ${formatTime(result.median)}`], [`95% ${formatTime(result.p95)}`]]
      groups.append(item(entry.label, entry.note, numbers, entry.target))
    }
  }
  const sizes = sendSizes(facts)
  groups.append(
    element('h3', '', '5秒ぶん書き続けたときに送る大きさ'),
    element('p', 'about', '5秒ぶんの記録1件を、暗号にした大きさ。'),
    item(
      '記録1件',
      `中身は中央 ${formatBytes(facts.recordBody.median)}、最大 ${formatBytes(facts.recordBody.max)}`,
      [[`中央 ${formatBytes(sizes.median)}`], [`95% ${formatBytes(sizes.p95)}`], [`最大 ${formatBytes(sizes.max)}`, sizes.ok ? 'good' : 'bad']],
      `目標 ${formatBytes(SEND_TARGET_BYTES)} 以内`,
    ),
  )
  lastText = textReport(report)
  $('text').value = lastText
  $('result').hidden = false
}

function begin() {
  start.disabled = true
  $('error').hidden = true
  $('result').hidden = true
  $('progress').hidden = false
  $('bar').value = 0
  $('step').textContent = 'プログラムを読んでいます'
  worker?.terminate()
  try {
    worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' })
  } catch (error) {
    showError(`裏の処理を始められませんでした。${error}`)
    return
  }
  worker.onerror = (event) => showError(`測れませんでした。${event.message || '裏の処理が止まりました'}`)
  worker.onmessage = ({ data }) => {
    if (data.type === 'ready') worker.postMessage({ type: 'start' })
    else if (data.type === 'progress') {
      $('bar').value = data.done / data.total
      $('step').textContent = `${data.done + 1 > data.total ? data.total : data.done} / ${data.total}　${data.label}`
    } else if (data.type === 'failed') showError(`測れませんでした。${data.message}`)
    else if (data.type === 'done') {
      $('progress').hidden = true
      start.disabled = false
      start.textContent = 'もう一度測る'
      window.measureReport = data.report
      showResult(data.report)
      worker.terminate()
    }
  }
}

$('copy').addEventListener('click', async () => {
  const note = $('copied')
  try {
    await navigator.clipboard.writeText(lastText)
    note.textContent = 'コピーしました'
  } catch {
    $('text').select()
    note.textContent = '下の文字を選びました。コピーしてください'
  }
  setTimeout(() => (note.textContent = ''), 4000)
})
start.addEventListener('click', begin)
window.measureReady = true

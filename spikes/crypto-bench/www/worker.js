// 測る処理の本体。画面とは別の裏の処理（Worker）で動かし、画面に結果を送る。結果はどこにも送らない。
import init, * as bench from './crypto_bench.js'
import { PLAN, SETTINGS, summarize } from './plan.js'

const LETTERS = 200_000
const SCENES = 100

const send = (message) => self.postMessage(message)

/** 時計の刻み（ミリ秒）。iPhone の Safari は1ミリ秒ごとに粗い。 */
function clockStep() {
  let step = Infinity
  for (let i = 0; i < 20; i++) {
    const start = performance.now()
    let now = start
    while (now === start) now = performance.now()
    step = Math.min(step, now - start)
  }
  return step
}

/** `run(iters)`（かかったミリ秒の合計を返す）を、組で繰り返して測る。 */
function measure(run, step) {
  // 1組が長くなるよう、回数を倍にしていく。ならし運転を兼ねる
  const target = Math.max(SETTINGS.batchMs, step * 20)
  let iters = 1
  while (run(iters) < target && iters < 1 << 24) iters *= 2
  const perOp = []
  const begun = performance.now()
  while (perOp.length < SETTINGS.batches) {
    perOp.push((run(iters) / iters) * 1000) // マイクロ秒
    if (perOp.length >= SETTINGS.minBatches && performance.now() - begun > SETTINGS.budgetMs) break
  }
  return { iters, ...summarize(perOp) }
}

async function start() {
  const problems = []
  const loadStart = performance.now()
  await init()
  const loadMs = performance.now() - loadStart
  if (!bench.self_check()) throw new Error('暗号の往復の確認（self_check）に失敗した')
  const step = clockStep()
  send({ type: 'progress', done: 0, total: PLAN.length, label: '20万字の作品を作っています' })
  const buildStart = performance.now()
  const work = new bench.Bench(LETTERS, SCENES)
  const buildMs = performance.now() - buildStart
  const facts = JSON.parse(work.facts())

  const results = []
  for (const [index, item] of PLAN.entries()) {
    send({ type: 'progress', done: index, total: PLAN.length, label: item.label })
    await new Promise((resolve) => setTimeout(resolve)) // 画面の更新を通す
    try {
      const run = item.kind === 'work' ? (iters) => work.run(item.op, iters) : (iters) => bench.run(item.op, item.size, iters)
      results.push({ id: item.id, ...measure(run, step) })
    } catch (error) {
      problems.push(`${item.id}: ${error}`)
      results.push({ id: item.id, error: String(error) })
    }
  }
  send({
    type: 'done',
    report: {
      environment: {
        userAgent: navigator.userAgent,
        hardwareConcurrency: navigator.hardwareConcurrency,
        deviceMemory: navigator.deviceMemory ?? null,
        clockStepMs: step,
      },
      settings: SETTINGS,
      loadMs,
      buildMs,
      facts,
      results,
      problems,
    },
  })
}

self.onmessage = (event) => {
  if (event.data?.type !== 'start') return
  start().catch((error) => send({ type: 'failed', message: String(error?.message ?? error) }))
}
send({ type: 'ready' })

// 測るページ（www/）を Chromium で開いて測る。ページが、裏の処理（Worker）で全部の項目を測り、数が出ることも確かめる。
// 使い方：./build.sh && pnpm install && pnpm run bench [-- 引数]
//   --dir <フォルダ>       配るフォルダ（既定は target/crypto-bench/full）。dev のページと同じ決まり（Caddyfile の CSP など）で配る
//   --url <アドレス>       自分では配らず、このアドレスの測るページを開く（Docker の箱の Caddy を確かめるとき。例 http://127.0.0.1:8080/measure/）
//   --rates 1,4            CPU を何倍遅くして測るか（既定は 1,4）。CDP の Emulation.setCPUThrottlingRate
//   --contend N            Chromium を1つのコアに閉じ込め、同じコアで N-1 個の空回りの処理を回して、およそ N 倍遅くして測る。
//                          CDP の CPU の制限は Worker に効かないので、その代わり（rates は 1 にして使う）
//   --json <ファイル>      結果を JSON で書く
//   --photo <ファイル>     幅390px で、結果の画面の写真を撮る
//   --sizes                ./build.sh sizes で作った、部品ごとの wasm の大きさも出す
import { createReadStream, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { spawn } from 'node:child_process'
import { createServer } from 'node:http'
import { cpus, loadavg, tmpdir } from 'node:os'
import { dirname, extname, join, normalize } from 'node:path'
import { fileURLToPath } from 'node:url'
import { brotliCompressSync, constants, gzipSync } from 'node:zlib'
import { chromium } from 'playwright'
import { PLAN, SETTINGS } from './www/plan.js'
import { textReport } from './www/report.js'

const args = process.argv.slice(2)
const option = (name, fallback) => (args.includes(name) ? args[args.indexOf(name) + 1] : fallback)
const root = option('--dir', fileURLToPath(new URL('../../target/crypto-bench', import.meta.url)))
const external = option('--url')
const rates = option('--rates', '1,4').split(',').map(Number)
const jsonPath = option('--json')
const photoPath = option('--photo')
const contend = Number(option('--contend', 0))

// ---- 配信：dev のページ（deploy/Caddyfile）と同じ決まりで、/measure/ に置く
const caddy = readFileSync(new URL('../../deploy/Caddyfile', import.meta.url), 'utf8')
const policy = caddy.match(/Content-Security-Policy "(.+)"/)[1]
const types = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.wasm': 'application/wasm' }
const served = []
let server
if (!external) {
  const dist = join(root, 'full')
  server = createServer((request, response) => {
    const { pathname } = new URL(request.url, 'http://localhost')
    served.push(pathname)
    if (pathname === '/measure') return void response.writeHead(308, { location: '/measure/' }).end()
    if (!pathname.startsWith('/measure/')) return void response.writeHead(404).end()
    const name = normalize(pathname.slice('/measure/'.length) || 'index.html')
    if (name.startsWith('..')) return void response.writeHead(404).end()
    createReadStream(join(dist, name))
      .on('open', () =>
        response.writeHead(200, {
          'content-type': types[extname(name)] ?? 'application/octet-stream',
          'content-security-policy': policy,
          'cache-control': 'private, no-cache',
        }),
      )
      .on('error', () => response.writeHead(404).end())
      .pipe(response)
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
}
const address = external ?? `http://127.0.0.1:${server.address().port}/measure/`

// ---- 結果が出ているか
function validate(report) {
  const bad = []
  for (const item of PLAN) {
    const r = report.results.find((r) => r.id === item.id)
    if (!r) bad.push(`${item.id}：結果が無い`)
    else if (r.error) bad.push(`${item.id}：${r.error}`)
    else if (!(r.median > 0 && r.p95 >= r.median && r.batches >= SETTINGS.minBatches && r.iters >= 1)) bad.push(`${item.id}：数がおかしい ${JSON.stringify(r)}`)
  }
  const f = report.facts
  if (!(f.letters === 200000 && f.records > 10000 && f.tail === 1000 && f.recordSealed.max > 0)) bad.push(`作品の数がおかしい ${JSON.stringify(f)}`)
  return bad
}

// ---- --contend：Chromium を最後のコアに閉じ込め、同じコアで空回りの処理を回す
const spinners = []
let launchOptions = { channel: 'chromium' }
if (contend > 1) {
  const core = String(cpus().length - 1)
  const home = join(process.env.HOME, '.cache/ms-playwright')
  const dir = readdirSync(home).find((name) => name.startsWith('chromium-') && existsSync(join(home, name, 'chrome-linux64/chrome')))
  const wrapper = join(tmpdir(), `crypto-bench-chrome-${process.pid}.sh`)
  writeFileSync(wrapper, `#!/bin/sh\nexec taskset -c ${core} "${join(home, dir, 'chrome-linux64/chrome')}" "$@"\n`, { mode: 0o755 })
  for (let i = 1; i < contend; i++) spinners.push(spawn('taskset', ['-c', core, 'sh', '-c', 'while :; do :; done'], { stdio: 'ignore' }))
  launchOptions = { executablePath: wrapper }
}
const browser = await chromium.launch(launchOptions)
const problems = []
const runs = []
console.log(`環境：Chromium ${browser.version()} / ${cpus()[0].model} (${cpus().length} コア) / 負荷（1分）${loadavg()[0].toFixed(2)}`)
for (const rate of rates) {
  const photo = photoPath && rate === rates[0]
  const context = await browser.newContext({ viewport: photo ? { width: 390, height: 844 } : { width: 1000, height: 800 }, deviceScaleFactor: photo ? 2 : 1 })
  const page = await context.newPage()
  const pageProblems = []
  page.on('pageerror', (error) => pageProblems.push(String(error)))
  page.on('console', (message) => {
    if (message.type() === 'error') pageProblems.push(message.text())
  })
  page.on('requestfailed', (request) => pageProblems.push(`読めなかった：${request.url()}`))
  page.on('response', (response) => {
    if (response.status() >= 400) pageProblems.push(`${response.status()}：${response.url()}`)
  })
  const client = await context.newCDPSession(page)
  await client.send('Emulation.setCPUThrottlingRate', { rate })
  await page.goto(address)
  await page.waitForFunction(() => window.measureReady)
  const started = Date.now()
  await page.click('#start')
  await page.waitForFunction(() => window.measureReport || !document.querySelector('#error').hidden, null, { timeout: 15 * 60_000, polling: 500 })
  const seconds = (Date.now() - started) / 1000
  const report = await page.evaluate(() => window.measureReport)
  if (!report) {
    pageProblems.push(`画面の知らせ：${await page.textContent('#error')}`)
    problems.push(...pageProblems.map((p) => `rate ${rate}：${p}`))
    runs.push({ rate, seconds, failed: true })
    await context.close()
    continue
  }
  report.note = contend > 1 ? `1つのコアに閉じ込め、空回りの処理を ${contend - 1} 個回して、およそ ${contend} 倍遅くした` : rate === 1 ? 'そのまま' : `CPU を ${rate} 倍遅くした（CDP の Emulation.setCPUThrottlingRate）`
  const bad = validate(report)
  problems.push(...[...bad, ...pageProblems].map((p) => `rate ${rate}：${p}`))
  // 画面にも出ているか
  const shown = await page.evaluate(() => ({ visible: !document.querySelector('#result').hidden, items: document.querySelectorAll('#groups .item').length }))
  if (!shown.visible || shown.items < PLAN.length + 1) problems.push(`rate ${rate}：結果の画面が足りない ${JSON.stringify(shown)}`)
  if (photo) {
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
    if (overflow > 0) problems.push(`rate ${rate}：幅390px で横にはみ出る（${overflow}px）`)
    mkdirSync(dirname(photoPath), { recursive: true })
    await page.screenshot({ path: photoPath, fullPage: true })
  }
  runs.push({ rate, seconds, report })
  console.log(`\n# ${contend > 1 ? `${contend} 倍遅く（コアを分け合う）` : rate === 1 ? '等倍' : `CPU ${rate} 倍遅く（CDP）`}：全部で ${seconds.toFixed(1)} 秒（作品を作る ${(report.buildMs / 1000).toFixed(1)} 秒を含む）\n`)
  console.log(textReport(report))
  await context.close()
}

// ---- Worker にも遅くする設定が効いたか：同じ項目の中央値の比
const base = runs.find((r) => r.rate === 1 && r.report)
for (const run of runs.filter((r) => r.rate !== 1 && r.report && base)) {
  const ratios = ['rebuild_all', 'open_cloud', 'verify'].map((id) => run.report.results.find((r) => r.id === id).median / base.report.results.find((r) => r.id === id).median)
  run.effect = ratios
  console.log(`\nWorker での遅くした効き（rate ${run.rate}、実際の比。rebuild_all・open_cloud・verify）：${ratios.map((x) => x.toFixed(2)).join(' / ')}`)
  if (Math.max(...ratios) < run.rate / 2) console.log(`→ CDP の CPU の制限は、Worker に効いていない（CDP は「Operation is only supported for pages, not workers」と答える）。この rate の数は、等倍と同じとして扱う`)
}

// ---- wasm の大きさ（./build.sh sizes で作った分）
const kb = (bytes) => (bytes / 1024).toFixed(1)
const sizes = []
if (args.includes('--sizes')) {
  for (const name of readdirSync(root)) {
    const path = join(root, name, 'crypto_bench_bg.wasm')
    if (!existsSync(path) || !statSync(path).isFile()) continue
    const wasm = readFileSync(path)
    const brotli = brotliCompressSync(wasm, { params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_LGWIN]: 24, [constants.BROTLI_PARAM_SIZE_HINT]: wasm.length } })
    sizes.push({ name, raw: wasm.length, gzip: gzipSync(wasm, { level: 9 }).length, brotli: brotli.length })
  }
  console.log('\n| wasm | 圧縮前 | gzip | brotli |\n|---|---|---|---|')
  for (const s of sizes) console.log(`| ${s.name} | ${kb(s.raw)} KB | ${kb(s.gzip)} KB | ${kb(s.brotli)} KB |`)
}

console.log(`\n負荷（1分）：${loadavg()[0].toFixed(2)}`)
if (!external) {
  const missing = ['/measure/', '/measure/worker.js', '/measure/crypto_bench_bg.wasm'].filter((p) => !served.includes(p))
  if (missing.length) problems.push(`読まれなかった：${missing.join(' ')}`)
}
if (problems.length) console.log('\n問題：\n' + problems.map((p) => `- ${p}`).join('\n'))
else console.log('\n全部の項目の数が出て、画面にも出た。CSP の違反・読み込みの失敗は無し')
if (jsonPath) writeFileSync(jsonPath, JSON.stringify({ chromium: browser.version(), cpu: cpus()[0].model, cores: cpus().length, runs, sizes, problems }, null, 2))
await browser.close()
for (const spinner of spinners) spinner.kill()
server?.close()
process.exitCode = problems.length ? 1 : 0

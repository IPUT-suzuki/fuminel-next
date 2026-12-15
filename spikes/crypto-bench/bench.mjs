// target/crypto-bench/ の wasm を Chromium で動かし、暗号の速さと wasm の大きさを測る。
// 使い方：./build.sh [sizes] && pnpm install && pnpm run bench [-- --json 結果.json] [-- --dir 別の出力先]
import { createReadStream, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { cpus } from 'node:os'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { brotliCompressSync, constants, gzipSync } from 'node:zlib'
import { chromium } from 'playwright'

const args = process.argv.slice(2)
const option = (name, fallback) => (args.includes(name) ? args[args.indexOf(name) + 1] : fallback)
const root = option('--dir', fileURLToPath(new URL('../../target/crypto-bench', import.meta.url)))
const jsonPath = option('--json')
const batches = Number(option('--batches', 9))

// ---- wasm の大きさ（圧縮前・gzip・brotli）
const kb = (bytes) => (bytes / 1024).toFixed(1)
const sizes = []
for (const name of readdirSync(root)) {
  const path = join(root, name, 'crypto_bench_bg.wasm')
  try {
    statSync(path)
  } catch {
    continue
  }
  const wasm = readFileSync(path)
  const brotli = brotliCompressSync(wasm, {
    params: {
      [constants.BROTLI_PARAM_QUALITY]: 11,
      [constants.BROTLI_PARAM_LGWIN]: 24,
      [constants.BROTLI_PARAM_SIZE_HINT]: wasm.length,
    },
  })
  sizes.push({ name, raw: wasm.length, gzip: gzipSync(wasm, { level: 9 }).length, brotli: brotli.length })
}

// ---- 配信：full/ だけ
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm' }
const dist = join(root, 'full')
const server = createServer((request, response) => {
  const name = request.url === '/' ? 'index.html' : request.url.slice(1)
  createReadStream(join(dist, name))
    .on('open', () => response.writeHead(200, { 'content-type': types[extname(name)] ?? 'application/octet-stream' }))
    .on('error', () => response.writeHead(404).end())
    .pipe(response)
})
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))

const browser = await chromium.launch({ channel: 'chromium' })
const page = await browser.newPage()
const problems = []
page.on('pageerror', (error) => problems.push(String(error)))
page.on('console', (message) => {
  if (message.type() === 'error' && !message.text().includes('404')) problems.push(message.text())
})
const started = Date.now()
await page.goto(`http://127.0.0.1:${server.address().port}/`)
await page.waitForFunction(() => window.cryptoBench)
const loadMs = Date.now() - started
const selfCheck = await page.evaluate(() => window.cryptoBench.self_check())
if (!selfCheck) throw new Error('wasm の中の往復の確認（self_check）に失敗した')

// ---- 時間：1回が短いので、1バッチが 30ミリ秒以上になる回数を決め、バッチを繰り返して中央値を取る
const measure = (op, size) =>
  page.evaluate(
    ({ op, size, batches }) => {
      const run = (iters) => window.cryptoBench.run(op, size, iters)
      let iters = 1
      while (run(iters) < 30) iters *= 2 // ならし運転を兼ねる
      const perOp = []
      for (let i = 0; i < batches; i++) perOp.push((run(iters) / iters) * 1000) // マイクロ秒
      perOp.sort((a, b) => a - b)
      return { iters, median: perOp[Math.floor(perOp.length / 2)], min: perOp[0], max: perOp.at(-1) }
    },
    { op, size, batches },
  )

const plan = [
  ['記録を封じる（日本語 80B → 512B）', 'seal_record', 80],
  ['記録を開ける（日本語 80B → 512B）', 'open_record', 80],
  ['記録を封じる（日本語 400B → 512B）', 'seal_record', 400],
  ['記録を開ける（日本語 400B → 512B）', 'open_record', 400],
  ['記録を封じる（乱数 512B → 1024B、最悪）', 'seal_record_random', 512],
  ['記録を開ける（乱数 512B → 1024B、最悪）', 'open_record_random', 512],
  ['まとめを封じる（日本語 64KB）', 'seal_snapshot', 65536],
  ['まとめを開ける（日本語 64KB）', 'open_snapshot', 65536],
  ['まとめを封じる（乱数 64KB、最悪）', 'seal_snapshot_random', 65536],
  ['まとめを開ける（乱数 64KB、最悪）', 'open_snapshot_random', 65536],
  ['封じる側の準備（端末ごとの鍵）', 'sealer_new', 0],
  ['作品の鍵を主鍵で包む', 'wrap_work_key', 0],
  ['作品の鍵を主鍵で開ける', 'unwrap_work_key', 0],
  ['署名の鍵を作る（ML-DSA-65 + Ed25519）', 'sign_keygen', 0],
  ['署名する（32B、両方）', 'sign', 0],
  ['署名を確認する（32B、両方）', 'verify', 0],
  ['署名の公開鍵を読む', 'public_key_decode', 0],
  ['鍵の受け渡しの鍵を作る（X-Wing）', 'kem_keygen', 0],
  ['公開鍵を読んで検査する（X-Wing）', 'kem_public_key_check', 0],
  ['カプセル化する（X-Wing）', 'kem_encapsulate', 0],
  ['カプセル解除する（X-Wing）', 'kem_decapsulate', 0],
  ['秘密を公開鍵で包む（64B）', 'kem_seal_to', 0],
  ['秘密を開ける（64B）', 'kem_open_from', 0],
  ['復元コードを作る', 'recovery_generate', 0],
  ['復元コードを読む（24語 → 検査 → 主鍵）', 'recovery_parse', 0],
  ['主鍵を作る（HKDF）', 'recovery_master_key', 0],
]
const results = []
for (const [label, op, size] of plan) {
  const r = await measure(op, size)
  results.push({ label, op, size, ...r })
}

const chromiumVersion = browser.version()
const environment = {
  chromium: chromiumVersion,
  cpu: cpus()[0].model,
  cores: cpus().length,
  batches,
  loadMs,
  note: 'headless Chromium の画面の処理（メインスレッド）で測定。1回の時間は、30ミリ秒以上のバッチを繰り返した中央値',
}

const us = (v) => (v >= 1000 ? `${(v / 1000).toFixed(2)} ms` : `${v.toFixed(1)} µs`)
console.log(`環境：Chromium ${chromiumVersion} / ${environment.cpu} (${environment.cores} コア)`)
console.log(`wasm の読み込みと初期化：${loadMs} ミリ秒（接続・読み込み・コンパイル込み）\n`)
console.log('| 操作 | 中央値 | 最小 | 最大 | 1バッチの回数 |')
console.log('|---|---|---|---|---|')
for (const r of results) console.log(`| ${r.label} | ${us(r.median)} | ${us(r.min)} | ${us(r.max)} | ${r.iters} |`)
console.log('\n| wasm | 圧縮前 | gzip | brotli |')
console.log('|---|---|---|---|')
for (const s of sizes) console.log(`| ${s.name} | ${kb(s.raw)} KB | ${kb(s.gzip)} KB | ${kb(s.brotli)} KB |`)
if (problems.length) console.log('\n画面のエラー：', problems)
if (jsonPath) writeFileSync(jsonPath, JSON.stringify({ environment, results, sizes, problems }, null, 2))
await browser.close()
server.close()
process.exitCode = problems.length ? 1 : 0

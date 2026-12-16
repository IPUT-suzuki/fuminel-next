// wasm-opt（binaryen）で、書く画面のプログラムがどれだけ小さくなるかと、打鍵の計算が遅くならないかを測る。
// 入れるかどうかは決めない。数を出すだけ。
// 使い方：../../crates/web/build.sh のあとに、node wasm-opt.mjs [--dist ../../dist] [--out ../../target/wasm-opt] [--rounds 3] [--wasm-opt <wasm-opt のパス>]
//   --wasm-opt を省くと、binaryen の公式の配布物（GitHub の WebAssembly/binaryen の Releases）を、
//   版と SHA-256 を固定して target/binaryen/ に取ってくる。SHA-256 が合わなければ止まる。
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { brotliCompressSync, constants } from 'node:zlib'

const args = process.argv.slice(2)
const option = (name, fallback) => (args.includes(name) ? args[args.indexOf(name) + 1] : fallback)
const here = (path) => fileURLToPath(new URL(path, import.meta.url))
const dist = option('--dist', here('../../dist'))
const out = option('--out', here('../../target/wasm-opt'))
const rounds = Number(option('--rounds', 3))

// 公式の配布物。SHA-256 は、同じ Releases の `.sha256` ファイルと、取ってきた物の両方で確かめた値
const BINARYEN = {
  version: 'version_134.a',
  url: 'https://github.com/WebAssembly/binaryen/releases/download/version_134.a/binaryen-version_134.a-x86_64-linux.tar.gz',
  sha256: '1d36402f83ccef82f7d53ed5cc4a1f55b73b4e9e141e469397cdcdc33d46f6dd',
}

async function wasmOpt() {
  const given = option('--wasm-opt')
  if (given) return given
  const home = here('../../target/binaryen')
  const bin = join(home, `binaryen-${BINARYEN.version}`, 'bin', 'wasm-opt')
  if (!existsSync(bin)) {
    mkdirSync(home, { recursive: true })
    const response = await fetch(BINARYEN.url)
    if (!response.ok) throw new Error(`binaryen を取れなかった：${response.status}`)
    const bytes = Buffer.from(await response.arrayBuffer())
    const sha = createHash('sha256').update(bytes).digest('hex')
    if (sha !== BINARYEN.sha256) throw new Error(`binaryen の SHA-256 が合わない：${sha}`)
    const tar = join(home, 'binaryen.tar.gz')
    writeFileSync(tar, bytes)
    execFileSync('tar', ['-xzf', tar, '-C', home])
  }
  return bin
}

const brotli = (bytes) =>
  brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_LGWIN]: 24, [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length } }).length
const kb = (bytes) => `${(bytes / 1024).toFixed(1)}KB`
// 設計書11章と同じ、1MB = 1,000,000 バイト
const mb = (bytes) => `${(bytes / 1e6).toFixed(3)}MB`

const tool = await wasmOpt()
const version = execFileSync(tool, ['--version']).toString().trim()
console.log(`${version}（${BINARYEN.version}、SHA-256 ${BINARYEN.sha256}）\n`)

// プログラムは版の番号のフォルダにある（build.sh）
const folder = join('v', readdirSync(join(dist, 'v'))[0])
const programs = ['web_bg.wasm', 'storage-worker_bg.wasm'].map((name) => join(folder, name))
const levels = [
  ['なし', null],
  ['-O3', '-O3'],
  ['-Oz', '-Oz'],
]
rmSync(out, { recursive: true, force: true })
mkdirSync(out, { recursive: true })

// ---- 大きさ
const sizes = {}
for (const [label, flag] of levels) {
  sizes[label] = {}
  const variant = join(out, `dist-${label}`)
  cpSync(dist, variant, { recursive: true })
  for (const name of programs) {
    const path = join(variant, name)
    if (flag) {
      const started = Date.now()
      // 機能の指定は付けない。入力の target_features の欄から読む。`--all-features` を付けると、
      // ブラウザが読めない形（import の圧縮）で書き出して、画面が開かなくなる
      execFileSync(tool, [flag, path, '-o', path], { stdio: ['ignore', 'ignore', 'inherit'] })
      sizes[label][`${name}:seconds`] = (Date.now() - started) / 1000
    }
    const bytes = readFileSync(path)
    sizes[label][name] = { raw: bytes.length, brotli: brotli(bytes) }
  }
}
console.log('## 大きさ（brotli 11。dev のページと同じ圧縮）\n')
console.log('| 最適化 | ' + programs.map((n) => `${n} 圧縮前 | ${n} brotli`).join(' | ') + ' | brotli の合計 | 変わり |')
console.log('|---|' + '---|'.repeat(programs.length * 2 + 2))
const baseTotal = programs.reduce((sum, n) => sum + sizes['なし'][n].brotli, 0)
for (const [label] of levels) {
  const total = programs.reduce((sum, n) => sum + sizes[label][n].brotli, 0)
  const change = label === 'なし' ? '' : `${total - baseTotal >= 0 ? '+' : ''}${kb(total - baseTotal)}（${(((total - baseTotal) / baseTotal) * 100).toFixed(1)}%）`
  console.log(`| ${label} | ${programs.map((n) => `${mb(sizes[label][n].raw)} | ${mb(sizes[label][n].brotli)}`).join(' | ')} | ${mb(total)} | ${change} |`)
}
for (const [label] of levels.slice(1)) console.log(`\nwasm-opt ${label} の時間：${programs.map((n) => `${n} ${sizes[label][`${n}:seconds`].toFixed(0)}秒`).join('、')}`)

// ---- 打鍵の計算（crates/web/check の bench）。順番の偏りが出ないよう、1周ごとに順番を回す
console.log(`\n## 打鍵の計算（段落1つを組む時間。ミリ秒。${rounds}周の中央値）\n`)
const check = here('../../crates/web/check')
const samples = {} // label -> case -> {median: [], p95: []}
const order = levels.map(([label]) => label)
for (let round = 0; round < rounds; round++) {
  const turn = [...order.slice(round % order.length), ...order.slice(0, round % order.length)]
  for (const label of turn) {
    const result = spawnSync('node', ['bench.mjs'], { cwd: check, env: { ...process.env, CHECK_DIST: join(out, `dist-${label}`) }, encoding: 'utf8', timeout: 20 * 60_000 })
    if (result.status !== 0) throw new Error(`bench が失敗した（${label}）：${result.stderr || result.stdout}`)
    for (const line of result.stdout.split('\n')) {
      const m = line.match(/^(.+?)　(.+?)　中央 ([\d.]+) \/ 95% ([\d.]+) \/ 最大 ([\d.]+) ミリ秒/)
      if (!m) continue
      const key = `${m[1]} ${m[2]}`
      const entry = ((samples[label] ??= {})[key] ??= { median: [], p95: [] })
      entry.median.push(Number(m[3]))
      entry.p95.push(Number(m[4]))
    }
  }
}
const middle = (values) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]
console.log('| 場合 | ' + order.map((l) => `${l} 中央 / 95%`).join(' | ') + ' |')
console.log('|---|' + '---|'.repeat(order.length))
for (const key of Object.keys(samples['なし'])) {
  console.log(`| ${key} | ${order.map((l) => `${middle(samples[l][key].median).toFixed(1)} / ${middle(samples[l][key].p95).toFixed(1)}`).join(' | ')} |`)
}
writeFileSync(join(out, 'result.json'), JSON.stringify({ version, binaryen: BINARYEN, sizes, samples }, null, 2))
console.log(`\n結果：${join(out, 'result.json')}（${statSync(join(out, 'result.json')).size}バイト）`)

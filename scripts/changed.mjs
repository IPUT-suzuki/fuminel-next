// 変わったファイルから、CI で回すものを決める。GitHub Actions の出力の形で書き出す。
// 使い方：node scripts/changed.mjs <前の commit> <後の commit>
//         node scripts/changed.mjs --all   （main への PR、定期の確認、手で回すとき。変わった場所に関わらず、全部を回す）
//
// `code`    文書のほかに変わったものがあれば true
// `browser` 回すブラウザの試験。無ければ空
// `areas`   回す領域（空白で区切る）。`all` は全部。画面の試験は、この領域と通しの試験だけを回す（scripts/browser/areas.mjs、#286）
// `other_areas`  Safari などのほかの環境が、PR で回す領域。入力・保存・組版のうち、`areas` に入るもの。空なら、ほかの環境は回さない
// `shards`  ブラウザの試験を分ける台の番号。試験が増えたら、台数も増える
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { loadTimes, shardCount } from './browser/balance.mjs'
import { AREAS, decideAreas, listTests, otherEnvAreas, selectedTests } from './browser/areas.mjs'

/** crate と、その crate が使うこのリポジトリの crate。あとから依存を足しても、ここは直さなくてよい。 */
const closure = (name, found = new Set()) => {
  if (found.has(name)) return found
  found.add(name)
  const toml = readFileSync(`crates/${name}/Cargo.toml`, 'utf8').replace(/^\[dev-dependencies\][^[]*/m, '')
  for (const [, used] of toml.matchAll(/path = "\.\.\/([^"/]+)"/g)) closure(used, found)
  return found
}

const suites = ['web', 'platform-web'].map((crate) => ({ crate, crates: closure(crate) }))

const isText = (file) => file.endsWith('.md')

/** 知らない場所が変わったら、回すほうに倒す。 */
const concerns = ({ crate, crates }, file) => {
  if (isText(file) || /^(\.claude|docs|tools|spikes)\/|^Dockerfile$|^\.dockerignore$|^scripts\/check-quick\.sh$/.test(file)) return false
  // フォントと配信の設定を使うのは、画面だけ
  if (/^(assets|deploy)\//.test(file)) return crate === 'web'
  const [, owner, part] = file.match(/^crates\/([^/]+)\/([^/]+)/) ?? []
  if (!owner || owner === crate) return true
  // ほかの crate の試験と見本は、ブラウザで開くものに入らない
  return crates.has(owner) && !['check', 'examples', 'tests'].includes(part)
}

/** `--all`：main への PR、定期の確認、手で回すとき。変わった場所に関わらず、全部の領域を、全部の環境で回す。 */
const full = process.argv.includes('--all')
const files = full
  ? []
  : execFileSync('git', ['diff', '--name-only', '-z', ...process.argv.slice(2).filter((arg) => !arg.startsWith('--')).slice(0, 2)], { encoding: 'utf8' })
      .split('\0')
      .filter(Boolean)
/** 回す領域を決めるとき、試験に関わるファイル。文書などは含まない。 */
const relevant = files.filter((file) => suites.some((suite) => concerns(suite, file)))
const tests = Object.fromEntries(suites.map(({ crate }) => [crate, listTests(crate)]))
const allTests = Object.values(tests).flat()
let areas = full ? null : decideAreas(relevant, allTests)
/** 回す領域に試験のある suite だけ回す。 */
let browser = full ? suites : suites.filter((suite) => files.some((file) => concerns(suite, file)) && selectedTests(tests[suite.crate], areas).length)
// 回る試験が1件も無いまま、緑にならないように：関わるファイルがあるのに0件なら、全部に倒す
if (!browser.length && relevant.length) {
  areas = null
  browser = suites.filter((suite) => files.some((file) => concerns(suite, file)))
}
console.log(`code=${full || files.some((file) => !isText(file))}`)
console.log(`browser=${browser.map(({ crate }) => crate).join(' ')}`)
console.log(`areas=${areas ? AREAS.filter((area) => areas.has(area)).join(' ') : 'all'}`)
// ほかの環境（Safari など）。PR は入力・保存・組版のうち変えた領域だけ。`--all` は全部（`all`）
const other = otherEnvAreas(areas, full)
console.log(`other_areas=${browser.length ? (other ? AREAS.filter((area) => other.has(area)).join(' ') : 'all') : ''}`)

/** 1台に任せる時間（秒）の目安。台の数は、選ばれた試験の見積もりの合計（scripts/browser/times.json）をこれで割る（#304）。 */
const TARGET_SECONDS = 150
/** GitHub で同時に動かせる台数（20）を、ほかの PR と分け合う。 */
const MOST_SHARDS = 10
const chromium = loadTimes('chromium')
const selectedOf = (areas) => browser.flatMap(({ crate }) => selectedTests(tests[crate], areas))
const shards = shardCount(selectedOf(areas), chromium, TARGET_SECONDS, MOST_SHARDS)
console.log(`shards=${JSON.stringify(Array.from({ length: shards }, (_, i) => i + 1))}`)
/** macOS のランナーは、同時に動かせるのが5台まで（リポジトリが公開の間）。ほかの PR と分け合う。 */
const MOST_SAFARI_SHARDS = 4
/** Safari は遅く、1台に1つずつ動かすので、目安の秒を長くする（これまでの1台60件ぶんに近い）。 */
const SAFARI_TARGET_SECONDS = 420
const safari = shardCount(selectedOf(other), loadTimes('safari'), SAFARI_TARGET_SECONDS, MOST_SAFARI_SHARDS)
console.log(`safari_shards=${JSON.stringify(Array.from({ length: safari }, (_, i) => i + 1))}`)

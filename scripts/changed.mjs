// 変わったファイルから、CI で回すものを決める。GitHub Actions の出力の形で書き出す。
// 使い方：node scripts/changed.mjs <前の commit> <後の commit>
//
// `code`    文書のほかに変わったものがあれば true
// `browser` 回すブラウザの試験。無ければ空
// `areas`   回す領域（空白で区切る）。`all` は全部。画面の試験は、この領域と通しの試験だけを回す（scripts/browser/areas.mjs、#286）
// `other_areas`  Safari などのほかの環境が、PR で回す領域。入力・保存・組版のうち、`areas` に入るもの。空なら、ほかの環境は回さない
// `shards`  ブラウザの試験を分ける台の番号。試験が増えたら、台数も増える
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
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
  if (isText(file) || /^(\.claude|docs|tools|spikes)\/|^Dockerfile$|^\.dockerignore$/.test(file)) return false
  // フォントと配信の設定を使うのは、画面だけ
  if (/^(assets|deploy)\//.test(file)) return crate === 'web'
  const [, owner, part] = file.match(/^crates\/([^/]+)\/([^/]+)/) ?? []
  if (!owner || owner === crate) return true
  // ほかの crate の試験と見本は、ブラウザで開くものに入らない
  return crates.has(owner) && !['check', 'examples', 'tests'].includes(part)
}

const files = execFileSync('git', ['diff', '--name-only', '-z', ...process.argv.slice(2, 4)], { encoding: 'utf8' })
  .split('\0')
  .filter(Boolean)
/** 回す領域を決めるとき、試験に関わるファイル。文書などは含まない。 */
const relevant = files.filter((file) => suites.some((suite) => concerns(suite, file)))
const tests = Object.fromEntries(suites.map(({ crate }) => [crate, listTests(crate)]))
const allTests = Object.values(tests).flat()
let areas = decideAreas(relevant, allTests)
/** 回す領域に試験のある suite だけ回す。 */
let browser = suites.filter((suite) => files.some((file) => concerns(suite, file)) && selectedTests(tests[suite.crate], areas).length)
// 回る試験が1件も無いまま、緑にならないように：関わるファイルがあるのに0件なら、全部に倒す
if (!browser.length && relevant.length) {
  areas = null
  browser = suites.filter((suite) => files.some((file) => concerns(suite, file)))
}
console.log(`code=${files.some((file) => !isText(file))}`)
console.log(`browser=${browser.map(({ crate }) => crate).join(' ')}`)
console.log(`areas=${areas ? AREAS.filter((area) => areas.has(area)).join(' ') : 'all'}`)
const other = otherEnvAreas(areas, false)
console.log(`other_areas=${browser.length ? AREAS.filter((area) => other.has(area)).join(' ') : ''}`)

/** 1台に任せる `check(` の数。この数で、1台あたり2分半ほど（2026-12-16）。 */
const PER_SHARD = 30
/** GitHub で同時に動かせる台数（20）を、ほかの PR と分け合う。 */
const MOST_SHARDS = 10
const count = browser.reduce((sum, { crate }) => sum + selectedTests(tests[crate], areas).length, 0)
const shards = Math.min(MOST_SHARDS, Math.max(1, Math.ceil(count / PER_SHARD)))
console.log(`shards=${JSON.stringify(Array.from({ length: shards }, (_, i) => i + 1))}`)

// 変わったファイルから、CI で回すものを決める。GitHub Actions の出力の形で書き出す。
// 使い方：node scripts/changed.mjs <前の commit> <後の commit>
//         node scripts/changed.mjs --all   （main への PR と、定期の確認。変わった場所に関わらず、全部を回す）
//
// `code`    文書のほかに変わったものがあれば true
// `browser` 回すブラウザの試験。無ければ空
// `safari`  本物の Safari（macOS）を回すか。dev への PR では、画面・入力・保存の場所が変わったときだけ true（#239 のオーナーの決定）
// `shards`  ブラウザの試験を分ける台の番号。試験が増えたら、台数も増える
// `safari_shards`  本物の Safari（macOS）の台の番号。Safari は1台に1つの session しか持てず、1件が遅いので、台数で分ける
import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync } from 'node:fs'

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

const all = process.argv.includes('--all')
const files = all
  ? []
  : execFileSync('git', ['diff', '--name-only', '-z', ...process.argv.slice(2).filter((arg) => !arg.startsWith('--')).slice(0, 2)], { encoding: 'utf8' })
      .split('\0')
      .filter(Boolean)
const browser = all ? suites : suites.filter((suite) => files.some((file) => concerns(suite, file)))
/** 画面・入力・保存の場所：crate、試験の道具、フォントと配信の設定、組み立て、この仕事を決める workflow。 */
const screens = (file) => /^(crates|scripts\/browser|assets|deploy|\.github\/workflows)\/|^(Cargo\.(toml|lock)|rust-toolchain\.toml|scripts\/changed\.mjs)$/.test(file)
console.log(`code=${all || files.some((file) => !isText(file))}`)
console.log(`browser=${browser.map(({ crate }) => crate).join(' ')}`)
console.log(`safari=${all || (browser.length > 0 && files.some(screens))}`)

/** 1台に任せる `check(` の数。この数で、1台あたり2分半ほど（2026-12-16）。 */
const PER_SHARD = 30
/** GitHub で同時に動かせる台数（20）を、ほかの PR と分け合う。 */
const MOST_SHARDS = 10
const count = browser
  .flatMap(({ crate }) => readdirSync(`crates/${crate}/check`).map((file) => `crates/${crate}/check/${file}`))
  .filter((file) => file.endsWith('.mjs'))
  .reduce((sum, file) => sum + (readFileSync(file, 'utf8').match(/^\s*await check(Speed)?\(/gm)?.length ?? 0), 0)
const shards = Math.min(MOST_SHARDS, Math.max(1, Math.ceil(count / PER_SHARD)))
console.log(`shards=${JSON.stringify(Array.from({ length: shards }, (_, i) => i + 1))}`)
/** macOS のランナーは、同時に動かせるのが5台まで（リポジトリが公開の間）。ほかの PR と分け合う。 */
const MOST_SAFARI_SHARDS = 4
const safari = Math.min(MOST_SAFARI_SHARDS, Math.max(1, Math.ceil(count / 60)))
console.log(`safari_shards=${JSON.stringify(Array.from({ length: safari }, (_, i) => i + 1))}`)

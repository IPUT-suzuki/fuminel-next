// 変わったファイルから、CI で回すものを決める。GitHub Actions の出力の形で書き出す。
// 使い方：node scripts/changed.mjs <前の commit> <後の commit>
//
// `code`    文書のほかに変わったものがあれば true
// `browser` 回すブラウザの試験。無ければ空
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'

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
  if (isText(file) || /^(docs|tools|spikes)\/|^Dockerfile$|^\.dockerignore$/.test(file)) return false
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
const browser = suites.filter((suite) => files.some((file) => concerns(suite, file)))
console.log(`code=${files.some((file) => !isText(file))}`)
console.log(`browser=${browser.map(({ crate }) => crate).join(' ')}`)

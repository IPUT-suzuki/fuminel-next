// 画面の試験の「領域」。PR では、変えた領域の試験と、通しの試験だけを回す（#286）。
//
// 使い方：
//   - suite.mjs の `check` が、環境変数 CHECK_AREAS（空白で区切った領域。無い・空・`all` なら全部）に合わない試験を飛ばす
//   - scripts/changed.mjs が、変えたファイルから領域を決め、台数を数える
//   - 手で確かめる：node scripts/browser/areas.mjs            （領域ごとの試験の数と、まだ領域の無い試験）
//                    node scripts/browser/areas.mjs 入力 組版  （その領域で回る試験の名前）
//
// 試験のファイルの中には何も書かない。試験と領域の対応は、このファイルの `TESTS`（試験の側）と
// `SOURCES`（変えたファイルの側）だけに置く。どちらにも当てはまらないものは、全部に倒す：
//   - 領域の無い試験は、どの領域を回すときも回る
//   - 領域の決められないファイルを変えたら、全部の領域を回す
import { readdirSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

/** 領域。試験は、いくつかの領域に入ってよい。 */
export const AREAS = ['入力', '送り', '組版', '保存', '本棚', '目次', '見た目', '配信', 'フォント', '記録', '設定']

/** Safari・iPhone・iPad のシミュレーター・Android のエミュレーターが、dev への PR で回す領域（#239 のオーナーの決定）。 */
export const PR_OTHER_ENVS = ['入力', '保存', '組版']

const WEB = 'crates/web/check/'
const PLATFORM = 'crates/platform-web/check/'

/**
 * どの領域を回すときにも回す、短い通しの試験。名前の一部で選ぶ。
 * 1つの領域だけの PR でも、書く・保存する・本棚から開くという骨が動くことを確かめる。
 * 名前を変えたり消したりしたら、ここも直す（areas.test.mjs が、どれも見つかることを確かめる）。
 */
export const THROUGH = [
  '変換の途中と確定で文字が消えず、カーソルが飛ばず',
  '文字・改行・削除・切り取り・貼り付け・元に戻す・やり直す',
  '打ち続けている間は「保存しています」のまま、止めると「保存済み」になる',
  '設定が、開き直しても残る',
  '「書き始める」で書き、戻ると最後に書いた本の1枚になる',
  '打つのをやめて0.5秒で保存し、閉じて開き直しても残る',
]

/**
 * 試験の領域。上から見て、最初に合ったものを使う。`file` は試験を書いたファイル、`name` は試験の名前（名前に
 * `${…}` が入るものは、`〼` に置いて調べる）。どちらも書かなければ、そのファイルの試験すべて。
 */
export const TESTS = [
  // ---- 保存（platform-web は全部）
  { file: `${PLATFORM}check.mjs`, areas: ['保存'] },

  // ---- crates/web/check/ のファイル単位
  { file: `${WEB}shelf.mjs`, areas: ['本棚'] },
  { file: `${WEB}shelf-trash.mjs`, areas: ['本棚'] },
  { file: `${WEB}shelf-display.mjs`, areas: ['本棚'] },
  { file: `${WEB}settings.mjs`, areas: ['設定'] },
  { file: `${WEB}export.mjs`, areas: ['本棚', '目次'] },
  { file: `${WEB}import.mjs`, areas: ['本棚', '目次'] },
  { file: `${WEB}places.mjs`, name: /保存|読むだけ|タブ/, areas: ['本棚', '保存'] },
  { file: `${WEB}places.mjs`, areas: ['本棚'] },
  { file: `${WEB}toc.mjs`, areas: ['目次'] },
  { file: `${WEB}looks.mjs`, areas: ['見た目'] },
  { file: `${WEB}record.mjs`, areas: ['記録'] },
  { file: `${WEB}rescue.mjs`, areas: ['保存'] },
  { file: `${WEB}graphics.mjs`, areas: ['保存'] },
  { file: `${WEB}version.mjs`, areas: ['配信'] },
  { file: `${WEB}fling.mjs`, areas: ['送り'] },
  { file: `${WEB}finger-tools.mjs`, areas: ['入力'] },
  { file: `${WEB}fonts.mjs`, name: /^新しい版/, areas: ['配信'] },
  { file: `${WEB}fonts.mjs`, areas: ['フォント'] },
  { file: `${WEB}misuse.mjs`, name: /新しい版/, areas: ['配信'] },
  { file: `${WEB}misuse.mjs`, name: /このタブで書く/, areas: ['保存'] },
  { file: `${WEB}misuse.mjs`, name: /読み込み中/, areas: ['本棚'] },
  { file: `${WEB}misuse.mjs`, name: /開き直した直後は、カーソルが最後に書いた所/, areas: ['入力', '保存', '組版'] },
  { file: `${WEB}misuse.mjs`, name: /「表示」/, areas: ['見た目', '入力'] },
  { file: `${WEB}misuse.mjs`, areas: ['入力'] },
  { file: `${WEB}random.mjs`, areas: ['入力', '送り', '組版'] },

  // ---- crates/web/check/check.mjs は、いろいろな領域が混ざるので、名前で分ける
  // 名前を次の行や式で書いたもの（静的には名前が空）。Mac と Windows の Ctrl を押しながらのクリックだけ（実行時の名前は、下の「Ctrl を押しながら」に合う）
  { file: `${WEB}check.mjs`, name: /^$/, areas: ['入力'] },
  { file: `${WEB}check.mjs`, name: /^スマホ・縦書きで書く：|^スマホ・.*で書く：/, areas: ['入力', '送り', '組版'] },
  { file: `${WEB}check.mjs`, name: /^20万字・スマホ縦書きで書く|^20万字：打鍵とスクロール|^20万字・改行なし/, areas: ['送り', '組版'] },
  { file: `${WEB}check.mjs`, name: /^20万字・.*スクロールバー|^20万字・スマホ・縦書き：中ほど/, areas: ['送り'] },
  { file: `${WEB}check.mjs`, name: /^20万字・.*キーボード/, areas: ['入力'] },
  { file: `${WEB}check.mjs`, name: /^\?(viewport|times) を付ける/, areas: ['記録'] },
  { file: `${WEB}check.mjs`, name: /編集を(渡|移|頼)|移せなかったと|2つ目のタブ|読むだけのタブ|このタブで書く/, areas: ['保存', '入力'] },
  { file: `${WEB}check.mjs`, name: /保存|容量|壊れていたら|内部のエラー|開き直す」で続け|端末に保存できない/, areas: ['保存'] },
  { file: `${WEB}check.mjs`, name: /アドレスの \?work=|本棚に写る|本棚は、書けるように/, areas: ['本棚'] },
  { file: `${WEB}check.mjs`, name: /^設定が|^はじめの明るさ/, areas: ['見た目'] },
  { file: `${WEB}check.mjs`, name: /拡大率|ぶら下がり|はじめは縦書き|書き方が残|縦書きで書くと決めて|今までどおり縦書き/, areas: ['組版'] },
  { file: `${WEB}check.mjs`, name: /スクロールバー|何もしていないときに描かない/, areas: ['送り'] },
  {
    file: `${WEB}check.mjs`,
    name: /変換|矢印|貼り付け|クリップボード|文字・改行|でたらめな入力|ドラッグで選|2回押す|コピー|右クリック|メニュー|Ctrl を押しながら|置き換え|ルビ|傍点|飾り|題名|キーボード|blur|offsetTop|押して書く所|長押し|入力欄|下の方を押して/,
    areas: ['入力'],
  },
  // 上のどれにも合わない check.mjs の試験は、領域を決めない（どの領域でも回る）
]

/**
 * 変えたファイルから決める領域。上から見て、最初に合ったものを使う。`areas` が `'tests'` のものは、
 * その試験ファイルの試験が入る領域（`TESTS` から数える）。どれにも合わないファイルは、全部の領域を回す。
 */
export const SOURCES = [
  // 画面の試験のファイルは、`TESTS` に載っていればその試験の領域。名前を1行に並べると、試験を足す PR どうしで毎回ぶつかる
  { path: { test: (file) => file.startsWith(WEB) && !/\/(check|random)\.mjs$/.test(file) && TESTS.some((test) => test.file === file) }, areas: 'tests' },
  // 試験の道具・組み立て・でたらめな操作・check.mjs（領域が混ざる）は、決められない
  { path: /^crates\/web\/check\//, areas: null },
  { path: /^crates\/platform-web\/check\//, areas: ['保存'] },
  { path: /^crates\/platform-web\//, areas: ['保存', '本棚'] },
  { path: /^crates\/editor-view\//, areas: ['入力', '送り', '組版', '見た目'] },
  { path: /^crates\/fonts\//, areas: ['フォント', '組版', '配信'] },
  { path: /^assets\/fonts\//, areas: ['フォント', '組版'] },
  { path: /^deploy\//, areas: ['配信', 'フォント'] },
  { path: /^crates\/web\/src\/(shelf_view|shelf_cover|shelf_ops|address)\.rs$/, areas: ['本棚'] },
  { path: /^crates\/web\/src\/((settings|typefaces)\.rs|settings_window(\/[^/]+)?\.rs)$/, areas: ['設定', '見た目'] },
  { path: /^crates\/web\/src\/(export|import)_window\.rs$/, areas: ['本棚', '目次'] },
  { path: /^crates\/web\/src\/looks\.rs$/, areas: ['見た目'] },
  { path: /^crates\/ui\/src\/(settings|saved|brightness)\.rs$/, areas: ['設定', '見た目'] },
  { path: /^crates\/(web\/src\/(side|spots)|app\/src\/toc)\.rs$/, areas: ['目次'] },
  { path: /^crates\/web\/src\/rescue\.rs$/, areas: ['保存'] },
  { path: /^crates\/web\/www\/(record|times|viewport)\.js$/, areas: ['記録'] },
  { path: /^crates\/web\/www\/rescue\.js$/, areas: ['保存'] },
  { path: /^crates\/web\/www\/boot\.js$/, areas: ['配信', '設定'] },
  { path: /^crates\/ui\/src\/(shelf|book|cover|grid)\.rs$/, areas: ['本棚', '見た目'] },
  { path: /^crates\/ui\/src\/(look|swatch)\.rs$/, areas: ['見た目'] },
  // 上のどれにも合わない（tategaki・model・sync・app・crypto・ui の共通部分・web の共通部分・Cargo・workflow など）は全部
]

/** 領域の指定（CHECK_AREAS など）を、領域の集まりにする。空・`all`・無いなら `null`（全部）。知らない領域は止める。 */
export const parseAreas = (text) => {
  const names = (text ?? '').split(/\s+/).filter(Boolean)
  if (!names.length || names.includes('all')) return null
  const unknown = names.filter((name) => !AREAS.includes(name))
  if (unknown.length) throw new Error(`知らない領域：${unknown.join('、')}（${AREAS.join('、')}）`)
  return new Set(names)
}

/** 試験の領域。`areas` が `null` なら、領域が決まっていない。 */
export const classify = (file, name) => {
  const through = THROUGH.some((part) => name.includes(part))
  const rule = TESTS.find((rule) => rule.file === file && (!rule.name || rule.name.test(name)))
  return { through, areas: rule?.areas ?? null }
}

/** この試験を、指定した領域（`null` は全部）で回すか。通しの試験と、領域の無い試験は、いつも回す。 */
export const wanted = (file, name, areas) => {
  if (!areas) return true
  const found = classify(file, name)
  return found.through || !found.areas || found.areas.some((area) => areas.has(area))
}

/** 試験を呼んだファイルを、呼び出しの経路から知る。`crates/<crate>/check/<file>.mjs` の形。 */
export const callerFile = () => {
  const limit = Error.stackTraceLimit
  Error.stackTraceLimit = 50
  const frames = [...new Error().stack.matchAll(/crates\/[^/\s()]+\/check\/[^/\s():]+\.mjs/g)].map(([found]) => found)
  Error.stackTraceLimit = limit
  // 試験を呼ぶ道具（check.mjs の check と browser.mjs）を飛ばして、いちばん近い試験のファイルを取る
  return frames.find((file) => !/\/(check|browser)\.mjs$/.test(file)) ?? frames.find((file) => file.endsWith('/check.mjs'))
}

/** suite.mjs から。この試験を、いまの CHECK_AREAS で回すか。呼んだファイルが分からなければ回す。 */
export const selected = (name, areas = parseAreas(process.env.CHECK_AREAS)) => {
  if (!areas) return true
  const file = callerFile()
  return file ? wanted(file, name, areas) : true
}

// ---- 静的に数える（scripts/changed.mjs、試験の確かめ）。ブラウザは動かさず、ソースから試験の名前を拾う

const CALL = /^\s*await (?:check|checkSpeed|chromium)\(/

/** 呼び出しのあとの文字列（'…'・"…"・`…`）を取る。`${…}` は `〼` にする。次の行に書いてあるときは空。 */
const literal = (rest) => {
  const quote = rest[0]
  if (!['"', "'", '`'].includes(quote)) return ''
  let out = ''
  for (let i = 1; i < rest.length; i++) {
    if (rest[i] === '\\') out += rest[++i] ?? ''
    else if (rest[i] === quote) return out
    else if (quote === '`' && rest[i] === '$' && rest[i + 1] === '{') {
      for (let depth = 0; i < rest.length; i++) {
        if (rest[i] === '{') depth++
        if (rest[i] === '}' && --depth === 0) break
      }
      out += '〼'
    } else out += rest[i]
  }
  return out
}

/** ソースから拾った試験。`name` は、`${…}` を `〼` にしたもの（次の行に名前があるものは空）。 */
export const listTests = (crate, root = '.') => {
  const dir = `${root}/crates/${crate}/check`
  return readdirSync(dir)
    .filter((file) => file.endsWith('.mjs'))
    .flatMap((base) => {
      const file = `crates/${crate}/check/${base}`
      return readFileSync(`${dir}/${base}`, 'utf8')
        .split('\n')
        .flatMap((line, index) => (CALL.test(line) ? [{ file, line: index + 1, name: literal(line.slice(line.indexOf('(') + 1).trimStart()) }] : []))
    })
}

/** 変えたファイルが決める領域。`null` は決められない（全部）。`tests` は listTests の結果の全部。 */
export const areasOfFile = (file, tests) => {
  const rule = SOURCES.find(({ path }) => path.test(file))
  if (!rule || rule.areas === null) return null
  if (rule.areas !== 'tests') return rule.areas
  const found = tests.filter((test) => test.file === file).map(({ file, name }) => classify(file, name).areas)
  // 領域の決まらない試験があれば、そのファイルの試験は、どの領域でも回る。変えたファイルの領域も決められない
  return found.length && found.every(Boolean) ? [...new Set(found.flat())] : null
}

/**
 * 変えたファイルの一覧から、回す領域を決める。`null` は全部。
 * `files` は、ブラウザの試験に関わるものだけ（文書などは、呼ぶ側が除く）。
 */
export const decideAreas = (files, tests) => {
  const found = files.map((file) => areasOfFile(file, tests))
  return found.some((areas) => areas === null) ? null : new Set(found.flat())
}

/** 領域（`null` は全部）で回る試験。 */
export const selectedTests = (tests, areas) => tests.filter(({ file, name }) => wanted(file, name, areas))

/** Safari などの PR の領域。`areas` が `null`（全部）のときは、PR でも全部にはせず、決めた3領域。`full` なら全部。 */
export const otherEnvAreas = (areas, full) => {
  if (full) return null
  return new Set(PR_OTHER_ENVS.filter((area) => !areas || areas.has(area)))
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const tests = ['web', 'platform-web'].flatMap((crate) => listTests(crate))
  const asked = process.argv.slice(2)
  if (asked.length) {
    for (const test of selectedTests(tests, parseAreas(asked.join(' ')))) console.log(`${test.file}:${test.line}　${test.name}`)
  } else {
    const total = tests.length
    console.log(`試験 ${total}件（ソースの check( の行。繰り返しで増えるものは1と数える）`)
    for (const area of AREAS) console.log(`${area.padEnd(5, '　')}${selectedTests(tests, new Set([area])).length}件（通しと領域の無いものを含む）`)
    const none = tests.filter(({ file, name }) => !classify(file, name).areas && !classify(file, name).through)
    console.log(`領域の無い試験 ${none.length}件（どの領域でも回る）`)
    for (const test of none) console.log(`　${test.file}:${test.line}　${test.name}`)
  }
}

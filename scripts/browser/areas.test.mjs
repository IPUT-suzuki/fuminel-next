// 画面の試験の領域（areas.mjs）と、変えたファイルから回すものを決める changed.mjs の確かめ。使い方：node --test scripts/browser/areas.test.mjs
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import {
  AREAS,
  classify,
  decideAreas,
  listTests,
  otherEnvAreas,
  parseAreas,
  PR_OTHER_ENVS,
  selectedTests,
  SOURCES,
  TESTS,
  THROUGH,
  wanted,
} from './areas.mjs'

const root = fileURLToPath(new URL('../..', import.meta.url))
const suite = fileURLToPath(new URL('./suite.mjs', import.meta.url))
const tests = ['web', 'platform-web'].flatMap((crate) => listTests(crate, root))

test('表に書いた領域は、どれも決めた領域の名前', () => {
  for (const { areas } of TESTS) for (const area of areas) assert.ok(AREAS.includes(area), area)
  for (const { areas } of SOURCES) if (Array.isArray(areas)) for (const area of areas) assert.ok(AREAS.includes(area), area)
  for (const area of PR_OTHER_ENVS) assert.ok(AREAS.includes(area), area)
})

test('通しの試験は、どれも試験の名前に見つかる。通しが少なくなったら気づく', () => {
  for (const part of THROUGH) assert.ok(tests.some(({ name }) => name.includes(part)), `見つからない：${part}`)
  assert.ok(THROUGH.length >= 5)
})

test('どの領域にも、領域に入る試験がある（印が空振りしていない）', () => {
  for (const area of AREAS) {
    const own = tests.filter(({ file, name }) => classify(file, name).areas?.includes(area))
    assert.ok(own.length > 0, `${area} に入る試験が無い`)
  }
})

test('領域の無い試験は、check.mjs の外には無い（表から漏れたら落ちる）', () => {
  const none = tests.filter(({ file, name }) => !classify(file, name).areas && !classify(file, name).through)
  const outside = none.filter(({ file }) => !file.endsWith('/check.mjs'))
  assert.deepEqual(outside.map(({ file, line }) => `${file}:${line}`), [])
})

test('領域の指定：空と all は全部、知らない領域は止める', () => {
  assert.equal(parseAreas(''), null)
  assert.equal(parseAreas(undefined), null)
  assert.equal(parseAreas('all'), null)
  assert.deepEqual([...parseAreas('入力 保存')], ['入力', '保存'])
  assert.throws(() => parseAreas('入力 みため'), /知らない領域/)
})

test('領域を絞っても、通しの試験と領域の無い試験は回り、ほかの領域の試験は回らない', () => {
  const look = new Set(['見た目'])
  assert.ok(selectedTests(tests, look).length > 0)
  assert.ok(selectedTests(tests, look).length < tests.length / 4)
  const through = tests.filter(({ file, name }) => classify(file, name).through)
  for (const one of through) assert.ok(wanted(one.file, one.name, look), one.name)
  const free = tests.filter(({ file, name }) => !classify(file, name).areas)
  for (const one of free) assert.ok(wanted(one.file, one.name, look), one.name)
  // 保存の試験（platform-web）は、見た目だけの PR では回らない
  assert.ok(!wanted('crates/platform-web/check/check.mjs', '壊れたファイルは、上書きせずに知らせる', look))
  assert.ok(!wanted('crates/web/check/shelf.mjs', '本棚：パソコン：何か', look))
  assert.ok(wanted('crates/web/check/looks.mjs', '見た目の部品：何か', look))
  assert.equal(wanted('crates/web/check/shelf.mjs', '本棚：何か', null), true)
})

test('変えたファイルから領域が決まる。決められないファイルが1つでもあれば、全部', () => {
  const of = (...files) => decideAreas(files, tests)
  assert.deepEqual([...of('crates/web/src/looks.rs')], ['見た目'])
  assert.deepEqual([...of('crates/web/src/looks.rs', 'crates/web/src/shelf_view.rs')], ['見た目', '本棚'])
  assert.deepEqual([...of('crates/web/check/shelf.mjs')], ['本棚'])
  assert.deepEqual([...of('crates/platform-web/src/store.rs')].sort(), ['保存', '本棚'])
  assert.equal(of('crates/web/src/looks.rs', 'crates/web/src/desk.rs'), null)
  for (const file of ['crates/tategaki/src/layout.rs', 'crates/model/src/op.rs', 'crates/web/check/check.mjs', 'crates/web/check/browser.mjs', 'Cargo.lock', '.github/workflows/check.yml', 'scripts/changed.mjs', 'scripts/browser/suite.mjs', 'crates/web/src/lib.rs', '知らない/場所.txt'])
    assert.equal(of(file), null, file)
})

test('Safari などは、PR では入力・保存・組版のうち、変えた領域だけ。全部の回は全部', () => {
  assert.deepEqual([...otherEnvAreas(new Set(['見た目', '本棚']), false)], [])
  assert.deepEqual([...otherEnvAreas(new Set(['入力', '本棚']), false)], ['入力'])
  assert.deepEqual([...otherEnvAreas(null, false)].sort(), [...PR_OTHER_ENVS].sort())
  assert.equal(otherEnvAreas(new Set(['見た目']), true), null)
})

/** 変えたファイルの一覧を与えて changed.mjs を動かす（git を差し替えて、一覧を返させる）。 */
const changed = (files) => {
  const bin = mkdtempSync(join(tmpdir(), 'changed-'))
  writeFileSync(join(bin, 'git'), `#!/bin/sh\nif [ "$1" = diff ]; then printf '%s' "$FAKE_FILES" | tr '\\n' '\\0'; else exec /usr/bin/git "$@"; fi\n`, { mode: 0o755 })
  const out = execFileSync(process.execPath, [join(root, 'scripts/changed.mjs'), 'a', 'b'], {
    cwd: root,
    env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, FAKE_FILES: files.join('\n') },
    encoding: 'utf8',
  })
  return Object.fromEntries(out.trim().split('\n').map((line) => [line.slice(0, line.indexOf('=')), line.slice(line.indexOf('=') + 1)]))
}

test('changed.mjs：見た目だけを変えると、見た目の領域だけ。ほかの環境は回さない', () => {
  const out = changed(['crates/web/src/looks.rs'])
  assert.equal(out.areas, '見た目')
  assert.equal(out.browser, 'web')
  assert.equal(out.other_areas, '')
})

test('changed.mjs：決められないファイルを変えると、全部の領域', () => {
  const out = changed(['crates/web/src/looks.rs', 'crates/web/src/desk.rs'])
  assert.equal(out.areas, 'all')
  assert.equal(out.other_areas, '入力 組版 保存')
})

test('changed.mjs：文書だけなら、画面の試験は回さない', () => {
  assert.equal(changed(['docs/design.md']).browser, '')
})

test('changed.mjs：保存の領域だけなら、platform-web の試験を回す', () => {
  const out = changed(['crates/platform-web/check/check.mjs'])
  assert.equal(out.browser, 'platform-web')
  assert.equal(out.areas, '保存')
  assert.equal(out.other_areas, '保存')
})

test('changed.mjs：台数は、回る試験の数に合わせる（全部より少ない）', () => {
  const few = JSON.parse(changed(['crates/web/src/looks.rs']).shards).length
  const all = JSON.parse(changed(['crates/web/src/desk.rs']).shards).length
  assert.ok(few < all, `${few} ${all}`)
})

/** 偽の crates/web/check を作り、`check` が試験を呼んだファイルを領域に使い、絞るのを見る。 */
test('suite.mjs：CHECK_AREAS に合わない試験は動かさず、通しと領域の無い試験は動かす', () => {
  const dir = mkdtempSync(join(tmpdir(), 'areas-'))
  mkdirSync(join(dir, 'crates/web/check'), { recursive: true })
  const at = (file, text) => writeFileSync(join(dir, 'crates/web/check', file), text)
  // check.mjs は、道具の check を包んで、各ファイルから呼ばせる（本物と同じ形）
  at('check.mjs', `import * as suite from ${JSON.stringify(suite)}
import { checkShelf } from './shelf.mjs'
import { checkLooks } from './looks.mjs'
const check = (name, run) => suite.check(name, async () => run(), {})
await check('文字・改行・削除・切り取り・貼り付け・元に戻す・やり直す', async () => 'ok')
await check('check.mjs の領域の無い試験', async () => 'ok')
await check('矢印は書く向きに合わせて動く', async () => 'ok')
await checkShelf({ check })
await checkLooks({ check })
suite.finish()
`)
  at('shelf.mjs', `export const checkShelf = async ({ check }) => {\n  await check('本棚：何か', async () => 'ok')\n}\n`)
  at('looks.mjs', `export const checkLooks = async ({ check }) => {\n  await check('見た目の部品：何か', async () => 'ok')\n}\n`)
  const run = (areas) =>
    execFileSync(process.execPath, [join(dir, 'crates/web/check/check.mjs')], {
      env: { ...process.env, CHECK_AREAS: areas, CHECK_ENV: '', GITHUB_STEP_SUMMARY: '' },
      encoding: 'utf8',
    })
  const names = (out) => [...out.matchAll(/^成功　(.+?)（/gm)].map(([, name]) => name)
  assert.deepEqual(names(run('見た目')), ['文字・改行・削除・切り取り・貼り付け・元に戻す・やり直す', 'check.mjs の領域の無い試験', '見た目の部品：何か'])
  assert.deepEqual(names(run('本棚 入力')), ['文字・改行・削除・切り取り・貼り付け・元に戻す・やり直す', 'check.mjs の領域の無い試験', '矢印は書く向きに合わせて動く', '本棚：何か'])
  assert.equal(names(run('')).length, 5)
  assert.equal(names(run('all')).length, 5)
})

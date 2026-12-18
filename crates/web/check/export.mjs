// 書き出しの窓（#425）。check.mjs から呼ぶ。
//
// 本文の形と、表せないものの数は Rust の試験（`crates/app/tests/text.rs`）が決めている。ここでは、窓で形と範囲を選んで
// 「ファイルに残す」「コピー」を押すと、選んだ形の本文になることを、パソコン（縦書き）1通りと、スマホの指1通りで確かめる
// （書き方で変わらないので。`.claude/rules/tests.md`）。スマホは、指（touch）だけで押す。
// 押す所は、画面が `probe` の `exportSpots`（`export:save`・`export:style:<形>`…）と `spots`（`side:export`・`bar:toc`）で教える。
// 試験の名前は、どれも「書き出し：」で始める（`node check.mjs 書き出し：`）。
import assert from 'node:assert/strict'
import { Screen } from './browser.mjs'
import { direction, hand, ONCE, tapShelf } from './misuse.mjs'

/** 吾輩は猫である。（ルビと傍点）、読みに「》」が入るルビ（どの形でも書けない）、「》」で終わる傍点（カクヨムの形だけ書けない）。 */
const PARAGRAPHS = [
  ['吾輩は猫である。', [{ from: 0, to: 2, ruby: 'わがはい' }, { from: 3, to: 4 }]],
  ['猫', [{ from: 0, to: 1, ruby: 'ね》こ' }]],
  ['猫》', [{ from: 0, to: 2 }]],
]
/** 形ごとの、書き出した本文の行（空行は除く）と、表せないものの数。 */
const FORMS = {
  kakuyomu: { lines: ['｜吾輩《わがはい》は《《猫》》である。', '猫', '猫》'], dropped: 2 },
  aozora: {
    lines: ['｜吾輩《わがはい》は［＃傍点］猫［＃傍点終わり］である。', '猫', '［＃傍点］猫※［＃終わり二重山括弧、1-1-53］［＃傍点終わり］'],
    dropped: 1,
  },
  plain: { lines: ['吾輩は猫である。', '猫', '猫》'], dropped: 0 },
}
const OTHER = { kind: 'episode', title: '章の外の話', chars: 5 }

/** ダウンロードを、ページの中で受け取る（ブラウザの保存の窓は出さない）。 */
const catchDownloads = (screen) =>
  screen.page.evaluate(() => {
    const blobs = []
    const create = URL.createObjectURL.bind(URL)
    URL.createObjectURL = (blob) => {
      blobs.push(blob)
      return create(blob)
    }
    window.saved = []
    HTMLAnchorElement.prototype.click = function () {
      if (this.download) window.saved.push({ name: this.download, blob: blobs.at(-1) })
    }
  })
const downloads = (screen) =>
  screen.page.evaluate(() => Promise.all(window.saved.map(async (file) => ({ name: file.name, text: await file.blob.text() }))))
const lines = (text) => text.split('\n').filter(Boolean)

export const checkExport = async ({ check, server }) => {
  const url = () => server.url
  for (const env of ONCE) {
    const options = env.phone ? env.options : { viewport: { width: 1000, height: 640 } }
    const kind = env.phone ? 'スマホ' : 'パソコン'
    const at = (screen) => hand(screen, env)
    const open = (context) => Screen.open(context, url(), `${direction(env)};localStorage.setItem('fuminel-look', 'margin')`)
    const press = async (screen, key) => {
      const now = await screen.until((now) => now.exportSpots?.[key])
      await at(screen).tap(now.exportSpots[key].x, now.exportSpots[key].y)
    }
    const inWork = (screen) => screen.until((now) => now.place === 'work' && now.mode === 'Writable' && now.status !== undefined)
    /** 作品を開き、本文（3つの段落）と、ほかの話を足す。 */
    const written = async (context, { other = true } = {}) => {
      const screen = await open(context)
      await inWork(screen)
      for (const [text, marks] of PARAGRAPHS) {
        assert.equal(await screen.page.evaluate(([text, marks]) => window.fuminel.seed_marked(text, marks), [text, marks]), true, '段落を足せない')
      }
      if (other) assert.equal(await screen.page.evaluate((tree) => window.fuminel.seed_tree(tree), [OTHER]), true, '話を足せない')
      await screen.until((now) => now.saved)
      return screen
    }
    /** 作品の中の「書き出す」から窓を開く。スマホは、「目次」の面を開いてから。 */
    const openFromWork = async (screen) => {
      let now = await screen.probe()
      if (now.side !== 'toc') {
        const spot = env.phone ? now.spots['bar:toc'] : { x: now.railTocX, y: now.railTocY }
        await at(screen).tap(spot.x, spot.y)
      }
      now = await screen.until((now) => now.side === 'toc' && now.spots?.['side:export'])
      await at(screen).tap(now.spots['side:export'].x, now.spots['side:export'].y)
      return screen.until((now) => now.exportOpen && now.exportLoad === 'ready' && now.exportSpots?.['export:save'])
    }
    const choose = async (screen, group, value) => {
      await press(screen, `export:${group}:${value}`)
      return screen.until((now) => now[group === 'range' ? 'exportRange' : 'exportStyle'] === value && !now.exportStatus)
    }
    const save = async (screen) => {
      const before = (await downloads(screen)).length
      await press(screen, 'export:save')
      await screen.until((now) => now.exportStatus?.includes('ファイルに残しました'))
      const files = await downloads(screen)
      assert.equal(files.length, before + 1, '押した回数だけ、ファイルができる')
      return files.at(-1)
    }
    const copied = async (screen) => {
      await press(screen, 'export:copy')
      await screen.until((now) => now.exportStatus === 'コピーしました。')
      return screen.page.evaluate(() => navigator.clipboard.readText())
    }

    await check(`書き出し：${kind}：作品の中で窓を開き、形を選んで「ファイルに残す」と、選んだ形の本文になる`, async ({ context }) => {
      const screen = await written(context)
      await openFromWork(screen)
      await catchDownloads(screen)
      for (const [style, form] of Object.entries(FORMS)) {
        await choose(screen, 'style', style)
        const file = await save(screen)
        // 作品の全部：先の3つの段落と、足した話（題名と本文）
        assert.deepEqual(lines(file.text).slice(0, 3), form.lines, `${style} の本文`)
        assert.ok(lines(file.text).includes('章の外の話'), '足した話の題名が出ない')
        assert.ok(lines(file.text).includes('あああああ'), '足した話の本文が出ない')
        assert.equal(file.name, '無題.txt')
        // 知らせの数は、画面の部品が数えた数。Rust の試験の数と同じ
        const shown = await screen.probe()
        assert.equal(shown.exportDropped, form.dropped, `${style} の表せないものの数`)
        if (form.dropped) assert.ok(shown.exportNotice?.includes(`${form.dropped}か所`), `知らせが出ない：${shown.exportNotice}`)
        else assert.equal(shown.exportNotice, null, '表せないものが無いのに知らせた')
      }
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`書き出し：${kind}：範囲を「今の話」にすると、その話だけを書き出す`, async ({ context }) => {
      const screen = await written(context)
      await openFromWork(screen)
      await catchDownloads(screen)
      await choose(screen, 'range', 'episode')
      const file = await save(screen)
      assert.deepEqual(lines(file.text), FORMS.kakuyomu.lines)
      // 作品の全部に戻すと、足した話も出る
      await choose(screen, 'range', 'all')
      assert.ok(lines((await save(screen)).text).includes('章の外の話'))
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`書き出し：${kind}：「コピー」で、選んだ形の本文がクリップボードに入る`, async ({ context }) => {
      const screen = await written(context, { other: false })
      await openFromWork(screen)
      await choose(screen, 'style', 'aozora')
      assert.deepEqual(lines(await copied(screen)), FORMS.aozora.lines)
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`書き出し：${kind}：本棚の作品の「…」から窓を開き、作品の全部を書き出せる`, async ({ context }) => {
      const screen = await written(context)
      const { name } = await screen.probe()
      await tapShelf(screen, env)
      await screen.until((now) => now.place === 'shelf' && now.usable && now.spots?.[`more:${name}`])
      let now = await screen.probe()
      await at(screen).tap(now.spots[`more:${name}`].x, now.spots[`more:${name}`].y)
      now = await screen.until((now) => now.menu === name && now.spots['ops:export'])
      await at(screen).tap(now.spots['ops:export'].x, now.spots['ops:export'].y)
      await screen.until((now) => now.exportOpen && now.exportLoad === 'ready' && now.exportSpots?.['export:save'])
      await catchDownloads(screen)
      const file = await save(screen)
      assert.deepEqual(lines(file.text).slice(0, 3), FORMS.kakuyomu.lines)
      assert.ok(lines(file.text).includes('章の外の話'))
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`書き出し：${kind}：本文が無い作品は、押せず、まだ無いと知らせる`, async ({ context }) => {
      const screen = await open(context)
      await inWork(screen)
      await openFromWork(screen)
      const now = await screen.probe()
      assert.equal(now.exportDropped, 0)
      assert.equal(now.exportEmpty, true, '空の作品なのに、押せる')
      await catchDownloads(screen)
      await at(screen).tap(now.exportSpots['export:save'].x, now.exportSpots['export:save'].y)
      assert.equal((await downloads(screen)).length, 0, '空のファイルができた')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`書き出し：${kind}：「閉じる」で閉じ、開き直すと範囲は作品の全部に戻る`, async ({ context }) => {
      const screen = await written(context)
      await openFromWork(screen)
      await choose(screen, 'range', 'episode')
      await press(screen, 'export:close')
      await screen.until((now) => !now.exportOpen)
      await openFromWork(screen)
      assert.equal((await screen.probe()).exportRange, 'all')
      assert.deepEqual(screen.errors, [])
    }, options)

    if (!env.phone) {
      await check(`書き出し：${kind}：Esc と、窓の外を押すことでも閉じる`, async ({ context }) => {
        const screen = await written(context)
        await openFromWork(screen)
        await screen.press('Escape')
        await screen.until((now) => !now.exportOpen)
        await openFromWork(screen)
        await screen.page.waitForTimeout(500) // 残す：開いた直後の押しは、外を押したことにしない（0.4秒）
        await screen.page.mouse.click(990, 630) // 幕（カードの外）
        await screen.until((now) => !now.exportOpen)
        assert.deepEqual(screen.errors, [])
      }, options)
    }
  }
}

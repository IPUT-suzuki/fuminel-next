// 作品の中の目次の面（#373）。check.mjs から呼ぶ。
//
// 目次はいつも横書きの一覧で、書き方では変わらない。本文に触れる操作（場面の切り替え）だけ4通りで動かし、
// ほかは、パソコン1通り＋スマホの指1通りにする（`.claude/rules/tests.md`）。
// スマホは、指（touch）と、キーボードからの文字（commit・compose）だけで動かす。press と mouse は準備にだけ使う。
// 押す所は、画面が `probe` の `toc`（見えている行）と `spots`（`bar:toc`・`side:close`・`side:shelf`）で教える。
// 試験の名前は、どれも「目次：」で始める（`node check.mjs 目次：`）。
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { Screen } from './browser.mjs'
import { BLANK, direction, ENVS, hand, ONCE, tapShelf, touching } from './misuse.mjs'

const A = 'あ'
/** 章（話が1つ、場面が2つ）と、章の外の話。作品を開くと、題名の無い話（場面1つ）が先頭に出る。 */
export const TREE = [
  {
    kind: 'chapter',
    title: '序章',
    children: [
      {
        kind: 'episode',
        title: '朝の話',
        children: [
          { kind: 'scene', title: '', chars: 12 },
          { kind: 'scene', title: '夕', chars: 30 },
        ],
      },
    ],
  },
  { kind: 'episode', title: '章の外の話', chars: 5 },
]
/** つかんで動かす試験の木。章 2つ、話 3つ、場面 6つ。作品を開くと、題名の無い話が先頭に出る。 */
const SPLIT = [
  {
    kind: 'chapter',
    title: '序章',
    children: [
      {
        kind: 'episode',
        title: '朝の話',
        children: [
          { kind: 'scene', title: '朝1', chars: 12 },
          { kind: 'scene', title: '朝2', chars: 30 },
        ],
      },
      {
        kind: 'episode',
        title: '昼の話',
        children: [
          { kind: 'scene', title: '昼1', chars: 8 },
          { kind: 'scene', title: '昼2', chars: 9 },
        ],
      },
    ],
  },
  {
    kind: 'chapter',
    title: '終章',
    children: [
      {
        kind: 'episode',
        title: '夜の話',
        children: [
          { kind: 'scene', title: '夜1', chars: 5 },
          { kind: 'scene', title: '夜2', chars: 6 },
        ],
      },
    ],
  },
]
const SPLIT_LABELS = ['無題の話', '序章', '朝の話', '朝1', '朝2', '昼の話', '昼1', '昼2', '終章', '夜の話', '夜1', '夜2']
const LABELS = ['無題の話', '序章', '朝の話', '場面 1', '夕', '章に入っていない話', '章の外の話']

/** 10章 × 10話 × 10場面 = 1,000場面。 */
const thousand = () =>
  Array.from({ length: 10 }, (_, c) => ({
    kind: 'chapter',
    title: `第${c + 1}章`,
    children: Array.from({ length: 10 }, (_, e) => ({
      kind: 'episode',
      title: `第${c + 1}章の${e + 1}話`,
      children: Array.from({ length: 10 }, (_, s) => ({ kind: 'scene', title: `場面${c}-${e}-${s}`, chars: 40 + s })),
    })),
  }))

export const checkToc = async ({ check, checkSpeed, fast, server }) => {
  const url = () => server.url
  const checkAll = check
  for (const env of ENVS) {
    const once = ONCE.includes(env)
    // 書き方で変わらない操作は、パソコン・縦書きとスマホ・縦書きの2通りだけ
    const check = (...args) => (once ? checkAll(...args) : undefined)
    const options = env.options ?? { viewport: { width: 900, height: 640 } }
    const at = (screen) => hand(screen, env)
    const open = (context) => Screen.open(context, url(), `${direction(env)};localStorage.setItem('fuminel-side', 'open')`)
    const inWork = (screen) => screen.until((now) => now.place === 'work' && now.mode === 'Writable' && now.status !== undefined)
    const write = (screen, text) => (env.phone ? screen.commit(text) : screen.page.keyboard.type(text))
    const seed = async (screen, tree = TREE) => {
      assert.equal(await screen.page.evaluate((tree) => window.fuminel.seed_tree(tree), tree), true, '木を足せない')
      // 面が開いていれば、足した行が出るまで待つ（閉じていれば、開いたときに作る）
      return screen.until((now) => now.side !== 'toc' || now.tocLines > 1)
    }
    /** 目次を開いて、見えている行を返す。パソコンは、はじめから開いている。 */
    const show = async (screen) => {
      let now = await screen.probe()
      if (now.side !== 'toc') {
        const spot = env.phone ? now.spots['bar:toc'] : { x: now.railTocX, y: now.railTocY }
        await at(screen).tap(spot.x, spot.y)
      }
      now = await screen.until((now) => now.side === 'toc' && now.toc.length > 0)
      return now
    }
    const rowOf = (now, label) => now.toc.find((row) => row.label === label)
    /** 目次の行を押して、その場面に移るのを待つ。移ったあとの本文を返す。 */
    const pick = async (screen, label) => {
      await show(screen)
      const now = await screen.until((now) => rowOf(now, label)?.x !== undefined)
      const row = rowOf(now, label)
      await at(screen).tap(row.x, row.y)
      await screen.until((now) => now.scene === label)
      return screen.text()
    }
    const first = async (screen, text) => {
      await inWork(screen)
      await write(screen, text)
      assert.equal(await screen.text(), text)
      await screen.saved()
    }

    // 目次の見え方は、書き方で変わらない
    if (env.vertical && !env.phone) {
      await checkAll(`目次：${env.name}：開くと目次が出て、今の場面に印がある`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen)
        const now = await screen.until((now) => now.side === 'toc' && now.toc.length === LABELS.length)
        assert.deepEqual(now.toc.map((row) => row.label), LABELS)
        assert.deepEqual(now.toc.map((row) => row.kind), ['scene', 'chapter', 'episode', 'scene', 'scene', 'outside', 'scene'])
        assert.deepEqual(now.toc.map((row) => row.count), [0, null, null, 12, 30, null, 5], '字数が合わない')
        assert.deepEqual(now.toc.filter((row) => row.current).map((row) => row.label), ['無題の話'], '今の場面の印が1つではない')
        assert.equal(now.scene, '無題の話')
        assert.ok(now.railW > 0 && now.railTocX !== undefined, '左の帯に「目次」が無い')
        assert.deepEqual(screen.errors, [])
      }, options)

      await checkAll(`目次：${env.name}：帯の「目次」で面を開け閉めすると、本文の先頭の字が残る`, async ({ context }) => {
        const screen = await open(context)
        await first(screen, Array.from({ length: 120 }, (_, i) => `${i + 1}行目の文。`).join('\n'))
        await screen.press('Control+Home')
        const before = await screen.probe()
        assert.equal(before.side, 'toc')
        const toggle = async (side) => {
          const now = await screen.probe()
          await at(screen).tap(now.railTocX, now.railTocY)
          return screen.until((now) => now.side === side)
        }
        await toggle(null)
        const closed = await screen.until((now) => now.position === before.position)
        assert.equal(closed.side, null)
        const opened = await toggle('toc')
        assert.equal(opened.position, before.position, '開け閉めで本文の先頭が動いた')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    if (env.phone && env.vertical) {
      await checkAll(`目次：${env.name}：上の帯の「目次」で全面に開き、「閉じる」で閉じる`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen)
        const closed = await screen.probe()
        assert.equal(closed.side, null, 'スマホは閉じた状態から始まる')
        assert.equal(closed.railTocX, undefined, 'スマホに左の帯は無い')
        const now = await show(screen)
        assert.deepEqual(now.toc.map((row) => row.label), LABELS)
        assert.ok(now.spots['side:shelf'] && now.spots['side:close'], '面の上に「本棚へ」「閉じる」が無い')
        await at(screen).tap(now.spots['side:close'].x, now.spots['side:close'].y)
        const after = await screen.until((now) => now.side === null)
        assert.equal(after.spots['side:close'], undefined)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    // 場面を移る：本文に触れるので4通り
    await checkAll(`目次：${env.name}：場面を押すと${env.phone ? '面が閉じて' : ''}本文が替わり、戻ると前の位置に出る`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめの文')
      await seed(screen)
      await screen.press('Control+Home')
      assert.equal(await pick(screen, '夕'), A.repeat(30), '押した場面の本文に替わっていない')
      if (env.phone) assert.equal((await screen.probe()).side, null, 'スマホは移ったら面が閉じる')
      assert.equal(await pick(screen, '無題の話'), 'ひとつめの文')
      // カーソルは、離れたときの先頭に戻っている
      const back = await screen.probe()
      assert.deepEqual([back.start, back.end], [0, 0], 'カーソルが離れたときの位置に戻っていない')
      // 元に戻すは、場面を移ると使えない
      assert.equal((await pick(screen, '夕')), A.repeat(30))
      assert.equal((await screen.probe()).canUndo, false, '場面を移ったあとも「元に戻す」が押せる')
      assert.deepEqual(screen.errors, [])
    }, options)

    if (env.vertical) {
      await checkAll(`目次：${env.name}：変換の途中で場面を移ると、字は前の場面に残る`, async ({ context }) => {
        const screen = await open(context)
        await first(screen, 'ひとつめ')
        await seed(screen)
        await screen.compose('へんかん')
        assert.equal(await pick(screen, '夕'), A.repeat(30), '変換の字が次の場面に混ざった')
        assert.equal(await pick(screen, '無題の話'), 'ひとつめへんかん', '変換の字が前の場面に入っていない')
        assert.deepEqual(screen.errors, [])
      }, options)

      await checkAll(`目次：${env.name}：行の連打で、本文の単語が選ばれない`, async ({ context }) => {
        const screen = await open(context)
        await first(screen, 'ひとつめ')
        await seed(screen)
        const now = await show(screen)
        const row = rowOf(now, '夕')
        await at(screen).mash([row.x, row.y], 3)
        await screen.until((now) => now.scene === '夕')
        await screen.quiet(300)
        const after = await screen.probe()
        assert.equal(after.start, after.end, `本文の文字が選ばれた ${after.start}-${after.end}`)
        assert.equal(await screen.text(), A.repeat(30))
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    /** 足す印（`toc:add-…`）を押す。面は開いておく。 */
    const add = async (screen, name) => {
      const now = await screen.until((now) => now.side === 'toc' && now.spots?.[`toc:add-${name}`])
      const spot = now.spots[`toc:add-${name}`]
      await at(screen).tap(spot.x, spot.y)
    }

    await check(`目次：${env.name}：「＋話」「＋場面」「＋章」で足した場面が開く${env.phone ? '、面は開いたまま' : ''}`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめ')
      await show(screen)
      // 今の場面は、題名の無い話の場面1つ。「＋場面」で、その話の中に2つ目ができる
      await add(screen, 'scene')
      let now = await screen.until((now) => now.scene === '場面 2')
      assert.equal(await screen.text(), '', '足した場面に、前の場面の本文が残っている')
      assert.deepEqual([now.tocLines, now.toast], [3, '場面を足しました'])
      // 「＋話」は話の後ろ、「＋章」は作品の最後。どちらも、足した場面に移る
      await add(screen, 'episode')
      now = await screen.until((now) => now.tocLines === 4)
      assert.deepEqual([now.scene, now.toast], ['無題の話', '話を足しました'])
      await add(screen, 'chapter')
      now = await screen.until((now) => now.tocLines === 6)
      assert.deepEqual([now.scene, now.toast], ['無題の話', '章を足しました'])
      // 章と、その中の話の2行が最後に増え、今の行の印は1つだけ
      assert.deepEqual(now.toc.slice(-2).map((row) => row.kind), ['chapter', 'scene'])
      assert.equal(now.toc.filter((row) => row.current).length, 1, '今の行の印が1つではない')
      assert.equal(now.toc.at(-1).current, true, '足した場面が今の行になっていない')
      assert.equal(now.side, 'toc', env.phone ? 'スマホで面が閉じた' : '面が閉じた')
      // 元の場面の本文は残っている
      assert.equal(await pick(screen, '場面 1'), 'ひとつめ')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`目次：${env.name}：「＋話」の連打で、押した数だけ増える`, async ({ context }) => {
      const screen = await open(context)
      await inWork(screen)
      const now = await show(screen)
      const spot = await screen.until((now) => now.spots?.['toc:add-episode'])
      assert.equal(now.tocLines, 1)
      await at(screen).mash([spot.spots['toc:add-episode'].x, spot.spots['toc:add-episode'].y], 5)
      const after = await screen.until((now) => now.tocLines === 6)
      await screen.quiet(300)
      const last = await screen.probe()
      assert.equal(last.tocLines, 6, '押した数と増えた数が違う')
      assert.equal(last.toc.filter((row) => row.current).length, 1)
      assert.equal(last.toc.at(-1).current, true, '最後に足した場面が開いていない')
      assert.equal(after.side, 'toc')
      assert.deepEqual(screen.errors, [])
    }, options)

    /** 行の「…」を押して、行の操作の窓が出るのを待つ。 */
    const openRowMenu = async (screen, label) => {
      let now = await screen.until((now) => rowOf(now, label)?.index !== undefined)
      const at_ = rowOf(now, label).index
      now = await screen.until((now) => now.spots?.[`row:${at_}:more`])
      await at(screen).tap(now.spots[`row:${at_}:more`].x, now.spots[`row:${at_}:more`].y)
      return screen.until((now) => now.rowMenu === label && now.spots['menu:rename'])
    }
    const tapSpot = async (screen, key) => {
      const now = await screen.until((now) => now.spots?.[key])
      await at(screen).tap(now.spots[key].x, now.spots[key].y)
    }
    const retitle = async (screen, text) => {
      await screen.page.keyboard.press('Control+A') // 準備：前の題名を選ぶ
      if (env.phone) await screen.commit(text)
      else await screen.page.keyboard.type(text)
    }

    await check(`目次：${env.name}：行の「…」で題名を変えると、目次の名前が替わる`, async ({ context }) => {
      const screen = await open(context)
      await inWork(screen)
      await seed(screen)
      await show(screen)
      // どの行にも「…」がある。章の見出しにも付く（章の外の見出しには付かない）
      let now = await screen.until((now) => now.toc.length === LABELS.length)
      for (const row of now.toc.filter((row) => row.kind !== 'outside')) {
        assert.ok(now.spots[`row:${row.index}:more`], `「${row.label}」に「…」が無い`)
      }
      assert.ok(now.spots[`row:${rowOf(now, '序章').index}:more`].h >= (env.phone ? 28 : 30) - 0.5, '「…」が小さい')
      // 「…」を押しても、場面は移らない
      await openRowMenu(screen, '夕')
      now = await screen.probe()
      assert.equal(now.scene, '無題の話', '「…」で場面が移った')
      await tapSpot(screen, 'menu:rename')
      await screen.until((now) => now.rowRename && now.spots['rename:ok'])
      await retitle(screen, '夕べの庭')
      await tapSpot(screen, 'rename:ok')
      now = await screen.until((now) => rowOf(now, '夕べの庭') && !now.rowRename && !now.rowMenu)
      assert.equal(rowOf(now, '夕'), undefined, '前の名前が残っている')
      assert.equal(now.toc.length, LABELS.length)
      // 章の見出しも変えられる
      await openRowMenu(screen, '序章')
      await tapSpot(screen, 'menu:rename')
      await screen.until((now) => now.rowRename && now.spots['rename:ok'])
      await retitle(screen, '終わりの章')
      await tapSpot(screen, 'rename:ok')
      await screen.until((now) => rowOf(now, '終わりの章'))
      // 閉じても変わらない（Esc。スマホは「閉じる」）
      await openRowMenu(screen, '終わりの章')
      await tapSpot(screen, 'menu:rename')
      await screen.until((now) => now.rowRename && now.spots['rename:ok'])
      await retitle(screen, '捨てる題名')
      if (env.phone) await tapSpot(screen, 'rename-close')
      else await screen.page.keyboard.press('Escape')
      now = await screen.until((now) => !now.rowRename && !now.rowMenu)
      assert.ok(rowOf(now, '終わりの章'), '閉じたのに題名が変わった')
      assert.equal(rowOf(now, '捨てる題名'), undefined)
      assert.deepEqual(screen.errors, [])
    }, options)

    if (!env.phone) {
      await check(`目次：${env.name}：行の右クリックで、行の操作が出る`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen)
        await show(screen)
        const now = await screen.until((now) => rowOf(now, '朝の話')?.x !== undefined)
        const row = rowOf(now, '朝の話')
        await screen.page.mouse.click(row.x, row.y, { button: 'right' })
        const menu = await screen.until((now) => now.rowMenu === '朝の話' && now.spots['menu:rename'])
        assert.equal(menu.scene, '無題の話', '右クリックで場面が移った')
        await screen.page.keyboard.press('Escape')
        await screen.until((now) => !now.rowMenu)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    await check(`目次：${env.name}：ロックした場面は${env.phone ? '、キーボードから' : ''}打っても変わらず、外すと打てる`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめ')
      await show(screen)
      await openRowMenu(screen, '無題の話')
      await tapSpot(screen, 'menu:lock')
      let now = await screen.until((now) => now.mode === 'ReadOnly' && rowOf(now, '無題の話')?.locked === true)
      assert.match(now.notice, /ロックしています/, '知らせが出ていない')
      assert.equal(now.status, '読むだけ')
      // 打っても本文は変わらない
      await write(screen, 'ふたつめ')
      await screen.quiet(300)
      assert.equal(await screen.text(), 'ひとつめ', 'ロックした場面が書き換わった')
      // 外すと、元のモードに戻って打てる
      await openRowMenu(screen, '無題の話')
      await tapSpot(screen, 'menu:lock')
      now = await screen.until((now) => now.mode === 'Writable' && rowOf(now, '無題の話')?.locked === false)
      assert.ok(!now.notice, '知らせが残っている')
      if (!env.phone) await screen.press('Control+End')
      await write(screen, 'ふたつめ')
      await screen.until(async () => (await screen.text()).includes('ふたつめ'))
      assert.deepEqual(screen.errors, [])
    }, options)

    if (!env.phone) {
      await check(`目次：${env.name}：章のロックで、下の場面の全部に鍵が付く`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen)
        await show(screen)
        await openRowMenu(screen, '序章')
        await tapSpot(screen, 'menu:lock')
        const now = await screen.until((now) => rowOf(now, '序章')?.locked === true)
        const locked = now.toc.filter((row) => row.locked).map((row) => row.label)
        assert.deepEqual(locked, ['序章', '朝の話', '場面 1', '夕'], '章の下の全部に鍵が付いていない')
        assert.equal(now.mode, 'Writable', '今の場面はロックしていないのに書けない')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    const labelsOf = (now) => now.toc.map((row) => row.label)

    await check(`目次：${env.name}：「上へ」「下へ」で並びが替わり、本文はそのまま`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめ')
      await seed(screen)
      await show(screen)
      await screen.until((now) => now.toc.length === LABELS.length)
      await openRowMenu(screen, '章の外の話')
      await tapSpot(screen, 'menu:up')
      let now = await screen.until((now) => !now.rowMenu && labelsOf(now)[1] === '章の外の話')
      assert.deepEqual(labelsOf(now), ['無題の話', '章の外の話', '序章', '朝の話', '場面 1', '夕'])
      assert.equal(now.scene, '無題の話', '今の場面が替わった')
      assert.equal(await screen.text(), 'ひとつめ', '本文が替わった')
      assert.ok(!now.toast, '上へで知らせが出た')
      await openRowMenu(screen, '章の外の話')
      await tapSpot(screen, 'menu:down')
      now = await screen.until((now) => !now.rowMenu && labelsOf(now).length === LABELS.length)
      assert.deepEqual(labelsOf(now), LABELS)
      assert.equal(now.scene, '無題の話')
      assert.equal(await screen.text(), 'ひとつめ')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`目次：${env.name}：「別の章へ」は、行き先が1つなら窓を挟まずすぐ動く`, async ({ context }) => {
      const screen = await open(context)
      await inWork(screen)
      await seed(screen)
      await show(screen)
      await screen.until((now) => now.toc.length === LABELS.length)
      await openRowMenu(screen, '章の外の話')
      await tapSpot(screen, 'menu:to-chapter')
      const now = await screen.until((now) => !now.rowTargets && !now.rowMenu && labelsOf(now).length === 6 && now.toast)
      assert.deepEqual(labelsOf(now), ['無題の話', '序章', '朝の話', '場面 1', '夕', '章の外の話'])
      assert.equal(now.toast, '「章の外の話」を「序章」へ動かしました。')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`目次：${env.name}：「別の章へ」は、行き先が2つ以上なら窓で選ぶ`, async ({ context }) => {
      const screen = await open(context)
      await inWork(screen)
      await seed(screen, SPLIT)
      await show(screen)
      await screen.until((now) => now.toc.length === SPLIT_LABELS.length)
      await openRowMenu(screen, '昼の話')
      await tapSpot(screen, 'menu:to-chapter')
      const asking = await screen.until((now) => now.rowTargets && now.spots['target:0'] && now.spots['target:1'])
      assert.equal(asking.spots['target:2'], undefined, '行き先が3つ出ている')
      assert.deepEqual(labelsOf(asking), SPLIT_LABELS, '窓を出しただけで並びが替わった')
      await tapSpot(screen, 'target:0')
      const now = await screen.until((now) => !now.rowTargets && !now.rowMenu && labelsOf(now).join() !== SPLIT_LABELS.join())
      assert.ok(now.toast, '動かした知らせが出ていない')
      assert.deepEqual(screen.errors, [])
    }, options)

    if (!env.phone) {
      await check(`目次：${env.name}：先頭の行の「上へ」は押せない`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen)
        await show(screen)
        await screen.until((now) => now.toc.length === LABELS.length)
        await openRowMenu(screen, '無題の話')
        await tapSpot(screen, 'menu:up')
        await screen.quiet(300)
        const now = await screen.probe()
        assert.equal(now.rowMenu, '無題の話', '押せないはずの「上へ」で窓が閉じた')
        assert.deepEqual(labelsOf(now), LABELS)
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`目次：${env.name}：「別の話へ」で、場面1つの話に入れると2つに分かれる`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen)
        await show(screen)
        await screen.until((now) => now.toc.length === LABELS.length)
        await openRowMenu(screen, '夕')
        await tapSpot(screen, 'menu:to-episode')
        // 行き先：章に入っていない話の見出し、無題の話、章の外の話
        await screen.until((now) => now.rowTargets && now.spots['target:2'])
        await tapSpot(screen, 'target:2')
        const now = await screen.until((now) => !now.rowTargets && labelsOf(now).includes('場面 1') && now.toc.some((row) => row.kind === 'episode'))
        assert.deepEqual(labelsOf(now), ['無題の話', '序章', '朝の話', '章に入っていない話', '章の外の話', '場面 1', '夕'])
        assert.deepEqual(now.toc.map((row) => row.kind), ['scene', 'chapter', 'scene', 'outside', 'episode', 'scene', 'scene'])
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    await check(`目次：${env.name}：開き直すと、最後に書いた場面と位置から始まる`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめ')
      await seed(screen)
      await pick(screen, '夕')
      // スマホは、面を閉じても本文にキーボードを出さない。本文を押して（余白を押すと終わりに置かれる）書く
      if (env.phone) await at(screen).tap(...BLANK)
      await screen.press('Control+End')
      await write(screen, '追記')
      const written = await screen.probe()
      await screen.saved()
      await screen.quiet(1500)
      await screen.saved()
      await screen.page.reload()
      await screen.ready()
      const now = await screen.until((now) => now.head !== undefined && now.scene !== undefined)
      assert.equal(now.scene, '夕', '最後に書いた場面から始まっていない')
      assert.equal(await screen.text(), `${A.repeat(30)}追記`)
      assert.equal(now.head, written.head, '最後に書いた位置に無い')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`目次：${env.name}：1,000場面で目次を開いて端まで送っても固まらない`, async ({ context }) => {
      const screen = await open(context)
      await inWork(screen)
      await seed(screen, thousand())
      const now = await show(screen)
      assert.ok(now.tocLines >= 1000, `行が足りない ${now.tocLines}`)
      assert.ok(now.toc.length < 60, `見えていない行まで作っている ${now.toc.length}`)
      // 端まで送る。最後の行が見えるまで、送り続ける
      const last = '場面9-9-9'
      for (let i = 0; i < 400 && !(await screen.probe()).toc.some((row) => row.label === last); i++) {
        const here = await screen.probe()
        const middle = here.toc[Math.floor(here.toc.length / 2)]
        if (env.phone) await at(screen).slide([middle.x, middle.y + 160], [middle.x, middle.y - 160])
        else {
          await screen.page.mouse.move(middle.x, middle.y)
          await screen.page.mouse.wheel(0, 4000)
        }
      }
      const end = await screen.until((now) => now.toc.some((row) => row.label === last))
      assert.ok(end.toc.length < 60)
      assert.deepEqual(screen.errors, [])
    }, options)

    // --- つかんで動かす（#468、設計は #220 の子の案 D）。目次は書き方で変わらないので、マウスと指の2通り ---

    /** `label` の行を、右端の「…」を避けた所でつかむ。つかんだら、`move`・`drop`・`cancel`（パソコンの Esc）で続ける。 */
    const grab = async (screen, label) => {
      const now = await show(screen)
      const found = await screen.until((now) => rowOf(now, label)?.x !== undefined)
      const row = rowOf(found ?? now, label)
      let [x, y] = [row.x - 40, row.y]
      const touch = touching(screen)
      if (env.phone) {
        await touch('touchStart', [x, y])
        await wait(650) // 残す：長押し（gpui は 0.5秒）を超えるまで、動かさずに押している長さが入力
      } else {
        await screen.page.mouse.move(x, y)
        await screen.page.mouse.down()
        // 6px 以上動かすと、つかんだことになる
        await screen.page.mouse.move(x, y + 10, { steps: 3 })
        y += 10
      }
      const held = {
        move: async (tx, ty) => {
          const steps = 6
          for (let i = 1; i <= steps; i++) {
            const point = [x + ((tx - x) * i) / steps, y + ((ty - y) * i) / steps]
            if (env.phone) await touch('touchMove', point)
            else await screen.page.mouse.move(...point)
          }
          ;[x, y] = [tx, ty]
        },
        drop: async () => {
          if (env.phone) await touch('touchEnd')
          else await screen.page.mouse.up()
        },
      }
      return held
    }
    /** 上の行と下の行の間の高さ。 */
    const between = (now, upper, lower) => (rowOf(now, upper).y + rowOf(now, lower).y) / 2
    const kinds = (now) => now.toc.map((row) => row.kind)

    await check(`目次：${env.name}：場面を${env.phone ? '長押し' : 'マウス'}でつかんで、別の話の場面の間に置くと、並びが替わり、今の場面と本文は替わらない`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめ')
      await seed(screen, SPLIT)
      await show(screen)
      const held = await grab(screen, '朝1')
      const now = await screen.until((now) => rowOf(now, '昼1')?.y !== undefined && rowOf(now, '昼2')?.y !== undefined)
      await held.move(rowOf(now, '昼1').x - 40, between(now, '昼1', '昼2'))
      // 置ける所に線が出る。線は 昼2 の手前、場面の字下げ
      const hovering = await screen.until((now) => now.drag?.label === '朝1' && now.drag.line === rowOf(now, '昼2').index)
      assert.equal(hovering.drag.depth, 1, '場面の字下げで線を出す')
      assert.equal(hovering.scene, '無題の話', 'つかんでいる間に場面が移った')
      await held.drop()
      const dropped = await screen.until((now) => now.drag === null && now.toc.map((row) => row.label).join() === ['無題の話', '序章', '朝の話', '朝2', '昼の話', '昼1', '朝1', '昼2', '終章', '夜の話', '夜1', '夜2'].join())
      assert.equal(dropped.scene, '無題の話', '動かしたら今の場面が替わった')
      assert.equal(await screen.text(), 'ひとつめ', '本文が替わった')
      assert.equal(rowOf(dropped, '朝1').count, 12, '字数が動いていない')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`目次：${env.name}：話を${env.phone ? '長押し' : ''}つかんで、別の章の先頭に置く`, async ({ context }) => {
      const screen = await open(context)
      await inWork(screen)
      await seed(screen, SPLIT)
      await show(screen)
      const held = await grab(screen, '朝の話')
      const now = await screen.until((now) => rowOf(now, '終章')?.y !== undefined && rowOf(now, '夜の話')?.y !== undefined)
      await held.move(rowOf(now, '終章').x - 40, between(now, '終章', '夜の話'))
      const hovering = await screen.until((now) => now.drag?.label === '朝の話' && now.drag.line === rowOf(now, '夜の話').index)
      assert.equal(hovering.drag.depth, 0)
      await held.drop()
      const dropped = await screen.until((now) => now.drag === null && rowOf(now, '終章')?.index < rowOf(now, '朝の話')?.index)
      assert.deepEqual(dropped.toc.map((row) => row.label), ['無題の話', '序章', '昼の話', '昼1', '昼2', '終章', '朝の話', '朝1', '朝2', '夜の話', '夜1', '夜2'])
      assert.deepEqual(screen.errors, [])
    }, options)

    if (!env.phone) {
      await check(`目次：${env.name}：章をつかんで、別の章の下に置く`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen, SPLIT)
        await show(screen)
        const held = await grab(screen, '序章')
        const now = await screen.until((now) => rowOf(now, '夜1')?.y !== undefined && rowOf(now, '夜2')?.y !== undefined)
        // 終章の中（夜1 と 夜2 の間）に落としても、終章の塊の下に置き、線もそこに出る
        await held.move(rowOf(now, '夜1').x - 40, between(now, '夜1', '夜2'))
        const hovering = await screen.until((now) => now.drag?.label === '序章' && now.drag.line !== null)
        assert.equal(hovering.drag.line, hovering.tocLines, '章の塊の下（いちばん下）に線が出ていない')
        assert.equal(hovering.drag.depth, 0)
        await held.drop()
        const dropped = await screen.until((now) => now.drag === null && rowOf(now, '終章')?.index < rowOf(now, '序章')?.index)
        assert.deepEqual(dropped.toc.map((row) => row.label), ['無題の話', '終章', '夜の話', '夜1', '夜2', '序章', '朝の話', '朝1', '朝2', '昼の話', '昼1', '昼2'])
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`目次：${env.name}：置けない所で離すと、並びは変わらない`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen, SPLIT)
        await show(screen)
        const held = await grab(screen, '朝1')
        const now = await screen.until((now) => rowOf(now, '序章')?.y !== undefined && rowOf(now, '朝の話')?.y !== undefined)
        // 場面を、章の見出しのすぐ下には置けない。線を出さず、離しても動かない
        await held.move(rowOf(now, '序章').x - 40, between(now, '序章', '朝の話'))
        const hovering = await screen.until((now) => now.drag?.label === '朝1')
        assert.equal(hovering.drag.line, null, '置けない所に線が出ている')
        await held.drop()
        const dropped = await screen.until((now) => now.drag === null)
        assert.deepEqual(dropped.toc.map((row) => row.label), SPLIT_LABELS)
        assert.equal(dropped.scene, '無題の話')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`目次：${env.name}：つかんだまま Esc で、元のまま`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen, SPLIT)
        await show(screen)
        const held = await grab(screen, '朝1')
        const now = await screen.until((now) => rowOf(now, '昼1')?.y !== undefined && rowOf(now, '昼2')?.y !== undefined)
        await held.move(rowOf(now, '昼1').x - 40, between(now, '昼1', '昼2'))
        await screen.until((now) => now.drag?.line !== null && now.drag?.line !== undefined)
        await screen.page.keyboard.press('Escape')
        await screen.until((now) => now.drag === null)
        // Esc のあとにマウスを離しても、動かさず、場面も移らない
        await held.drop()
        await screen.quiet(300)
        const after = await screen.probe()
        assert.deepEqual(after.toc.map((row) => row.label), SPLIT_LABELS)
        assert.equal(after.scene, '無題の話', 'Esc のあとの離しで場面が移った')
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`目次：${env.name}：押して動かさずに離すと場面を移り、少し（6px 未満）動いても、並びは変わらない`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen, SPLIT)
        const now = await show(screen)
        const row = rowOf(now, '朝2')
        await screen.page.mouse.move(row.x - 40, row.y)
        await screen.page.mouse.down()
        await screen.page.mouse.move(row.x - 40, row.y + 4)
        await screen.page.mouse.up()
        const moved = await screen.until((now) => now.scene === '朝2')
        assert.equal(moved.drag, null)
        assert.deepEqual(moved.toc.map((row) => row.label), SPLIT_LABELS)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    if (env.phone) {
      await check(`目次：${env.name}：すぐになぞると目次が送られ、つかまない`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen, thousand())
        const before = await show(screen)
        const labels = new Map(before.toc.map((row) => [row.index, row.label]))
        const middle = before.toc[Math.floor(before.toc.length / 2)]
        // 長押しの前に動く指は、つかまずに送る
        for (let i = 0; i < 3; i++) await at(screen).slide([middle.x - 40, middle.y + 160], [middle.x - 40, middle.y - 160])
        const after = await screen.until((now) => Math.min(...now.toc.map((row) => row.index)) > Math.min(...before.toc.map((row) => row.index)))
        assert.equal(after.drag, null, 'なぞっただけでつかんだ')
        assert.equal(after.scene, '無題の話', 'なぞっただけで場面が移った')
        for (const row of after.toc) {
          if (labels.has(row.index)) assert.equal(labels.get(row.index), row.label, `行 ${row.index} の名前が替わった（並びが変わった）`)
        }
        assert.equal(after.tocLines, before.tocLines)
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    // 打った字を、指のキーボードを出したまま同じ間に保存させるのは難しいので、パソコンだけで見る
    if (!env.phone) {
      await check(`目次：${env.name}：打った直後につかむと、つかんでいる間に保存が済んでも、つかんだまま続く`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen, SPLIT)
        await show(screen)
        // 字数が替わる保存が、つかんでいる間に済む（本文の変更で木の節が作り直される）
        await write(screen, 'あ')
        const held = await grab(screen, '朝1')
        const now = await screen.until((now) => rowOf(now, '昼1')?.y !== undefined && rowOf(now, '昼2')?.y !== undefined)
        await held.move(rowOf(now, '昼1').x - 40, between(now, '昼1', '昼2'))
        await screen.until((now) => now.drag?.line !== null && now.drag?.line !== undefined)
        await screen.saved()
        const after = await screen.probe()
        assert.equal(after.drag?.label, '朝1', '保存が済んで、つかんだ行が離れた')
        await held.drop()
        const dropped = await screen.until((now) => now.drag === null && labelsOf(now).indexOf('朝1') > labelsOf(now).indexOf('昼1'))
        assert.equal(dropped.scene, '無題の話')
        assert.deepEqual(screen.errors, [])
      }, options)

    }

    await check(`目次：${env.name}：つかんだまま下端に寄せると送られ、見えていなかった所に置ける`, async ({ context }) => {
      const screen = await open(context)
      await inWork(screen)
      await seed(screen, thousand())
      const opened = await show(screen)
      // 最初から見えていた行の、いちばん下
      const seen = Math.max(...opened.toc.map((row) => row.index))
      const held = await grab(screen, '場面0-0-0')
      const list = (await screen.until((now) => now.spots?.['toc:list'])).spots['toc:list']
      const bottom = list.y + list.h / 2
      const x = list.x - 40
      await held.move(x, bottom - 6)
      // 端に着いている間、目次が自動で送られ、見えていなかった行が出る
      const far = await screen.until((now) => now.drag?.label === '場面0-0-0' && now.toc.some((row) => row.index > seen + 12))
      assert.equal(far.scene, '無題の話')
      // 端から離すと送りが止まる。止まってから、見える場面の間に動かして置く
      await held.move(x, list.y)
      await screen.quiet(300)
      const still = await screen.probe()
      assert.ok(still.toc.some((row) => row.index > seen + 12), '端から離したら、見えていた所が消えた')
      const pair = still.toc
        .map((row, i) => [row, still.toc[i + 1]])
        .find(([a, b]) => b && a.kind === 'scene' && b.kind === 'scene' && b.index === a.index + 1 && a.label.slice(0, -1) === b.label.slice(0, -1) && a.index > seen)
      assert.ok(pair, `置く先の隣り合う場面が見えない ${JSON.stringify(still.toc.map((row) => row.label))}`)
      const [upper, lower] = pair
      await held.move(x, (upper.y + lower.y) / 2)
      await screen.until((now) => now.drag?.line === lower.index)
      await held.drop()
      const dropped = await screen.until((now) => now.drag === null && rowOf(now, '場面0-0-0') !== undefined && rowOf(now, upper.label) !== undefined)
      const order = dropped.toc.map((row) => row.label)
      const at0 = order.indexOf('場面0-0-0')
      assert.deepEqual(order.slice(at0 - 1, at0 + 2), [upper.label, '場面0-0-0', lower.label], '見えていなかった所に置けていない')
      assert.equal(dropped.tocLines, still.tocLines, '行の数が替わった')
      assert.deepEqual(screen.errors, [])
    }, options)

    // --- 上の帯の名前（設計は #220 の子の案 F） ---

    await check(`目次：${env.name}：場面を移ると、帯の名前が替わる${env.phone ? '' : '。場面2つ以上の話は、話の名前が添わる'}`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめ')
      await seed(screen, SPLIT)
      let now = await screen.probe()
      assert.deepEqual([now.barName, now.barLead], ['無題の話', null])
      await pick(screen, '朝2')
      now = await screen.until((now) => now.barName === '朝2')
      assert.equal(now.barLead, env.phone ? null : '朝の話')
      await pick(screen, '無題の話')
      now = await screen.until((now) => now.barName === '無題の話')
      assert.equal(now.barLead, null, '場面が1つで題名の無い話は、話の名前だけ')
      assert.equal(now.title, '', '帯の名前を替えても作品の題名は替わらない')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`目次：${env.name}：帯で場面の名前を直すと、目次も替わり、作品の題名は残る`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめ')
      await seed(screen, SPLIT)
      await pick(screen, '朝2')
      const bar = await screen.until((now) => now.barName === '朝2' && now.titleW > 0)
      // 目次の面が開いていると帯の名前は右へ寄るので、決まった座標ではなく、描いた位置を押す
      await at(screen).tap(bar.titleX + 20, bar.titleY + bar.titleH / 2)
      const editing = await screen.until((now) => now.titleField !== undefined && now.titleField !== null)
      assert.equal(editing.titleField, '朝2', '欄に、今の場面の名前が入っていない')
      await retitle(screen, '朝の二')
      // 欄の外を押して確かめる。目次を開いたパソコンでは、BLANK が「＋章」に当たるので、本文の側の空きを押す
      await at(screen).tap(...(env.phone ? BLANK : [700, 560]))
      await screen.until((now) => now.titleField === null || now.titleField === undefined)
      const now = await show(screen)
      assert.ok(rowOf(now, '朝の二'), '目次の行の名前が替わっていない')
      assert.equal(rowOf(now, '朝2'), undefined, '前の名前が残っている')
      assert.equal(now.barName, '朝の二')
      assert.equal(now.title, '', '作品の題名が替わった')
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`目次：${env.name}：帯の欄を開いたまま${env.phone ? '「目次」から' : ''}場面を移ると、名前は前の場面に入る`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめ')
      await seed(screen, SPLIT)
      await pick(screen, '朝2')
      const bar = await screen.until((now) => now.barName === '朝2' && now.titleW > 0)
      await at(screen).tap(bar.titleX + 20, bar.titleY + bar.titleH / 2)
      await screen.until((now) => now.titleField === '朝2')
      await retitle(screen, '朝の二')
      // 欄を開いたまま、目次の行を押す。スマホは、上の帯の「目次」から面を開く
      await pick(screen, '昼1')
      const now = await screen.until((now) => now.barName === '昼1')
      assert.equal(now.titleField ?? null, null, '欄が開いたまま')
      const shown = await show(screen)
      assert.ok(rowOf(shown, '朝の二'), '直した名前が前の場面に入っていない')
      assert.equal(rowOf(shown, '昼1').current, true)
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`目次：${env.name}：作品の操作で題名を変えると、見出しと本棚が替わる`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめ')
      await show(screen)
      await tapSpot(screen, 'side:more')
      await screen.until((now) => now.workMenu && now.spots['menu:work-rename'])
      await tapSpot(screen, 'menu:work-rename')
      await screen.until((now) => now.workRename && now.spots['rename:ok'])
      await retitle(screen, '灯台守の娘')
      await tapSpot(screen, 'rename:ok')
      const now = await screen.until((now) => now.title === '灯台守の娘' && now.sideTitle === '灯台守の娘' && !now.workRename)
      assert.equal(now.barName, '無題の話', '作品の題名を変えても、帯の名前は場面の名前のまま')
      await tapShelf(screen, env)
      const shelf = await screen.until((now) => now.place === 'shelf' && now.rows?.[0]?.title === '灯台守の娘')
      assert.equal(shelf.rows.length, 1)
      assert.deepEqual(screen.errors, [])
    }, options)

    if (!env.phone) {
      await check(`目次：${env.name}：作品の題名を直している途中で隠れても、題名が残る`, async ({ context }) => {
        const screen = await open(context)
        await first(screen, 'ひとつめ')
        await show(screen)
        await tapSpot(screen, 'side:more')
        await screen.until((now) => now.workMenu && now.spots['menu:work-rename'])
        await tapSpot(screen, 'menu:work-rename')
        await screen.until((now) => now.workRename && now.spots['rename:ok'])
        await retitle(screen, '途中の題名')
        await screen.page.evaluate(() => {
          Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' })
          document.dispatchEvent(new Event('visibilitychange'))
          delete document.visibilityState
        })
        await screen.saved()
        assert.equal((await screen.probe()).title, '途中の題名', '直している途中の題名が入っていない')
        assert.deepEqual(screen.errors, [])
      }, options)

      // --- 行の操作の一覧は、行のそばに出る（#468 の追記） ---

      await check(`目次：${env.name}：行の「…」で出る操作の一覧は、その行のそばに出る`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen, SPLIT)
        await show(screen)
        const target = '昼2'
        const found = await screen.until((now) => rowOf(now, target)?.index !== undefined)
        const index = rowOf(found, target).index
        const more = (await screen.until((now) => now.spots?.[`row:${index}:more`])).spots[`row:${index}:more`]
        await at(screen).tap(more.x, more.y)
        const menu = await screen.until((now) => now.rowMenu === target && now.spots['menu:card'])
        const card = menu.spots['menu:card']
        const box = { left: card.x - card.w / 2, right: card.x + card.w / 2, top: card.y - card.h / 2, bottom: card.y + card.h / 2 }
        // 押した「…」から離れていない（画面の真ん中に出ない）。画面の中に収まる
        const gapX = Math.max(box.left - (more.x + more.w / 2), more.x - more.w / 2 - box.right, 0)
        const gapY = Math.max(box.top - (more.y + more.h / 2), more.y - more.h / 2 - box.bottom, 0)
        assert.ok(gapX <= 24 && gapY <= 24, `一覧が「…」から離れている（横 ${gapX}、縦 ${gapY}）`)
        assert.ok(box.left >= 0 && box.right <= 900 && box.top >= 0 && box.bottom <= 640, '一覧が画面からはみ出している')
        // 一覧の中の項目は、そのまま押せる
        await tapSpot(screen, 'menu:rename')
        await screen.until((now) => now.rowRename && now.spots['rename:ok'])
        assert.deepEqual(screen.errors, [])
      }, options)

      await check(`目次：${env.name}：行の右クリックの一覧は、押した所のそばに出て、画面の端でははみ出さない`, async ({ context }) => {
        const screen = await open(context)
        await inWork(screen)
        await seed(screen, SPLIT)
        await show(screen)
        const now = await screen.until((now) => rowOf(now, '夜2')?.x !== undefined)
        const row = rowOf(now, '夜2')
        await screen.page.mouse.click(row.x, row.y, { button: 'right' })
        const menu = await screen.until((now) => now.rowMenu === '夜2' && now.spots['menu:card'])
        const card = menu.spots['menu:card']
        assert.ok(Math.abs(card.y - row.y) <= card.h / 2 + 48, '一覧が押した行から離れている')
        assert.ok(card.x + card.w / 2 <= 900 && card.y + card.h / 2 <= 640 && card.x - card.w / 2 >= 0 && card.y - card.h / 2 >= 0, '一覧が画面からはみ出している')
        assert.deepEqual(screen.errors, [])
      }, options)
    }

    // --- 場面を行き来しても、前の場面の「元に戻す」を使える（#379）。本文に触れるので4通り ---

    await checkAll(`目次：${env.name}：場面1で打って場面2へ移り、場面1へ戻って「元に戻す」を押すと、打った字だけが戻る`, async ({ context }) => {
      const screen = await open(context)
      await first(screen, 'ひとつめ')
      await write(screen, 'ふたつめ')
      assert.equal(await screen.text(), 'ひとつめふたつめ')
      await seed(screen)
      assert.equal(await pick(screen, '夕'), A.repeat(30))
      assert.equal((await screen.probe()).canUndo, false, '場面2に、場面1の控えが混ざった')
      assert.equal(await pick(screen, '無題の話'), 'ひとつめふたつめ')
      assert.equal((await screen.probe()).canUndo, true, '場面1の控えが残っていない')
      if (env.phone) await at(screen).tap(...env.undo)
      else await screen.press('Control+z')
      await screen.until(async () => (await screen.text()) !== 'ひとつめふたつめ')
      const text = await screen.text()
      assert.ok(text === 'ひとつめ' || text === '', `戻した本文が想定外 ${JSON.stringify(text)}`)
      // 戻したあと、場面2の本文は何も起きていない
      assert.equal(await pick(screen, '夕'), A.repeat(30))
      assert.deepEqual(screen.errors, [])
    }, options)
  }

  // 速さ：1,000場面で、目次を開く・端まで送る1コマ。CI では判定せず、`pnpm run bench`（CHECK_SPEED=1）のときだけ判定する
  await checkSpeed('目次：1,000場面で開く・端まで送る1コマが、16.7ms に収まる', async ({ context }) => {
    // 目次を閉じて始め、木を足してから開く（開く1コマ）。そのあと端まで送る（送る1コマ）
    const screen = await Screen.open(context, url(), `${direction(ENVS[0])};localStorage.setItem('fuminel-side', 'closed')`)
    await screen.until((now) => now.place === 'work' && now.mode === 'Writable')
    await screen.page.evaluate((tree) => window.fuminel.seed_tree(tree), thousand())
    await screen.until((now) => now.side === null && now.railTocX !== undefined)
    // コマの始まりから、この描画の処理が終わるまでを、`count` コマ測る。測り始めてから操作を送る
    const measure = (count) =>
      screen.page.evaluate(
        (count) =>
          new Promise((done) => {
            const works = []
            const tick = (now) => {
              works.push(performance.now() - now)
              if (works.length < count) requestAnimationFrame(tick)
              else done(works)
            }
            requestAnimationFrame(tick)
          }),
        count,
      )
    const report = (name, works) => {
      works.sort((a, b) => a - b)
      const at = (rate) => works[Math.min(works.length - 1, Math.floor(works.length * rate))]
      const note = `目次 ${name} 中央 ${at(0.5).toFixed(1)} / 95% ${at(0.95).toFixed(1)} / 最大 ${at(1).toFixed(1)} ミリ秒`
      console.log(note)
      return { note, high: at(0.95), max: at(1) }
    }
    const now = await screen.probe()
    const opening = measure(30)
    await screen.page.mouse.click(now.railTocX, now.railTocY)
    const open = report('開く1コマ', await opening)
    await screen.until((now) => now.side === 'toc' && now.toc.length > 0)
    await screen.page.mouse.move(120, 300)
    const scrolling = measure(100)
    await Promise.all(Array.from({ length: 400 }, () => screen.page.mouse.wheel(0, 60)))
    const scroll = report('送る1コマ', await scrolling)
    fast(open.max <= 16.7, open.note)
    fast(scroll.high <= 16.7, scroll.note)
    assert.deepEqual(screen.errors, [])
  }, { viewport: { width: 900, height: 640 } })
  await checkTocDrag({ checkSpeed, fast, server })
}

const checkTocDrag = async ({ checkSpeed, fast, server }) => {
  // 速さ：1,000場面で、つかんで端まで自動で送る間の1コマ。CI では判定せず、`pnpm run bench`（CHECK_SPEED=1）のときだけ判定する
  await checkSpeed('目次：1,000場面でつかんで端まで自動で送る1コマが、16.7ms に収まる', async ({ context }) => {
    const screen = await Screen.open(context, server.url, `${direction(ENVS[0])};localStorage.setItem('fuminel-side', 'open')`)
    await screen.until((now) => now.place === 'work' && now.mode === 'Writable')
    await screen.page.evaluate((tree) => window.fuminel.seed_tree(tree), thousand())
    const now = await screen.until((now) => now.side === 'toc' && now.toc.some((row) => row.label === '場面0-0-0') && now.spots?.['toc:list'])
    const row = now.toc.find((row) => row.label === '場面0-0-0')
    const list = now.spots['toc:list']
    await screen.page.mouse.move(row.x - 40, row.y)
    await screen.page.mouse.down()
    await screen.page.mouse.move(row.x - 40, row.y + 10, { steps: 3 })
    await screen.page.mouse.move(list.x - 40, list.y + list.h / 2 - 6, { steps: 6 })
    await screen.until((now) => now.drag?.label === '場面0-0-0')
    const works = await screen.page.evaluate(
      () =>
        new Promise((done) => {
          const works = []
          const tick = (now) => {
            works.push(performance.now() - now)
            if (works.length < 120) requestAnimationFrame(tick)
            else done(works)
          }
          requestAnimationFrame(tick)
        }),
    )
    works.sort((a, b) => a - b)
    const high = works[Math.floor(works.length * 0.95)]
    const note = `目次 つかんで送る1コマ 中央 ${works[Math.floor(works.length / 2)].toFixed(1)} / 95% ${high.toFixed(1)} / 最大 ${works.at(-1).toFixed(1)} ミリ秒`
    console.log(note)
    await screen.page.mouse.up()
    fast(high <= 16.7, note)
    assert.deepEqual(screen.errors, [])
  }, { viewport: { width: 900, height: 640 } })
}

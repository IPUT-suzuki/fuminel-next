// 読み込みの窓（#426）。check.mjs から呼ぶ。
//
// 分け方と字数の数え方は Rust の試験（`crates/app/tests/text.rs`）が決めている。ここでは、窓でファイルを選ぶか貼り付けると、
// 見せた分かれ方と字数のとおりに作品・話・場面ができることを、パソコン（縦書き）1通りと、スマホの指1通りで確かめる
// （書き方で変わらないので。`.claude/rules/tests.md`）。スマホは、指（touch）だけで押す。
// 押す所は、画面が `probe` の `importSpots`（`import:file`・`import:make`…）と `spots`（`import-open`・`side:import`・`bar:toc`）で教える。
// 試験の名前は、どれも「読み込み：」で始める（`node check.mjs 読み込み：`）。
import assert from 'node:assert/strict'
import { Screen } from './browser.mjs'
import { direction, hand, ONCE, tapShelf } from './misuse.mjs'

/** 2つの話（見出し付き）と、2つ目の話の中の場面の境目。ルビが付いた段落を含む。 */
const SOURCE = [
  '第1話　はじまり',
  '',
  '｜吾輩《わがはい》は猫である。',
  '＊',
  '名前はまだ無い。',
  '',
  '第2話　つづき',
  'どこで生れたか。',
  '',
].join('\n')
/** 見せる話の行：題名、場面の数、字数（ルビの読みは数えない）。 */
const EPISODES = [
  { title: '第1話　はじまり', scenes: 2, chars: 16 },
  { title: '第2話　つづき', scenes: 1, chars: 8 },
]
/** 吾輩は猫である。（Shift_JIS） */
const SHIFT_JIS = [140, 225, 148, 121, 130, 205, 148, 76, 130, 197, 130, 160, 130, 233, 129, 66, 10]
/** PNG の頭。NUL を含み、Shift_JIS では読めてしまうことがある。 */
const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52]

/** 100万字を超える：200の話、それぞれ見出しと、160行（31行ごとに場面の境目）。 */
const LINE = '｜吾輩《わがはい》は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。'
const LINE_CHARS = [...LINE.replace(/｜|《.*?》/g, '')].length
const million = () => {
  const parts = []
  for (let episode = 1; episode <= 200; episode++) {
    parts.push(`第${episode}話　題`)
    for (let at = 1; at <= 160; at++) parts.push(at % 31 === 0 ? '＊' : LINE)
  }
  return parts.join('\n')
}
/** 上の字数：1話に「＊」が5行、本文の行が155行。 */
const MILLION_CHARS = 200 * 155 * LINE_CHARS

export const checkImport = async ({ check, server }) => {
  const url = () => server.url
  for (const env of ONCE) {
    const options = env.phone ? env.options : { viewport: { width: 1000, height: 640 } }
    const kind = env.phone ? 'スマホ' : 'パソコン'
    const at = (screen) => hand(screen, env)
    // 広い画面は、作品を開くと目次も開くようにする。スマホは、上の帯の「目次」で開く
    const init = `${direction(env)};localStorage.setItem('fuminel-look', 'margin');localStorage.setItem('fuminel-side', '${env.phone ? 'closed' : 'open'}')`
    const tap = async (screen, spot) => at(screen).tap(spot.x, spot.y)
    const press = async (screen, key) => {
      const now = await screen.until((now) => now.importSpots?.[key])
      await tap(screen, now.importSpots[key])
    }
    const shelf = (context) => Screen.openShelf(context, url(), init)
    const shelfReady = (screen, count) => screen.until((now) => now.place === 'shelf' && now.usable && now.titleFont && now.books.length === count)
    /** 本棚の「読み込む」（0冊のときは「テキストを読み込む」）を押す。 */
    const openFromShelf = async (screen) => {
      const now = await screen.until((now) => now.place === 'shelf' && now.usable && now.spots?.['import-open'])
      await tap(screen, now.spots['import-open'])
      return screen.until((now) => now.importOpen && now.importPhase === 'choose' && now.importSpots?.['import:file'])
    }
    /** 作品を1つ作って本文を足し、本棚に載せる。 */
    const withOneWork = async (context) => {
      const screen = await Screen.open(context, url(), init)
      await screen.until((now) => now.place === 'work' && now.mode === 'Writable' && now.status !== undefined)
      assert.equal(await screen.page.evaluate(() => window.fuminel.seed_marked('先にあった作品', [])), true, '段落を足せない')
      await screen.until((now) => now.saved)
      return screen
    }
    /** 作品の中の目次の上の「読み込む」を押す。スマホは、「目次」の面を開いてから。 */
    const openFromWork = async (screen) => {
      let now = await screen.probe()
      if (now.side !== 'toc') {
        const spot = env.phone ? now.spots['bar:toc'] : { x: now.railTocX, y: now.railTocY }
        await tap(screen, spot)
      }
      now = await screen.until((now) => now.side === 'toc' && now.spots?.['side:import'])
      await tap(screen, now.spots['side:import'])
      return screen.until((now) => now.importOpen && now.importPhase === 'choose' && now.importSpots?.['import:file'])
    }
    /** 「ファイルを選ぶ」を押し、選ぶ窓にファイルを渡す。 */
    const pickFile = async (screen, name, bytes) => {
      const chooser = screen.page.waitForEvent('filechooser')
      await press(screen, 'import:file')
      await (await chooser).setFiles({ name, mimeType: 'text/plain', buffer: Buffer.from(bytes) })
    }
    const pasteText = async (screen, text) => {
      await screen.page.evaluate((text) => navigator.clipboard.writeText(text), text)
      await press(screen, 'import:paste')
    }
    const preview = (screen) => screen.until((now) => now.importPhase === 'preview' && now.importSummary && now.importSpots?.['import:make'])
    /** 作った作品が開き、目次に話と場面が出るまで。スマホは「目次」の面を開く。 */
    const opened = async (screen) => {
      let now = await screen.until((now) => now.place === 'work' && !now.importOpen && now.mode === 'Writable')
      if (env.phone && now.side !== 'toc') {
        now = await screen.until((now) => now.spots?.['bar:toc'])
        await tap(screen, now.spots['bar:toc'])
      }
      return screen.until((now) => now.side === 'toc' && now.toc.length > 0)
    }

    await check(`読み込み：${kind}：本棚（0冊）でファイルを選ぶと、分かれ方と字数を見せ、「作品にする」で見せたとおりの作品ができる`, async ({ context }) => {
      const screen = await shelf(context)
      await shelfReady(screen, 0)
      await openFromShelf(screen)
      await pickFile(screen, '吾輩は猫である.txt', SOURCE)
      const shown = await preview(screen)
      assert.deepEqual(shown.importSummary, { episodes: 2, scenes: 3, chars: 24 })
      assert.deepEqual(shown.importEpisodes, EPISODES)
      assert.equal(shown.importTitle, '吾輩は猫である', '題名は、ファイルの名前から拡張子を除いたもの')
      // 見せた分かれ方どおり：話2つ、場面3つ（1つ目の話に2つ）、字数も同じ
      await press(screen, 'import:make')
      const now = await opened(screen)
      // 話2つ、場面3つ（1つ目の話に2つ）。場面が1つで題名の無い話は、話の題名の1行で出る。字数も同じ
      assert.deepEqual(
        now.toc.map((row) => [row.kind, row.label, row.count]),
        [['episode', '第1話　はじまり', null], ['scene', '場面 1', 8], ['scene', '場面 2', 8], ['scene', '第2話　つづき', 8]],
      )
      // 本棚には、1冊だけ増えている
      await tapShelf(screen, env)
      const books = await shelfReady(screen, 1)
      assert.equal(books.books.length, 1)
      assert.deepEqual(screen.errors, [])
    }, { ...options, needs: ['filechooser'] })

    await check(`読み込み：${kind}：分け方を選び直すと、見せる話・場面・字数が変わる`, async ({ context }) => {
      const screen = await shelf(context)
      await shelfReady(screen, 0)
      await openFromShelf(screen)
      await pickFile(screen, 'a.txt', SOURCE)
      await preview(screen)
      // 話を見出しで分けないと、見出しも本文の1行になる（話1つ、「＊」で場面2つ）
      await press(screen, 'import:episodes:off')
      let now = await screen.until((now) => now.importPhase === 'preview' && now.importOptions.episodes === false && now.importSummary)
      assert.deepEqual(now.importSummary.episodes, 1)
      assert.deepEqual(now.importSummary.scenes, 2)
      // 場面も分けない
      await press(screen, 'import:scenes:off')
      now = await screen.until((now) => now.importPhase === 'preview' && now.importOptions.scenes === false && now.importSummary)
      assert.deepEqual([now.importSummary.episodes, now.importSummary.scenes], [1, 1])
      // 戻すと、最初と同じ
      await press(screen, 'import:episodes:on')
      await press(screen, 'import:scenes:on')
      now = await screen.until((now) => now.importPhase === 'preview' && now.importOptions.episodes && now.importOptions.scenes && now.importSummary?.episodes === 2)
      assert.deepEqual(now.importSummary, { episodes: 2, scenes: 3, chars: 24 })
      assert.deepEqual(screen.errors, [])
    }, { ...options, needs: ['filechooser'] })

    await check(`読み込み：${kind}：Shift_JIS のファイルも読める`, async ({ context }) => {
      const screen = await shelf(context)
      await shelfReady(screen, 0)
      await openFromShelf(screen)
      await pickFile(screen, '猫.txt', SHIFT_JIS)
      const shown = await preview(screen)
      assert.deepEqual(shown.importSummary, { episodes: 1, scenes: 1, chars: 8 })
      assert.deepEqual(screen.errors, [])
    }, { ...options, needs: ['filechooser'] })

    await check(`読み込み：${kind}：読めないファイル（画像など）を選ぶと、何も作らずに知らせる`, async ({ context }) => {
      const screen = await shelf(context)
      await shelfReady(screen, 0)
      await openFromShelf(screen)
      await pickFile(screen, '表紙.png', PNG)
      const now = await screen.until((now) => now.importPhase === 'choose' && now.importNotice)
      assert.ok(now.importNotice.includes('文字として読めません'), `知らせが違う：${now.importNotice}`)
      assert.equal(now.importSummary, undefined, '読めないのに、分け方を見せた')
      // 閉じると、本棚に作品は無いまま
      await press(screen, 'import:close')
      await screen.until((now) => !now.importOpen)
      await shelfReady(screen, 0)
      assert.deepEqual(screen.errors, [])
    }, { ...options, needs: ['filechooser'] })

    await check(`読み込み：${kind}：本棚（1冊以上）で貼り付けると、見せたとおりの作品が、もう1冊できる`, async ({ context }) => {
      const first = await withOneWork(context)
      await tapShelf(first, env)
      await shelfReady(first, 1)
      await openFromShelf(first)
      await pasteText(first, SOURCE)
      const shown = await preview(first)
      assert.deepEqual(shown.importSummary, { episodes: 2, scenes: 3, chars: 24 })
      assert.equal(shown.importTitle, '', '貼り付けには題名が無い')
      await press(first, 'import:make')
      const now = await opened(first)
      assert.ok(now.toc.some((row) => row.label === EPISODES[0].title) && now.toc.some((row) => row.label === EPISODES[1].title), `話が出ない：${JSON.stringify(now.toc)}`)
      await tapShelf(first, env)
      await shelfReady(first, 2)
      assert.deepEqual(first.errors, [])
    }, options)

    await check(`読み込み：${kind}：作品の目次の「読み込む」から、新しい作品を作る（今の作品には足さない）`, async ({ context }) => {
      const screen = await withOneWork(context)
      await openFromWork(screen)
      await pasteText(screen, SOURCE)
      await preview(screen)
      await press(screen, 'import:make')
      const now = await opened(screen)
      assert.ok(now.toc.some((row) => row.label === EPISODES[0].title) && now.toc.some((row) => row.label === EPISODES[1].title), `話が出ない：${JSON.stringify(now.toc)}`)
      // 前の作品の本文は、目次に出ない（足していない）
      assert.ok(!now.toc.some((row) => row.label.includes('先にあった')), '今の作品に足した')
      await tapShelf(screen, env)
      await shelfReady(screen, 2)
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`読み込み：${kind}：見せたあと「やめる」を押すと、何も作らずに最初へ戻る`, async ({ context }) => {
      const screen = await shelf(context)
      await shelfReady(screen, 0)
      await openFromShelf(screen)
      await pasteText(screen, SOURCE)
      await preview(screen)
      await press(screen, 'import:stop')
      const now = await screen.until((now) => now.importPhase === 'choose' && !now.importSummary)
      assert.equal(now.importTitle, '')
      await press(screen, 'import:close')
      await screen.until((now) => !now.importOpen)
      await shelfReady(screen, 0)
      assert.deepEqual(screen.errors, [])
    }, options)

    await check(`読み込み：${kind}：テキストが空のときは、押せず、まだ本文が無いと知らせる`, async ({ context }) => {
      const screen = await shelf(context)
      await shelfReady(screen, 0)
      await openFromShelf(screen)
      await pasteText(screen, '＊\n\n＊\n')
      const shown = await preview(screen)
      assert.equal(shown.importSummary.chars, 0)
      // 「作品にする」を押しても、作らない
      await press(screen, 'import:make')
      await screen.settle()
      assert.equal((await screen.probe()).importPhase, 'preview')
      assert.deepEqual(screen.errors, [])
    }, options)

    /** 画面が止まった長さ（コマの間隔の最大）を、ページの中で測り始める。 */
    const watchFrames = (screen) =>
      screen.page.evaluate(() => {
        window.frames = { last: performance.now(), max: 0, count: 0 }
        const tick = (now) => {
          const frames = window.frames
          frames.max = Math.max(frames.max, now - frames.last)
          frames.last = now
          frames.count++
          requestAnimationFrame(tick)
        }
        requestAnimationFrame(tick)
      })
    const frames = (screen) => screen.page.evaluate(() => window.frames)

    await check(`読み込み：${kind}：100万字のテキストでも、画面が固まらず最後まで動き、作品ができる`, async ({ context }) => {
      const screen = await shelf(context)
      await shelfReady(screen, 0)
      await openFromShelf(screen)
      await watchFrames(screen)
      await pickFile(screen, '長編.txt', million())
      let now = await screen.until((now) => now.importPhase === 'preview' && now.importSummary, 120000)
      assert.deepEqual(now.importSummary.episodes, 200)
      assert.ok(MILLION_CHARS > 1000000)
      assert.equal(now.importSummary.chars, MILLION_CHARS, '字数')
      await press(screen, 'import:make')
      now = await screen.until((now) => now.place === 'work' && !now.importOpen && now.mode === 'Writable', 120000)
      const measured = await frames(screen)
      // 止まったのは、数秒に満たない（速さは判定しない。固まったままでないことだけを見る）
      assert.ok(measured.max < 4000, `画面が ${Math.round(measured.max)}ms 止まった`)
      assert.ok(measured.count > 5, '調べている間に、画面が描かれていない')
      assert.deepEqual(screen.errors, [])
    }, { ...options, needs: ['filechooser'] })

    await check(`読み込み：${kind}：100万字を調べている途中で「やめる」と、何も作らない`, async ({ context }) => {
      const screen = await shelf(context)
      await shelfReady(screen, 0)
      await openFromShelf(screen)
      // 遅い端末のつもりで、調べるのに数秒かかるようにする（押している間に調べ終えて、見せる段階に替わらないように）
      await screen.cdp.send('Emulation.setCPUThrottlingRate', { rate: 6 })
      await pickFile(screen, '長編.txt', million())
      // 調べ始めて、途中まで進んだところで押す
      await screen.until((now) => now.importPhase === 'splitting' && now.importProgress > 0 && now.importProgress < 1, 60000)
      await press(screen, 'import:stop')
      const now = await screen.until((now) => now.importPhase === 'choose' && !now.importSummary)
      assert.equal(now.importProgress, 0)
      // そのまま待っても、調べ終えて見せることはない
      await screen.page.waitForTimeout(1500) // 残す：やめたあとに、前の仕事が続いて結果を出さないことを見る
      assert.equal((await screen.probe()).importPhase, 'choose')
      await press(screen, 'import:close')
      await screen.until((now) => !now.importOpen)
      await shelfReady(screen, 0)
      assert.deepEqual(screen.errors, [])
    }, { ...options, needs: ['cdp', 'filechooser'] })
  }
}

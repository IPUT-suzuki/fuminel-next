// 分けたフォントを後から読む所と、読めなくなったときの案内を確かめる。check.mjs から呼ぶ。
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { slack } from '../../../scripts/browser/suite.mjs'
import { channel, eventually, faulty, launch, TITLE_AT, tell } from './browser.mjs'

/** 核に無い字（第2水準・人名用・異体字）を、7個の部品から使う。 */
const RARE = `　鬱蒼とした森の奥で、朧な灯りが揺れていた。
　「誰だ」と𠮷田は低く叫んだ。髙橋は答えず、竈の火を見つめている。……やがて、——それは12月25日の夜明け前だった——と呟いた。
「罅の入った甕を、蠱惑的な唖然とした鯵の鰭で！？」と、饅頭屋の凜は笑った。
　He said “Rust と gpui” (3.14) ABC xyz. 曖昧、籠、鬩ぎ合う魑魅魍魎。
　丼丿乂乖乘亂亅豫亊舒弍于亞亟亠亢亰亳亶从仍仄仆仂仗仞仭仟价伉佚估`
const PARTS = 7
/** 公式の全部入りの書体に替えるまで、四角で出た字（#105）。「𰻞」と「龘」は増えた字、「简」は簡体字。 */
const FULL = '𰻞𰻞麺、龘、简体字。'
const horizontal = () => localStorage.setItem('fuminel-direction', 'horizontal')
const partNumbers = (server) => server.parts().map((name) => Number(name.match(/part-(\d+)-/)[1]))
const TITLE = '𠮷野家の鬱蒼たる竈、罅、饅頭'

/** 題名と本文。知らせの出る所は入れない。 */
const AREAS = { title: { x: 0, y: 0, width: 400, height: 46 }, body: { x: 0, y: 120, width: 900, height: 520 } }

/**
 * 書体を読む見た目（「動くカーソル」）の書体。文言用は画面を出す前に、題名用は画面が出たあとに読む。
 * 初めての端末の見た目（「余白」）は、同梱の書体で出すので、何も読まない。
 */
const LOOK = ['fonts/cursor-ui-', 'fonts/cursor-title-']
/** 書体を読む見た目を選んで開く。 */
const choose = () => localStorage.setItem('fuminel-look', 'cursor')
const isLook = (name) => LOOK.some((prefix) => name.startsWith(prefix))
/** 見た目の書体が、2つとも届くまで待つ。 */
const looksArrived = async (server) => {
  const end = Date.now() + 15000 * slack
  while (!LOOK.every((prefix) => server.fonts().some((name) => name.startsWith(prefix)))) {
    assert.ok(Date.now() < end, `見た目の書体が届かない：${server.fonts()}`)
    await wait(100) // 状態を見直す間隔
  }
}

const isPart = (name) => name.startsWith('fonts/part-')
const parts = (answer) => (name) => (isPart(name) ? answer : undefined)

const shoot = async (screen) => {
  await screen.until((now) => now.status === '保存済み')
  const take = async ([area, clip]) => [area, await screen.page.screenshot({ clip })]
  return Object.fromEntries(await Promise.all(Object.entries(AREAS).map(take)))
}

/** 2枚の絵の、違う画素の数と、色の差の最大。画面の CSP の外で比べるよう、空のページで行う。 */
const difference = (blank, a, b) =>
  blank.evaluate(
    async (images) => {
      const read = async (image) => {
        const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${image}`)).blob())
        const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d')
        context.drawImage(bitmap, 0, 0)
        return context.getImageData(0, 0, bitmap.width, bitmap.height).data
      }
      const [x, y] = await Promise.all(images.map(read))
      let pixels = 0
      let most = 0
      for (let i = 0; i < x.length; i += 4) {
        const gap = Math.max(...[0, 1, 2, 3].map((c) => Math.abs(x[i + c] - y[i + c])))
        if (gap) pixels++
        most = Math.max(most, gap)
      }
      return { pixels, most }
    },
    [a.toString('base64'), b.toString('base64')],
  )
const compare = async (context, a, b) => {
  const blank = await context.newPage()
  const gaps = {}
  for (const area of Object.keys(AREAS)) gaps[area] = await difference(blank, a[area], b[area])
  await blank.close()
  return gaps
}
// 回した字形（「…」など）の縁は、隣に置かれた字の順で数画素だけ変わる（#22）
const same = ({ pixels, most }) => pixels <= 30 && most <= 64

/** 部品の字がすべて出た絵になるまで待つ。 */
const untilSame = async (context, screen, wanted) => {
  let gaps
  for (let i = 0; i < 100; i++) {
    gaps = await compare(context, await shoot(screen), wanted)
    if (Object.values(gaps).every(same)) return gaps
    await wait(100) // 状態を見直す間隔
  }
  assert.fail(`部品の字が出ない：${JSON.stringify(gaps)}`)
}

const reload = async (screen) => {
  await screen.page.reload()
  await screen.ready()
}
/** 読んだフォントを、端末とブラウザの普通のキャッシュの両方から消す。 */
const forget = async (screen) => {
  await screen.page.evaluate(() => caches.delete('fuminel-fonts'))
  await screen.cdp.send('Network.clearBrowserCache')
}

const setTitle = async (screen, title) => {
  await screen.page.mouse.click(...TITLE_AT)
  await screen.settle()
  await screen.press('Control+a')
  await screen.commit(title)
}

/** 題名と本文に核に無い字のある作品を作り、部品がすべて届いた絵を返す。 */
const rare = async (context, server, screen) => {
  await screen.paste(RARE)
  await setTitle(screen, TITLE)
  await screen.press('Enter')
  await screen.saved()
  const end = Date.now() + 15000 * slack
  while (new Set(server.parts()).size < PARTS && Date.now() < end) await wait(50) // 状態を見直す間隔
  // 届いた部品が、端末に残されるのを待つ（端末に残せないブラウザは、残さない）
  await eventually(
    () => screen.page.evaluate(async () => (window.caches ? (await (await caches.open('fuminel-fonts')).keys()).length : -1)),
    (count) => count === -1 || count >= PARTS + 1,
    '届いた部品が、端末に残らない（残った数）',
  )
  await reload(screen)
  const shots = await shoot(screen)
  await reload(screen)
  await untilSame(context, screen, shots)
  return shots
}

/** 画面の処理（メインスレッド）を続けて塞いだ時間。`cpu` は CPU を使った分だけ。機械が混むと `wall` だけが延びる。 */
const tasks = async (screen, run) => {
  const events = []
  const collect = ({ value }) => events.push(...value)
  screen.cdp.on('Tracing.dataCollected', collect)
  const categories = 'disabled-by-default-devtools.timeline,devtools.timeline,toplevel,__metadata'
  await screen.cdp.send('Tracing.start', { categories })
  await run()
  const ended = new Promise((resolve) => screen.cdp.once('Tracing.tracingComplete', resolve))
  await screen.cdp.send('Tracing.end')
  await ended
  screen.cdp.off('Tracing.dataCollected', collect)
  const thread = ({ pid, tid }) => `${pid}/${tid}`
  const mains = events.filter((event) => event.name === 'thread_name' && event.args.name === 'CrRendererMain')
  const main = new Set(mains.map(thread))
  return events
    .filter((event) => event.name === 'RunTask' && main.has(thread(event)))
    .map((event) => ({ cpu: (event.tdur ?? 0) / 1000, wall: (event.dur ?? 0) / 1000 }))
}

const renewal = /新しい版があります。開き直すと/
const pressRenew = (screen) => screen.page.mouse.click(850, 72)
/** 新しい版を配り始める。部品が読めるようになり、ページにも印が付く。 */
const deploy = (server, html) => {
  const marked = html.replace('<head>', '<head><meta name="version" content="new" />')
  assert.notEqual(marked, html)
  server.answer = (name) => (name === 'index.html' ? marked : undefined)
}
const isNew = (screen) => screen.page.evaluate(() => Boolean(document.querySelector('meta[name=version]')))

export const checkFonts = async ({ check, server, reopens, asks }) => {
  const html = await (await fetch(server.url)).text()

  await check('フォント：部品が後から届いても、題名と本文の字が動かず、届くと正しく出る', async ({ context, open }) => {
    const screen = await open()
    const whole = await rare(context, server, screen)
    const { layout } = await screen.probe()
    await forget(screen)
    server.asked.length = 0
    server.answer = parts('hold')
    await reload(screen)
    const before = await compare(context, await shoot(screen), whole)
    for (const area of Object.keys(AREAS)) assert.ok(before[area].pixels > 300, `${area} に四角が無い`)
    const layouts = new Set([(await screen.probe()).layout])
    assert.ok(server.held.length > 1)
    while (server.held.length) {
      server.held.shift().send()
      await screen.quiet(100)
      layouts.add((await screen.probe()).layout)
    }
    const gaps = await untilSame(context, screen, whole)
    assert.deepEqual([...layouts], [layout])
    const asked = server.parts()
    assert.deepEqual([asked.length, new Set(asked).size], [PARTS, PARTS], '同じ部品を2度頼んだ')
    // 届いたあとは、描き続けない。描くのが1秒止まるまで待ち、止まらなければ落ちる
    await screen.quiet(1000)
    assert.deepEqual(screen.errors, [])
    return `違う画素：待つ間は題名 ${before.title.pixels}・本文 ${before.body.pixels}、届いたあと ${gaps.title.pixels}・${gaps.body.pixels}`
  }, { needs: ['clearCache'] })

  for (const [name, init] of [['縦書き'], ['横書き', horizontal]]) {
    await check(`フォント：${name}で、珍しい漢字（𰻞・龘・简）が四角にならず、部品が読まれて出る`, async ({ context, open }) => {
      const screen = await open(init)
      assert.equal((await screen.probe()).vertical, !init)
      await screen.paste(FULL)
      await screen.saved()
      await forget(screen)
      server.asked.length = 0
      server.held.length = 0
      server.answer = parts('hold')
      await reload(screen)
      // 部品が届く前でも、字形番号は0（四角）ではなく、文字表から決まっている
      const before = await screen.probe()
      assert.equal(await screen.text(), FULL)
      assert.ok(before.glyphs === [...FULL].length, `${before.glyphs}字`)
      assert.equal(before.notdef, 0, `四角が ${before.notdef}字`)
      assert.ok(server.held.length > 0)
      // 増えた字は、16番より後ろの部品にある
      assert.ok(partNumbers(server).some((part) => part >= 16), `${partNumbers(server)}`)
      const waiting = await screen.page.screenshot()
      server.answer = () => undefined
      for (const { send } of server.held.splice(0)) send()
      // 部品が届くと、字の輪郭が出る
      const blank = await context.newPage()
      let gap
      for (let i = 0; i < 100; i++) {
        gap = await difference(blank, await screen.page.screenshot(), waiting)
        if (gap.pixels > 300) break
        await wait(100) // 状態を見直す間隔
      }
      await blank.close()
      assert.ok(gap.pixels > 300, `部品が届いても字が出ない：${JSON.stringify(gap)}`)
      const after = await screen.probe()
      assert.equal(after.notdef, 0)
      assert.equal(after.layout, before.layout, '部品が届いて字の位置が動いた')
      assert.deepEqual(screen.errors, [])
      return `待つ間と届いたあとの違う画素 ${gap.pixels}、読んだ部品 ${[...new Set(partNumbers(server))].join('・')}`
    }, { needs: ['clearCache'] })
  }

  await check('フォント：開いたときに、見えていない所の部品も頼む', async ({ open }) => {
    const screen = await open()
    await screen.paste(`${'　吾輩は猫である。名前はまだ無い。\n'.repeat(100)}${RARE}`)
    await screen.saved()
    await forget(screen)
    server.asked.length = 0
    await reload(screen)
    await eventually(() => server.parts().length, (count) => count >= PARTS, '見えていない所の部品も頼まない（頼んだ数）')
    assert.equal(server.parts().length, PARTS)
  }, { needs: ['clearCache'] })

  await check('フォント：2度目に開くとき、通信で読まない。新しい作品では部品を読まない', async ({ context, open, restart }) => {
    const screen = await open(choose)
    // 新しい作品で読むのは、本文の核と、選んだ見た目の書体だけ。本文の部品は読まない
    await looksArrived(server)
    assert.deepEqual(server.parts(), [], `${server.fonts()}`)
    const others = server.fonts().filter((name) => !isLook(name) && !name.startsWith('fonts/core-'))
    assert.deepEqual(others, [], `${server.fonts()}`)
    assert.equal(server.fonts().filter((name) => name.startsWith('fonts/core-')).length, 1, `${server.fonts()}`)
    const whole = await rare(context, server, screen)
    const first = server.fonts().length
    const again = await restart()
    // ブラウザの普通のキャッシュが消えても、読まない
    await (await again.newCDPSession(await again.newPage())).send('Network.clearBrowserCache')
    server.asked.length = 0
    await untilSame(again, await open(), whole)
    assert.ok(server.asked.includes('web.js'))
    assert.deepEqual(server.fonts(), [])
    return `1度目 ${first}個、ブラウザを閉じて開き直した2度目 0個`
  }, { needs: ['clearCache'] }, launch)

  await check('フォント：端末に残せないブラウザでも読める', async ({ context, open }) => {
    const screen = await open(() => delete window.caches)
    assert.equal(await screen.page.evaluate(() => 'caches' in window), false)
    await rare(context, server, screen)
    assert.deepEqual(screen.errors, [])
  })

  await check('フォント：前の版の分を端末から消す', async ({ context, open }) => {
    const screen = await open(choose)
    await rare(context, server, screen)
    await looksArrived(server)
    const names = () =>
      screen.page.evaluate(async () => (await (await caches.open('fuminel-fonts')).keys()).map(({ url }) => url))
    const before = await names()
    // 本文の核と部品、見た目の書体（文言用・題名用）。見た目の書体は、前の版の分でなければ消さない
    assert.equal(before.length, PARTS + 1 + LOOK.length)
    assert.ok(LOOK.every((prefix) => before.some((url) => new URL(url).pathname.slice(1).startsWith(prefix))), `${before}`)
    await screen.page.evaluate(async () => {
      const cache = await caches.open('fuminel-fonts')
      await cache.put('/fonts/core-old.otf', new Response('old'))
      // 見た目の書体の、前の版の分も消える
      await cache.put('/fonts/cursor-ui-old.ttf', new Response('old'))
    })
    await reload(screen)
    // 前の版の分が消えるのを待つ
    await eventually(names, (now) => JSON.stringify(now) === JSON.stringify(before), '前の版の分が消えない、または別のものが増えた。端末に残っているもの')
  })

  await check('フォント：通信が切れていても打てて、戻ったら直る。新しい版の案内は出さない', async ({ context, open }) => {
    const screen = await open()
    const whole = await rare(context, server, screen)
    await forget(screen)
    server.answer = parts('hold')
    await reload(screen)
    await context.setOffline(true)
    // 待っていた分も、途中で切れる
    server.answer = parts(503)
    for (const { cut } of server.held) cut()
    await screen.page.keyboard.type('abc')
    assert.equal(await screen.text(), `abc${RARE}`)
    await wait(1500) // 残す：何も起きないことを、時間をおいて見る間。通信が切れても、新しい版の案内を出さないこと
    assert.equal((await screen.probe()).notice, undefined)
    await screen.press('Backspace', 'Backspace', 'Backspace')
    server.answer = () => undefined
    await context.setOffline(false)
    await untilSame(context, screen, whole)
  }, { needs: ['clearCache'] })

  await check('フォント：サーバーが失敗か別のものを返しても、残さずにやり直す', async ({ context, open }) => {
    const screen = await open()
    const whole = await rare(context, server, screen)
    await forget(screen)
    server.asked.length = 0
    let tries = 0
    server.answer = (name) => {
      if (!isPart(name)) return undefined
      tries++
      return tries % 2 ? 503 : '<p>ログインしてください</p>'
    }
    await reload(screen)
    const often = () => [...new Set(server.parts())].filter((name) => server.parts().filter((n) => n === name).length > 2)
    const end = Date.now() + 20000 * slack
    while (often().length < PARTS && Date.now() < end) await wait(50) // 状態を見直す間隔
    assert.equal(often().length, PARTS, 'やり直していない')
    assert.equal((await screen.probe()).notice, undefined)
    server.answer = () => undefined
    await untilSame(context, screen, whole)
    return `${PARTS}個の部品で、合わせて${tries}回の失敗のあと`
  }, { needs: ['clearCache'] })

  await check('新しい版：部品が無くなったら案内し、「開き直す」で文も題名も失わずに開く', async ({ open }) => {
    const screen = await open()
    await screen.commit('前の文。')
    server.answer = parts(404)
    await screen.commit('鬱蒼たる竈')
    const told = await screen.until((now) => now.notice)
    assert.match(told.notice, renewal)
    const asked = server.parts().length
    await wait(3500) // 残す：何も起きないことを、時間をおいて見る間。無い部品を、時間が過ぎても頼み続けないこと
    assert.equal(server.parts().length, asked, '無い部品を頼み続けている')
    assert.equal(await isNew(screen), false)

    deploy(server, html)
    await setTitle(screen, '灯台守の鱻')
    assert.notEqual((await screen.probe()).title, '灯台守の鱻')
    await reopens(screen, () => pressRenew(screen))
    assert.equal(await isNew(screen), true)
    assert.equal(await screen.text(), '前の文。鬱蒼たる竈')
    const after = await screen.probe()
    assert.deepEqual([after.title, after.notice], ['灯台守の鱻', undefined])
    await eventually(() => server.parts().length, (count) => count > asked, '新しい版で部品を読んでいない（頼んだ数）')
  })

  await check('新しい版：本棚にいるときも案内し、「開き直す」で、同じ本棚のまま新しい版を開く（行き来）', async ({ open }) => {
    const screen = await open()
    server.answer = parts(404)
    await screen.commit('鬱蒼たる竈')
    await screen.until((now) => now.notice)
    await screen.saved()
    const rail = await screen.until((now) => now.railX !== undefined)
    await screen.page.mouse.click(rail.railX, rail.railY)
    const shelf = await screen.until((now) => now.place === 'shelf' && now.rows.length === 1)
    assert.match(shelf.notice, renewal)
    deploy(server, html)
    await reopens(screen, () => pressRenew(screen))
    assert.equal(await isNew(screen), true)
    const after = await screen.until((now) => now.place === 'shelf' && now.rows.length === 1)
    assert.equal(after.notice, undefined)
    // 部品を断ったときの 404 のほかは、出ない
    assert.deepEqual(screen.errors.filter((error) => !error.includes('404')), [])
  })

  await check('新しい版：変換の途中で「開き直す」を押しても、保存を待ってから開く', async ({ open }) => {
    const screen = await open()
    server.answer = parts(404)
    await screen.commit('鬱蒼')
    await screen.until((now) => now.notice)
    deploy(server, html)
    await screen.saved()
    await screen.commit('まだの文')
    await screen.compose('へんかん')
    assert.equal((await screen.probe()).saved, false)
    await reopens(screen, () => pressRenew(screen))
    assert.equal(await isNew(screen), true)
    assert.equal(await screen.text(), '鬱蒼まだの文へんかん')
  })

  await check('新しい版：保存できないときは保存の知らせを先に出し、開き直さない', async ({ context, open }) => {
    await faulty(
      context,
      `${channel}
      let full = false
      channel.onmessage = (event) => (full = event.data)
      const { write } = FileSystemSyncAccessHandle.prototype
      FileSystemSyncAccessHandle.prototype.write = function (...rest) {
        if (full) throw new DOMException('試験', 'QuotaExceededError')
        return write.apply(this, rest)
      }`,
    )
    const screen = await open()
    server.answer = parts(404)
    await screen.commit('鬱蒼')
    await screen.saved()
    assert.match((await screen.until((now) => now.notice)).notice, renewal)
    await tell(screen, true)
    await screen.page.evaluate(() => (window.before = true))
    await screen.commit('満杯')
    await pressRenew(screen)
    await screen.until((now) => /空き容量が足りない/.test(now.notice))
    assert.equal(await asks(screen), true)
    await tell(screen, false)
    // 保存できるようになったら案内に戻る。やめた開き直しを、あとから勝手に始めない
    await screen.until((now) => now.saved && renewal.test(now.notice))
    await wait(1000) // 残す：何も起きないことを、時間をおいて見る間。やめた開き直しを、あとから始めないこと
    assert.equal(await screen.page.evaluate(() => window.before), true)
    await reopens(screen, () => pressRenew(screen))
    assert.equal(await screen.text(), '鬱蒼満杯')
  })

  await check('新しい版：別のタブで書いている間は、編集を移す知らせを先に出す', async ({ open }) => {
    const first = await open()
    await first.commit('鬱蒼')
    await first.saved()
    await forget(first)
    server.answer = parts(404)
    const second = await open()
    assert.match((await second.until((now) => /別のタブで開いている/.test(now.notice))).notice, /別のタブで開いている/)
    await second.page.mouse.click(820, 72)
    await second.until((now) => now.mode === 'Writable')
    assert.match((await second.probe()).notice, renewal)
    await second.commit('続き')
    await reopens(second, () => pressRenew(second))
    assert.equal(await second.text(), '続き鬱蒼')
  }, { needs: ['clearCache'] })

  await check('新しい版：開くときに核が無ければ、読み込めなかったと出す', async ({ context }) => {
    server.answer = (name) => (name.startsWith('fonts/core-') ? 404 : undefined)
    const page = await context.newPage()
    await page.goto(server.url)
    await page.waitForSelector('#retry:not([hidden])')
    assert.match(await page.textContent('#status'), /読み込めませんでした/)
    server.answer = () => undefined
    await page.click('#retry')
    await page.waitForSelector('#loading', { state: 'detached' })
  })

  // 1コマに収まるかは、ほかの仕事と分け合う CI の機械では分からない
  if (process.env.CI) return
  await check('フォント：部品が届いても、待つ間に打っても、画面の処理が1コマ（16.7ms）を超えて塞がらない', async ({ context, open }) => {
    const screen = await open()
    await rare(context, server, screen)
    const runs = { 'まとめて届く': [], '待つ間に打つ': [] }
    for (let i = 0; i < 5; i++) {
      await forget(screen)
      server.held.length = 0
      server.answer = parts('hold')
      await reload(screen)
      const type = async () => {
        for (let i = 0; i < 10; i++) {
          await screen.commit('字')
          await wait(50) // 残す：打つ間隔
        }
      }
      runs['待つ間に打つ'].push(...(await tasks(screen, type)))
      const arrive = async () => {
        server.answer = () => undefined
        for (const { send } of server.held) send()
        await screen.quiet(300)
      }
      runs['まとめて届く'].push(...(await tasks(screen, arrive)))
      await screen.saved()
    }
    const most = (all, kind) => Math.max(...all.map((task) => task[kind]))
    const text = ([name, all]) => `${name} ${most(all, 'cpu').toFixed(1)}ms（実時間 ${most(all, 'wall').toFixed(1)}ms）`
    const note = `5回の最大：${Object.entries(runs).map(text).join('、')}`
    for (const all of Object.values(runs)) assert.ok(most(all, 'cpu') > 0 && most(all, 'cpu') <= 16.7, note)
    return note
  }, { needs: ['clearCache', 'trace'] })
}

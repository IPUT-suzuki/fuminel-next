// 保存・2つのタブ・書けないときを、ブラウザで確かめる。
// 使い方：./build.sh && pnpm install && pnpm run check [試験の名前の一部]
import assert from 'node:assert/strict'
import * as suite from '../../../scripts/browser/suite.mjs'
import { engine, launch, open, profile, ready, saved, serve, state, takeOver, text, type, until } from './browser.mjs'

const { slack } = suite
const server = await serve()
const { port } = server.address()
const url = `http://127.0.0.1:${port}`
const place = await profile()
// https でないページを作るため、localhost ではない名前でも開けるようにする
const args = ['--host-resolver-rules=MAP insecure.test 127.0.0.1']
let context = await launch(place.path, args)

let works = 0
const check = (name, run) =>
  suite.check(name, async () => {
    try {
      return await run(`w${works++}`)
    } finally {
      // 始めの空のページは残す。Firefox は、窓が1つも無くなると終わる
      for (const page of context.pages().slice(1)) await page.close()
    }
  })
const chromium = (name, run) => engine === 'chromium' && check(name, run)

await check('打つのをやめて0.5秒で保存し、閉じて開き直しても残る', async (work) => {
  const page = await open(context, url, { work })
  assert.deepEqual(await state(page), { access: 'writing', saved: false, problem: undefined })
  const took = await page.evaluate(async () => {
    window.app.type_text('吾輩は猫である。')
    const start = performance.now()
    await new Promise((done) => (window.changed = () => window.app.state()[1] && done()))
    return performance.now() - start
  })
  assert.ok(took > 490 && took < 1500 * slack, `${took}ms で保存した`)
  await type(page, '\n名前はまだ無い。')
  await saved(page)
  await page.close()
  await context.close()
  context = await launch(place.path, args)
  const again = await open(context, url, { work })
  assert.equal(await text(again), '吾輩は猫である。\n名前はまだ無い。')
  assert.equal((await state(again)).saved, true)
  return `${Math.round(took)}ms`
})

await check('打ち続けていても、2秒ごとに保存する', async (work) => {
  const page = await open(context, url, { work })
  await saved(page)
  const times = await page.evaluate(async () => {
    const times = []
    window.changed = () => times.push(performance.now())
    const start = performance.now()
    while (performance.now() - start < 7000) {
      window.app.type_text('字')
      await new Promise((done) => setTimeout(done, 50))
    }
    return times.map((time) => Math.round(time - start))
  })
  // 機械が遅いと、最後の1回が間に合わないことがある
  assert.ok(times.length === 3 || (slack > 1 && times.length === 2), String(times))
  return times.join('ms, ') + 'ms'
})

await check('開き直しても、読むだけにならない', async (work) => {
  const page = await open(context, url, { work })
  for (let count = 1; count <= 20; count++) {
    await type(page, '一')
    await saved(page)
    await page.reload()
    await ready(page)
    assert.deepEqual(await state(page), { access: 'writing', saved: true, problem: undefined })
    assert.equal(await text(page), '一'.repeat(count))
  }
})

await check('タブが隠れたら、時刻を待たずに保存する', async (work) => {
  const page = await open(context, url, { work })
  await saved(page)
  const hide = () =>
    page.evaluate(async () => {
      Object.defineProperty(document, 'visibilityState', { value: 'hidden', configurable: true })
      window.app.type_text('隠れる前')
      const start = performance.now()
      const done = new Promise((done) => (window.changed = () => window.app.state()[1] && done()))
      document.dispatchEvent(new Event('visibilitychange'))
      await done
      return performance.now() - start
    })
  // 待てば0.5秒で保存するので、それより早いかを見る。機械が遅れることもあるので、何度か試す
  const times = []
  while (!times.some((time) => time < 400) && times.length < 5) times.push(await hide())
  assert.ok(Math.min(...times) < 400, `${times}ms`)
})

await check('打った直後に、閉じる・移る・再読み込みしても残る', async (work) => {
  const leave = {
    reload: (page) => page.reload(),
    move: (page) => page.goto('about:blank'),
    // 閉じる前の処理が済むまで待つ。待たずに次の close を呼ぶと、その途中で打ち切られる
    close: (page) => Promise.all([page.waitForEvent('close'), page.close({ runBeforeUnload: true })]),
  }
  for (const [name, run] of Object.entries(leave)) {
    for (let count = 0; count < 10; count++) {
      const page = await open(context, url, { work: `${work}-${name}-${count}` })
      await type(page, '前')
      await saved(page)
      await type(page, '直後')
      await run(page)
      await page.close()
      const again = await open(context, url, { work: `${work}-${name}-${count}` })
      assert.equal(await text(again), '前直後', name)
      await again.close()
    }
  }
})

await check('同時に5つのタブで開いても、書けるのは1つだけ', async (work) => {
  const first = await open(context, url, { work })
  await type(first, '始め')
  await saved(first)
  await first.close()
  for (let round = 0; round < 5; round++) {
    const pages = await Promise.all(Array.from({ length: 5 }, () => open(context, url, { work })))
    const states = await Promise.all(pages.map(state))
    const access = states.map((state) => state.access).sort()
    assert.deepEqual(access, [...Array(4).fill('read-only'), 'writing'])
    const typed = await Promise.all(pages.map((page) => type(page, '足')))
    assert.equal(typed.filter(Boolean).length, 1, '読むだけのタブは書けない')
    const shown = await Promise.all(pages.map(text))
    assert.equal(shown.filter((text) => text === '始め' + '足'.repeat(round)).length, 4)
    await saved(pages[typed.indexOf(true)])
    await Promise.all(pages.map((page) => page.close()))
  }
})

await check('編集を移すと、前のタブが打ったばかりの文まで届き、前のタブは書けなくなる', async (work) => {
  const pages = [await open(context, url, { work }), await open(context, url, { work })]
  assert.equal((await state(pages[1])).access, 'read-only')
  let whole = ''
  for (let round = 0; round < 10; round++) {
    const [from, to] = round % 2 ? [pages[1], pages[0]] : pages
    const word = `${round}回目、`
    assert.ok(await type(from, word))
    whole += word
    await takeOver(to)
    await until(to, 'writing')
    await until(from, 'read-only')
    assert.equal(await text(to), whole)
    assert.equal(await type(from, '×'), false)
  }
  await type(pages[0], '終わり')
  await saved(pages[0])
  const third = await open(context, url, { work })
  assert.equal(await text(third), `${whole}終わり`)
})

await check('読むだけのタブにも、保存した文が届く。隠れている間は読まず、見えたら読む', async (work) => {
  const [writer, reader, other] = [await open(context, url, { work }), await open(context, url, { work }), await open(context, url, { work })]
  const shows = (page, text) => page.waitForFunction((text) => window.app.text() === text, text)
  let whole = ''
  for (let i = 0; i < 5; i++) {
    await type(writer, `${i}番、`)
    whole += `${i}番、`
    await Promise.all([reader, other].map((page) => shows(page, whole)))
  }
  const visibility = (page, value) =>
    page.evaluate((value) => {
      Object.defineProperty(document, 'visibilityState', { configurable: true, value })
      document.dispatchEvent(new Event('visibilitychange'))
    }, value)
  await visibility(reader, 'hidden')
  await type(writer, '隠れている間')
  await shows(other, `${whole}隠れている間`)
  await new Promise((done) => setTimeout(done, 300))
  assert.equal(await text(reader), whole)
  await visibility(reader, 'visible')
  await shows(reader, `${whole}隠れている間`)
  assert.deepEqual(await state(reader), { access: 'read-only', saved: true, problem: undefined })

  // 書くタブが替わっても届く
  await takeOver(other)
  await until(other, 'writing')
  await type(other, '、続き')
  await Promise.all([writer, reader].map((page) => shows(page, `${whole}隠れている間、続き`)))
})

await check('3つのタブが奪い合っても、書けるのは1つだけで、文は失われない', async (work) => {
  const pages = []
  for (let index = 0; index < 3; index++) pages.push(await open(context, url, { work }))
  // それぞれのタブが、書けるときは打ち、書けないときは移すよう頼む
  const typed = await Promise.all(
    pages.map((page, index) =>
      page.evaluate(async (index) => {
        const typed = []
        for (let count = 0; count < 150; count++) {
          const word = `<${index}-${count}>`
          if (window.app.type_text(word)) typed.push(word)
          else window.app.take_over()
          await new Promise((done) => setTimeout(done, Math.random() * 40))
        }
        return typed
      }, index),
    ),
  )
  const settled = async () => (await Promise.all(pages.map(state))).every((s) => s.access !== 'taking-over' && s.saved)
  for (let wait = 0; !(await settled()); wait++) {
    assert.ok(wait < 200, JSON.stringify(await Promise.all(pages.map(state))))
    await pages[0].waitForTimeout(100)
  }
  const access = (await Promise.all(pages.map(state))).map((state) => state.access)
  assert.equal(access.filter((access) => access === 'writing').length, 1, String(access))
  const words = (await text(pages[access.indexOf('writing')])).match(/<.*?>/g)
  assert.deepEqual(words.toSorted(), typed.flat().toSorted())
  assert.ok(typed.filter((words) => words.length).length > 1, '移っていない')
  return `${typed.map((words) => words.length).join('・')}語`
})

await check('書いていたタブが閉じたら、残りのタブが引き継げる', async (work) => {
  const writer = await open(context, url, { work })
  await type(writer, '閉じる前')
  await saved(writer)
  const reader = await open(context, url, { work })
  await writer.close()
  await takeOver(reader)
  await until(reader, 'writing')
  assert.equal(await text(reader), '閉じる前')
})

// 画面の処理を、ms の間だけ止める
const freeze = (page, ms) =>
  page.evaluate((ms) => {
    const start = performance.now()
    while (performance.now() - start < ms);
  }, ms)

await check('前のタブが答えなければ、奪わずに知らせ、前のタブは書き続けられる', async (work) => {
  const writer = await open(context, url, { work })
  await type(writer, '前')
  const reader = await open(context, url, { work })
  const stuck = freeze(writer, 12_000)
  await takeOver(reader)
  await until(reader, 'read-only')
  assert.equal((await state(reader)).problem, 'TakeOver(NoAnswer)')
  await stuck
  // 止まっている間に溜まった古い頼みでは、手放さない
  for (let count = 0; count < 20; count++) {
    assert.ok(await type(writer, '後'), '前のタブが書けなくなった')
    await writer.waitForTimeout(50)
  }
  await saved(writer)
  assert.equal((await state(reader)).access, 'read-only')
})

await check('頼んだタブがすぐに閉じても、前のタブは書き続けられる', async (work) => {
  const writer = await open(context, url, { work })
  await saved(writer)
  let returned = 0
  let whole = ''
  for (let round = 0; round < 40; round++) {
    // 前の回の頼みが遅れて届き、渡している間は断られる。断られた字は、文に入らない
    while (!(await type(writer, '字'))) await until(writer, 'writing')
    whole += '字'
    const reader = await open(context, url, { work })
    await writer.evaluate(() => {
      window.lost = 0
      window.changed = () => window.app.state()[0] !== 'writing' && (window.lost = 1)
    })
    await takeOver(reader)
    await reader.waitForTimeout(Math.random() * 40)
    await reader.close()
    await until(writer, 'writing')
    returned += await writer.evaluate(() => window.lost)
    assert.equal(await text(writer), whole)
  }
  assert.ok(returned > 5, `手放していない：${returned}`)
  return `40回のうち、手放してから戻ったもの ${returned}回`
})

await check('前のタブが保存できなければ、移さずに知らせ、書き続けられる', async (work) => {
  const writer = await open(context, url, { work, worker: './faulty-worker.js' })
  await type(writer, '前')
  await saved(writer)
  const fault = (value) => writer.evaluate((value) => new BroadcastChannel('faults').postMessage(value), value)
  await fault(1)
  await type(writer, '後')
  const reader = await open(context, url, { work })
  await takeOver(reader)
  await until(reader, 'read-only')
  assert.equal((await state(reader)).problem, 'TakeOver(Refused)')
  const after = await state(writer)
  assert.equal(after.access, 'writing')
  assert.match(after.problem, /^Save\(/)
  assert.ok(await type(writer, '末'))
  await fault(0)
  await saved(writer)
  assert.equal((await state(writer)).problem, undefined)
  await takeOver(reader)
  await until(reader, 'writing')
  assert.equal(await text(reader), '前後末')
})

await chromium('画面の処理が何度も落ちても、開き直せて、保存済みと知らせた文は残る', async (work) => {
  let least = 0
  for (let round = 0; round < 40; round++) {
    const page = await open(context, url, { work, worker: './faulty-worker.js?rate=0.03' })
    const known = least
    await page.exposeFunction('report', (count) => (least = Math.max(least, count)))
    const found = await page.evaluate(async () => {
      const { check, write } = await import('./write.js')
      const found = check(window.app)
      write(window.app, found, window.report)
      return found
    })
    assert.ok(found >= known, `${known} まで保存済みなのに ${found} しか残っていない`)
    await page.waitForTimeout(Math.random() * 400)
    const cdp = await context.newCDPSession(page)
    const crashed = page.waitForEvent('crash')
    cdp.send('Page.crash').catch(() => {})
    await crashed
    await page.close()
  }
  return `${least}語`
})

await check('書き込みが何度も途中で失敗しても、保存済みと知らせた文は残る', async (work) => {
  let least = 0
  let failures = 0
  for (let round = 0; round < 15; round++) {
    const page = await open(context, url, { work, worker: './faulty-worker.js?rate=0.15' })
    const found = (await text(page)).split('、').length - 1
    assert.ok(found >= least, `${least} まで保存済みなのに ${found} しか残っていない`)
    const [count, failed] = await page.evaluate(async (found) => {
      let failed = 0
      for (let count = found + 1; count <= found + 60; count++) {
        window.app.type_text(`${count}、`)
        const done = new Promise((done) => (window.changed = done))
        window.app.save_now()
        await done
        const [, saved, problem] = window.app.state()
        if (problem) failed++
        if (saved) window.least = count
      }
      return [window.least, failed]
    }, found)
    least = count ?? least
    failures += failed
    await page.close()
  }
  assert.ok(failures > 50, `失敗が少ない：${failures}`)
  return `失敗 ${failures}回`
})

await chromium('容量が足りなければ知らせ、空いたら保存する', async (work) => {
  const page = await open(context, url, { work })
  await type(page, '空きがあるとき。')
  await saved(page)
  const cdp = await context.newCDPSession(page)
  const quota = (quotaSize) => cdp.send('Storage.overrideQuotaForOrigin', { origin: url, quotaSize })
  await quota(1)
  // ブラウザは容量を1MB ほど先に取り分けているので、それより大きな文で試す
  const large = '空きが無いとき。'.repeat(200_000)
  await type(page, large)
  await page.waitForFunction(() => window.app.state()[2])
  assert.deepEqual(await state(page), { access: 'writing', saved: false, problem: 'Save(Full)' })
  await quota(undefined)
  await saved(page)
  assert.equal((await state(page)).problem, undefined)
  await page.reload()
  await ready(page)
  assert.ok((await text(page)) === `空きがあるとき。${large}`)
})

await chromium('保存の機能が無いページでは、開けないと知らせる', async (work) => {
  const page = await open(context, `http://insecure.test:${port}`, { work })
  const { access, problem } = await state(page)
  assert.equal(access, 'stopped')
  assert.match(problem, /^Stopped\(Unsupported\(/)
  assert.equal(await type(page, '×'), false)
  return problem
})

await check('裏の処理を読めない、または途中で止まったら知らせる', async (work) => {
  const missing = await open(context, url, { work, worker: './none.js' })
  assert.match((await state(missing)).problem, /^Stopped\(/)

  const page = await open(context, url, { work, worker: './faulty-worker.js' })
  await type(page, '残っている')
  await saved(page)
  await type(page, '文')
  await page.evaluate(() => new BroadcastChannel('faults').postMessage('die'))
  await until(page, 'stopped')
  const { saved: kept, problem } = await state(page)
  assert.equal(kept, false)
  assert.equal(await text(page), '残っている文', '画面の文は消さない')
  // 止まったタブが鍵を持ち続けないこと
  const next = await open(context, url, { work })
  assert.equal((await state(next)).access, 'writing')
  return problem
})

await check('裏の処理が答えなければ知らせ、答えが届いたら元に戻る', async (work) => {
  const page = await context.newPage()
  await page.goto(`${url}/?${new URLSearchParams({ work, worker: './faulty-worker.js?wait=12000' })}`)
  await page.waitForFunction(() => window.app?.state()[2])
  assert.deepEqual(await state(page), { access: 'opening', saved: true, problem: 'NoAnswer' })
  await until(page, 'writing')
  assert.equal((await state(page)).problem, undefined)
  await saved(page)

  await page.evaluate(() => new BroadcastChannel('faults').postMessage({ stuck: 12_000 }))
  await page.waitForTimeout(100)
  await type(page, '待つ間')
  await page.waitForFunction(() => window.app.state()[2])
  assert.deepEqual(await state(page), { access: 'writing', saved: false, problem: 'NoAnswer' })
  assert.ok(await type(page, 'も書ける'))
  await saved(page)
  assert.equal((await state(page)).problem, undefined)
  await page.reload()
  await ready(page)
  assert.equal(await text(page), '待つ間も書ける')
})

await check('開いた中身を読めずに止まっても、鍵を持ち続けない', async (work) => {
  const page = await open(context, url, { work })
  await type(page, '無事な文')
  await saved(page)
  await page.close()
  const broken = await open(context, url, { work, worker: './faulty-worker.js?garbage' })
  const { access, saved: kept, problem } = await state(broken)
  assert.deepEqual([access, kept], ['stopped', false])
  assert.match(problem, /^Stopped\(Data\(/)
  const next = await open(context, url, { work })
  assert.equal((await state(next)).access, 'writing')
  assert.equal(await text(next), '無事な文')
})

await check('壊れたファイルは、上書きせずに知らせる', async (work) => {
  const page = await open(context, url, { work })
  await type(page, '大事な文')
  await saved(page)
  await page.goto(`${url}/worker.js`)
  const damage = async (byte) =>
    page.evaluate(
      async ([work, byte]) => {
        const root = await navigator.storage.getDirectory()
        const directory = await (await root.getDirectoryHandle('works')).getDirectoryHandle(work)
        const sizes = []
        for (const name of ['a', 'b']) {
          const file = await directory.getFileHandle(name)
          const { size } = await file.getFile()
          sizes.push(size)
          if (!size || byte === undefined) continue
          const stream = await file.createWritable({ keepExistingData: true })
          await stream.write({ type: 'write', position: 5, data: new Uint8Array([byte]) })
          await stream.close()
        }
        return sizes
      },
      [work, byte],
    )
  const sizes = await damage(0xff)
  const again = await open(context, url, { work })
  assert.match((await state(again)).problem, /^Stopped\(Data\(/)
  await again.close()
  assert.deepEqual(await damage(0), sizes, '壊れていても消さない')
  const fixed = await open(context, url, { work })
  assert.equal(await text(fixed), '大事な文')
})

await check('Shift_JIS・UTF-8・BOM 付きの UTF-8 と UTF-16 を文字にし、読めなければ知らせる', async (work) => {
  const page = await open(context, url, { work })
  const decode = (bytes) => page.evaluate((bytes) => window.app.decode_text(new Uint8Array(bytes)) ?? null, bytes)
  const utf8 = [...new TextEncoder().encode('吾輩は猫である。')]
  const text = '吾輩は猫である。'
  const shiftJis = [140, 225, 148, 121, 130, 205, 148, 76, 130, 197, 130, 160, 130, 233, 129, 66]
  assert.equal(await decode(utf8), text)
  assert.equal(await decode([0xef, 0xbb, 0xbf, ...utf8]), text, 'BOM は文字にしない')
  assert.equal(await decode(shiftJis), text)
  const le = [...text].flatMap((ch) => [ch.charCodeAt(0) & 0xff, ch.charCodeAt(0) >> 8])
  assert.equal(await decode([0xff, 0xfe, ...le]), text)
  const be = [...text].flatMap((ch) => [ch.charCodeAt(0) >> 8, ch.charCodeAt(0) & 0xff])
  assert.equal(await decode([0xfe, 0xff, ...be]), text)
  assert.equal(await decode([]), '')
  // どのコードでも読めない並び（Shift_JIS の2バイト目に使えない値が続く）は、字を置き換えずに知らせる
  assert.equal(await decode([0x81, 0x20]), null)
  assert.equal(await decode([0xef, 0xbb, 0xbf, 0xff, 0xff]), null, 'BOM が示すコードで読めなければ、別のコードを試さない')
})

await context.close()
await place.remove()
suite.finish()

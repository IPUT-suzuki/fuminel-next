// 保存・2つのタブ・書けないときを、ブラウザで確かめる。
// 使い方：./build.sh && pnpm install && pnpm run check [試験の名前の一部]
import assert from 'node:assert/strict'
import * as suite from '../../../scripts/browser/suite.mjs'
import {
  engine,
  files,
  folders,
  launch,
  mirror,
  open,
  openShelf,
  outcome,
  profile,
  ready,
  saved,
  serve,
  setTitle,
  shelfDo,
  shelfRows,
  shelfState,
  state,
  takeOver,
  text,
  tryType,
  type,
  untilRows,
  until,
} from './browser.mjs'

const { slack } = suite
const server = await serve()
const { port } = server.address()
const url = `http://127.0.0.1:${port}`
const place = await profile()
// https でないページを作るため、localhost ではない名前でも開けるようにする
const args = ['--host-resolver-rules=MAP insecure.test 127.0.0.1']
let context = await launch(place.path, args)

let works = 0
/** `needs` は、環境が持たなければ対象外にする機能（scripts/browser/env/index.mjs の `OUT`）。 */
const check = (name, run, needs = [], known) =>
  suite.check(
    name,
    async () => {
      try {
        return await run(`w${works++}`)
      } finally {
        // 始めの空のページは残す。Firefox は、窓が1つも無くなると終わる
        for (const page of context.pages().slice(1)) await page.close()
      }
    },
    { needs, known },
  )
const chromium = (name, run, needs) => engine === 'chromium' && check(name, run, needs)

await check('打つのをやめて0.5秒で保存し、閉じて開き直しても残る', async (work) => {
  const page = await open(context, url, { work })
  assert.deepEqual(await state(page), { access: 'writing', saved: false, problem: undefined })
  const took = await page.evaluate(async () => {
    // 保存の時計は type_text の中の打鍵で動き出す。遅い機械では打つのに時間がかかり、
    // 呼び出しの後から測ると下限を割るので、呼ぶ前の時刻を起点にする
    const before = performance.now()
    window.app.type_text('吾輩は猫である。')
    await new Promise((done) => (window.changed = () => window.app.state()[1] && done()))
    return performance.now() - before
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
}, [], { safari: { issue: '#279', like: /\]: close\n[^]*'前' !== '前直後'/ } })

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
    const typed = await Promise.all(pages.map((page) => tryType(page, '足')))
    assert.equal(typed.filter(Boolean).length, 1, `読むだけのタブは書けない：${JSON.stringify({ round, access, typed })}`)
    const shown = await Promise.all(pages.map(text))
    // 読むだけのタブは、書いたタブが保存するまで、前の文のまま。保存は0.5秒後で、遅い環境（WebDriver）では、読む前に保存が済むことがある。
    // そのときは、書いたタブの文と同じになる。どちらでもない文（途中までの文など）は無い
    const before = '始め' + '足'.repeat(round)
    const after = before + '足'
    assert.ok(shown.every((text) => text === before || text === after), `読むだけのタブの文が、前でも後でもない：${JSON.stringify(shown)}`)
    assert.equal(shown[typed.indexOf(true)], after, '書いたタブに、打った文が出ていない')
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
    assert.ok(await tryType(from, word))
    whole += word
    await takeOver(to)
    await until(to, 'writing')
    await until(from, 'read-only')
    assert.equal(await text(to), whole)
    assert.equal(await tryType(from, '×'), false)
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
  await new Promise((done) => setTimeout(done, 300)) // 残す：何も起きないことを、時間をおいて見る間。隠れている間は、書いた文が画面に出ないこと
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
// 止める処理は次の周回で始め、始める用意ができたところで返す（`end` が、止め終わるときに済む）。
// WebDriver は1つの session で同時に1つの命令しか動かせないので、止めている間も、ほかのタブへの命令が通るようにする
const freeze = async (page, ms) => {
  // 止めている間は、ページが印を書けない。ほかのタブから、その古さで止まっているかを見る
  await page.evaluate(() => setInterval(() => localStorage.setItem('beat', String(Date.now())), 20))
  await page.evaluate((ms) => {
    const { port1, port2 } = new MessageChannel()
    // 返したあとにポートが回収されて、止める処理が消えないよう、窓に持たせる。どの方法で止め始め、いつ終わったかも残す（落ちたときの手がかり）
    const freezer = (window.freezer = { port1, port2, by: '', begun: 0, ended: 0 })
    const block = (by) => {
      if (freezer.by) return
      freezer.by = by
      freezer.begun = Date.now()
      // Safari では、performance.now() を使った待ちが止めてくれなかったので、時刻で待つ（診断：diag-safari.mjs）
      const end = Date.now() + ms
      while (Date.now() < end);
      freezer.ended = Date.now()
    }
    port1.onmessage = () => block('message')
    port2.postMessage(0)
    setTimeout(() => block('timer'), 0)
  }, ms)
  return { end: new Promise((done) => setTimeout(done, ms)) }
}

await check('前のタブが答えなければ、奪わずに知らせ、前のタブは書き続けられる', async (work) => {
  const writer = await open(context, url, { work })
  await type(writer, '前')
  const reader = await open(context, url, { work })
  const stuck = await freeze(writer, 12_000)
  const age = () => reader.evaluate(() => Date.now() - Number(localStorage.getItem('beat')))
  await takeOver(reader)
  // 止まっていれば、印が古くなる。ならなければ、止める処理が効いていない（落ちたときの手がかり）
  let stopped = 0
  const series = []
  const watched = Date.now()
  while (Date.now() - watched < 3000 && stopped < 1000) {
    stopped = await age()
    series.push(`${Date.now() - watched}:${stopped}`)
    await reader.waitForTimeout(100)
  }
  await until(reader, 'read-only').catch(async (error) => {
    const froze = await writer.evaluate(() => (window.freezer ? [window.freezer.by, window.freezer.begun, window.freezer.ended] : null))
    throw new Error(`${error.message}：${JSON.stringify(await state(reader))}、前のタブの印の古さ 頼んで ${Date.now() - watched}ms 後に ${stopped}ms（経過:古さ ${series.slice(0, 12).join(' ')}）、止めた方法と時刻（始め・終わり。空と0は止める処理が動いていない）${JSON.stringify(froze)}、今 ${Date.now()}`)
  })
  assert.equal((await state(reader)).problem, 'TakeOver(NoAnswer)')
  await stuck.end
  // 止まっている間に溜まった古い頼みでは、手放さない
  for (let count = 0; count < 20; count++) {
    assert.ok(await tryType(writer, '後'), '前のタブが書けなくなった')
    await writer.waitForTimeout(50)
  }
  await saved(writer)
  assert.equal((await state(reader)).access, 'read-only')
}, ['isolatedTab'])

await check('頼んだタブがすぐに閉じても、前のタブは書き続けられる', async (work) => {
  const writer = await open(context, url, { work })
  await saved(writer)
  let returned = 0
  let whole = ''
  for (let round = 0; round < 40; round++) {
    // 前の回の頼みが遅れて届き、渡している間は断られる。断られた字は、文に入らない
    while (!(await tryType(writer, '字'))) await until(writer, 'writing')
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
  assert.ok(await tryType(writer, '末'))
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
}, ['crash'])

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
}, ['quota'])

await chromium('保存の機能が無いページでは、開けないと知らせる', async (work) => {
  const page = await open(context, `http://insecure.test:${port}`, { work })
  const { access, problem } = await state(page)
  assert.equal(access, 'stopped')
  assert.match(problem, /^Stopped\(Unsupported\(/)
  assert.equal(await tryType(page, '×'), false)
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
  assert.ok(await tryType(page, 'も書ける'))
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

// 壊す前に、書いていたページをどう離れるか。Safari は、同じタブで別のページへ移っても、前のページの裏の処理が置き場を放さない（#281）
const LEAVE = {
  同じタブで別のページへ移ってから: {
    leave: async (opened) => {
      await opened.goto(`${url}/worker.js`)
      return opened
    },
    known: { safari: { issue: '#281', like: /InvalidStateError[^\n]*（[ab] [^）]*、50回目）/ } },
  },
  タブを閉じてから: {
    leave: async (opened) => {
      await opened.close()
      const page = await context.newPage()
      await page.goto(`${url}/worker.js`)
      return page
    },
  },
}
for (const [how, { leave, known }] of Object.entries(LEAVE)) {
  await check(`壊れたファイルは、上書きせずに知らせる（${how}壊す）`, async (work) => {
    const opened = await open(context, url, { work })
    await type(opened, '大事な文')
    await saved(opened)
    const page = await leave(opened)
    const damage = async (byte) =>
      page.evaluate(
        async ([work, byte]) => {
          const root = await navigator.storage.getDirectory()
          const directory = await (await root.getDirectoryHandle('works')).getDirectoryHandle(work)
          const sizes = []
          let stage = ''
          for (let tries = 0; ; tries++) {
            try {
              sizes.length = 0
              for (const name of ['a', 'b']) {
                stage = `${name} を開く`
                const file = await directory.getFileHandle(name)
                stage = `${name} の大きさ`
                const { size } = await file.getFile()
                sizes.push(size)
                if (!size || byte === undefined) continue
                stage = `${name} に書く`
                if (file.createWritable) {
                  const stream = await file.createWritable({ keepExistingData: true })
                  await stream.write({ type: 'write', position: 5, data: new Uint8Array([byte]) })
                  await stream.close()
                } else {
                  // Safari は、ページの側からは書けない。裏の処理（Worker）から、同期の書き口で書く
                  const source = `onmessage = async ({ data }) => {
                    try {
                      const handle = await data.file.createSyncAccessHandle()
                      handle.write(new Uint8Array([data.byte]), { at: 5 })
                      handle.flush()
                      handle.close()
                      postMessage('ok')
                    } catch (error) {
                      postMessage('失敗 ' + error)
                    }
                  }`
                  const worker = new Worker(URL.createObjectURL(new Blob([source])))
                  const answer = new Promise((done, fail) => {
                    worker.onmessage = (event) => done(event.data)
                    worker.onerror = (event) => fail(new Error(event.message))
                  })
                  worker.postMessage({ file, byte })
                  const result = await answer
                  worker.terminate()
                  if (result !== 'ok') throw new Error(result)
                }
              }
              return sizes
            } catch (error) {
              // 前の裏の処理が置き場を放すまで待つ（Safari は、ページを離れたあと、放すのが少し遅れる）
              if (tries >= 50 || !['InvalidStateError', 'NoModificationAllowedError'].includes(error.name))
                throw new Error(`${error.name}：${error.message}（${stage}、${tries}回目）`)
              await new Promise((done) => setTimeout(done, 100))
            }
          }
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
  }, [], known)
}

// --- 本棚：端末にある作品の一覧 ---

/** 試験ごとに、空のプロフィールで開き直す。ほかの試験が作った作品が、一覧に混ざらないように。 */
const alone = (name, run, only = false, needs = []) =>
  only && engine !== 'chromium'
    ? undefined
    : suite.check(
        name,
        async () => {
          const own = await profile()
          const ctx = await launch(own.path, args)
          try {
            return await run(ctx, `w${works++}`)
          } finally {
            await ctx.close().catch(() => {})
            await own.remove()
          }
        },
        { needs },
      )
const chromiumAlone = (name, run, needs) => alone(name, run, true, needs)

/** どのタブも閉じてから、置き場を直接さわるためのページ。 */
const bare = async (ctx) => {
  const page = await ctx.newPage()
  await page.goto(`${url}/worker.js`)
  return page
}

const onlyNames = (rows) => rows.map((row) => row.name).sort()

await alone('2つのタブで別々の作品を書いても、どちらの題名と字数も一覧に残る', async (ctx) => {
  const [a, b] = await Promise.all([openShelf(ctx, url, { work: 'wa' }), openShelf(ctx, url, { work: 'wb' })])
  await Promise.all([type(a, 'あいう'), type(b, 'かきくけ')])
  await Promise.all([setTitle(a, 'いち'), setTitle(b, 'に')])
  await Promise.all([saved(a), saved(b)])
  await Promise.all([mirror(a, 'wa'), mirror(b, 'wb')])
  const both = (rows) => {
    const [x, y] = ['wa', 'wb'].map((name) => rows.find((row) => row.name === name))
    return rows.length === 2 && x?.title === 'いち' && x.count === 3 && y?.title === 'に' && y.count === 4
  }
  // どちらのタブにも映る
  await Promise.all([a, b].map((page) => untilRows(page, both)))
  // 閉じて開き直しても残る
  for (const page of [a, b]) await page.waitForFunction(() => window.app.shelf_state()[1])
  await Promise.all([a.close(), b.close()])
  const again = await openShelf(ctx, url)
  const rows = await untilRows(again, both)
  assert.ok(rows.every((row) => row.changed > 0 && !row.missing))
})

await alone('同じ作品のタブが替わっても、題名と字数の写しが食い違わない', async (ctx) => {
  const first = await openShelf(ctx, url, { work: 'wa' })
  await type(first, 'あいう')
  await saved(first)
  await mirror(first, 'wa')
  const second = await openShelf(ctx, url, { work: 'wa' })
  assert.equal((await state(second)).access, 'read-only')
  // 読むだけのタブは写さない
  assert.equal(await second.evaluate(() => window.app.shelf_mirror('wa', true, true)), false)
  await first.close()
  await takeOver(second)
  await until(second, 'writing')
  await type(second, 'えお')
  await setTitle(second, '題')
  await saved(second)
  await mirror(second, 'wa')
  const rows = await untilRows(second, (rows) => rows[0]?.count === 5 && rows[0].title === '題')
  assert.equal(rows.length, 1)
})

await alone('本棚の記録が無くなっても、端末にある作品が一覧に戻る。今の dev のページで書いた作品も出る', async (ctx) => {
  // 本棚を持たない、今のページと同じ使い方
  const old = await open(ctx, url, { work: 'work' })
  await type(old, '昔の文')
  await saved(old)
  await old.close()
  const first = await openShelf(ctx, url)
  const [legacy] = await untilRows(first, (rows) => rows.some((row) => row.name === 'work'))
  assert.deepEqual([legacy.title, legacy.count, legacy.missing], ['', 3, false])
  assert.ok(legacy.changed > 0, '時刻はファイルの更新時刻から取る')
  assert.ok(legacy.opened == null)
  await first.close()

  // 作品を2つ足してから、本棚の記録を消す
  for (const [work, title, words] of [['wb', '吾輩', 'は猫である'], ['wc', '坊っちゃん', '親譲りの無鉄砲で']]) {
    const page = await openShelf(ctx, url, { work })
    await type(page, words)
    await setTitle(page, title)
    await saved(page)
    await mirror(page, work)
    await page.waitForFunction(() => window.app.shelf_state()[1])
    await page.close()
  }
  const other = await bare(ctx)
  await other.evaluate(async () => (await navigator.storage.getDirectory()).removeEntry('shelf', { recursive: true }))
  assert.equal(await files(other, 'shelf', ''), null)

  const again = await openShelf(ctx, url)
  const rows = await untilRows(again, (rows) => rows.length === 3 && rows.every((row) => row.name === 'work' || row.title))
  assert.deepEqual(onlyNames(rows), ['wb', 'wc', 'work'])
  const by = Object.fromEntries(rows.map((row) => [row.name, row]))
  assert.deepEqual([by.wb.title, by.wb.count, by.wc.title, by.wc.count], ['吾輩', 5, '坊っちゃん', 8])
  assert.equal(by.work.count, 3)
})

await alone('照らし合わせは、空のフォルダに何も作らず、中身の無い作品を足さない', async (ctx) => {
  const page = await bare(ctx)
  await page.evaluate(async () => {
    const works = await (await navigator.storage.getDirectory()).getDirectoryHandle('works', { create: true })
    await works.getDirectoryHandle('empty', { create: true })
    const half = await works.getDirectoryHandle('half', { create: true })
    await half.getFileHandle('a', { create: true })
    await works.getDirectoryHandle('Bad-Name', { create: true })
  })
  const shelf = await openShelf(ctx, url)
  await untilRows(shelf, () => true)
  await shelf.waitForTimeout(500)
  assert.deepEqual(await shelfRows(shelf), [])
  assert.deepEqual(await folders(shelf), ['Bad-Name', 'empty', 'half'])
  assert.deepEqual(await files(shelf, 'empty'), {})
  assert.deepEqual(await files(shelf, 'half'), { a: 0 })
  assert.deepEqual(await files(shelf, 'Bad-Name'), {})
})

await alone('フォルダの無い作品は「端末に無い」と印が付き、一覧から消えない', async (ctx) => {
  const page = await openShelf(ctx, url, { work: 'wa' })
  await type(page, 'あ')
  await saved(page)
  await mirror(page, 'wa')
  await page.waitForFunction(() => window.app.shelf_state()[1])
  await page.close()
  const other = await bare(ctx)
  await other.evaluate(async () => (await (await navigator.storage.getDirectory()).getDirectoryHandle('works')).removeEntry('wa', { recursive: true }))
  const shelf = await openShelf(ctx, url)
  const [row] = await untilRows(shelf, (rows) => rows[0]?.missing)
  assert.equal(row.name, 'wa')
  await shelf.waitForTimeout(300)
  assert.equal((await shelfRows(shelf)).length, 1)
  assert.deepEqual(await folders(shelf), [])
})

/** 作品を1つ作って本棚に写し、ゴミ箱に入れる。作品を閉じた、本棚だけのページを返す。 */
const trashed = async (ctx, work, words = 'ゴミ箱の文') => {
  const writer = await openShelf(ctx, url, { work })
  await type(writer, words)
  await saved(writer)
  await mirror(writer, work)
  assert.equal(await shelfDo(writer, 'trash', work), 'ok')
  await untilRows(writer, (rows) => rows.every((row) => row.name !== work))
  await writer.waitForFunction(() => window.app.shelf_state()[1])
  await writer.close()
  const page = await openShelf(ctx, url)
  await untilRows(page, (rows) => rows.some((row) => row.name === work), { trash: true })
  return page
}

await alone('ゴミ箱に入れても戻しても、作品のファイルは変わらない', async (ctx) => {
  const page = await openShelf(ctx, url, { work: 'wa' })
  await type(page, '残る文')
  await saved(page)
  await mirror(page, 'wa')
  const before = await files(page, 'wa')
  await shelfDo(page, 'trash', 'wa')
  await untilRows(page, (rows) => rows.length === 0)
  await shelfDo(page, 'restore', 'wa')
  await untilRows(page, (rows) => rows.length === 1)
  assert.deepEqual(await files(page, 'wa'), before)
  assert.equal(await text(page), '残る文')
})

await alone('完全に消すと、作品のフォルダが端末から無くなる。ほかの作品は残る', async (ctx) => {
  const other = await openShelf(ctx, url, { work: 'wy' })
  await type(other, '残す')
  await saved(other)
  await mirror(other, 'wy')
  await other.close()
  const page = await trashed(ctx, 'wx')
  assert.equal(await shelfDo(page, 'erase', 'wx'), 'ok')
  assert.equal(await outcome(page, 'wx'), 'Done')
  assert.equal(await files(page, 'wx'), null)
  assert.deepEqual(await folders(page), ['wy'])
  await untilRows(page, (rows) => rows.length === 0, { trash: true })
  assert.deepEqual(onlyNames(await shelfRows(page)), ['wy'])
  // 開き直しても、戻ってこない。節も無い
  await page.close()
  const again = await openShelf(ctx, url)
  await untilRows(again, (rows) => rows.length === 1)
  await again.waitForTimeout(300)
  assert.deepEqual(await shelfRows(again, true), [])
  assert.deepEqual(await folders(again), ['wy'])
})

await alone('ゴミ箱に無い作品は、完全に消せない', async (ctx) => {
  const page = await openShelf(ctx, url, { work: 'wa' })
  await type(page, 'あ')
  await saved(page)
  await mirror(page, 'wa')
  assert.equal(await shelfDo(page, 'erase', 'wa'), 'NotTrashed')
  assert.equal(await shelfDo(page, 'erase', 'nothing'), 'Missing')
  assert.equal(await shelfDo(page, 'erase', '../x'), 'Name')
  assert.ok(await files(page, 'wa'))
})

await alone('別のタブで開いている作品は、完全に消えない。閉じたら消せる', async (ctx) => {
  const open = await openShelf(ctx, url, { work: 'wz' })
  await type(open, '開いている')
  await saved(open)
  await mirror(open, 'wz')
  const shelf = await openShelf(ctx, url)
  await untilRows(shelf, (rows) => rows.some((row) => row.name === 'wz'))
  assert.equal(await shelfDo(shelf, 'trash', 'wz'), 'ok')
  const before = await files(shelf, 'wz')
  assert.equal(await shelfDo(shelf, 'erase', 'wz'), 'ok')
  assert.equal(await outcome(shelf, 'wz'), 'Busy')
  // 何も消えていない。節も、ゴミ箱に残っている
  assert.deepEqual(await files(shelf, 'wz'), before)
  await untilRows(shelf, (rows) => rows.length === 1, { trash: true })
  assert.equal(await text(open), '開いている')
  assert.equal((await state(open)).access, 'writing')
  assert.ok(await tryType(open, 'まだ書ける'))
  await saved(open)

  await open.close()
  for (let wait = 0; ; wait++) {
    assert.ok(wait < 40, '閉じても消せない')
    await shelfDo(shelf, 'erase', 'wz')
    if ((await outcome(shelf, 'wz')) === 'Done') break
    await shelf.waitForTimeout(100)
  }
  assert.equal(await files(shelf, 'wz'), null)
  await untilRows(shelf, (rows) => rows.length === 0, { trash: true })
})

await alone('消している途中に別のタブが戻そうとしても、消し終えるまで本棚に書く権利を渡さない', async (ctx) => {
  const eraser = await trashed(ctx, 'wx', '消す文')
  const restorer = await openShelf(ctx, url)
  assert.equal((await shelfState(restorer)).access, 'read-only')
  await untilRows(restorer, (rows) => rows.some((row) => row.name === 'wx'), { trash: true })
  // フォルダを消すのを1つごとに1秒遅らせて、すき間を広げる
  await eraser.evaluate(() => {
    const removeEntry = FileSystemDirectoryHandle.prototype.removeEntry
    FileSystemDirectoryHandle.prototype.removeEntry = function (name, options) {
      return new Promise((done) => setTimeout(done, 1000)).then(() => removeEntry.call(this, name, options))
    }
  })
  assert.equal(await shelfDo(eraser, 'erase', 'wx'), 'ok')
  // 消している間に、別のタブが戻す。書く権利を頼むので、消すタブに頼みが届く
  assert.equal(await shelfDo(restorer, 'restore', 'wx'), 'ok')
  // 戻すタブが書けるようになった時点で、フォルダはもう無い
  const folderThen = await restorer.evaluate(async () => {
    const sleep = (ms) => new Promise((done) => setTimeout(done, ms))
    const works = await (await navigator.storage.getDirectory()).getDirectoryHandle('works')
    for (;;) {
      if (window.app.shelf_state()[0] === 'writing') {
        try {
          await works.getDirectoryHandle('wx')
          return true
        } catch (error) {
          if (error.name === 'NotFoundError') return false
          throw error
        }
      }
      await sleep(5)
    }
  })
  assert.equal(folderThen, false, '消し終えないうちに、書く権利を渡した')
  assert.equal(await outcome(eraser, 'wx'), 'Done')
  await restorer.waitForFunction(() => window.app.shelf_state()[1], null, { timeout: 15_000 })
  // 終わったとき、「一覧にあってフォルダもある」か「どこにも無くてフォルダも無い」のどちらか
  const listed = [...(await shelfRows(restorer)), ...(await shelfRows(restorer, true))].some((row) => row.name === 'wx')
  const present = (await folders(restorer)).includes('wx')
  assert.equal(listed, present, `一覧にある：${listed}、フォルダがある：${present}`)
  // 別のタブで開き直しても、同じ
  const again = await openShelf(ctx, url)
  await again.waitForTimeout(500)
  const after = [...(await shelfRows(again)), ...(await shelfRows(again, true))].some((row) => row.name === 'wx')
  assert.equal(after, (await folders(again)).includes('wx'))
})

await alone('読むだけで開いているタブの作品が消えたら、そのタブで書こうとしても、新しい作品にならずに知らせる', async (ctx) => {
  const writer = await openShelf(ctx, url, { work: 'wx' })
  await type(writer, '消される前の文')
  await saved(writer)
  await mirror(writer, 'wx')
  assert.equal(await shelfDo(writer, 'trash', 'wx'), 'ok')
  await writer.waitForFunction(() => window.app.shelf_state()[1])
  // 同じ作品を、読むだけで開く。鍵は持たない
  const reader = await open(ctx, url, { work: 'wx' })
  assert.equal((await state(reader)).access, 'read-only')
  await writer.close()
  const shelf = await openShelf(ctx, url)
  await untilRows(shelf, (rows) => rows.some((row) => row.name === 'wx'), { trash: true })
  assert.equal(await shelfDo(shelf, 'erase', 'wx'), 'ok')
  assert.equal(await outcome(shelf, 'wx'), 'Done')
  assert.equal(await files(shelf, 'wx'), null)

  // 「このタブで書く」。消えたことを知らせて止まり、画面の本文は残る
  await takeOver(reader)
  await until(reader, 'stopped')
  assert.match((await state(reader)).problem, /Gone/)
  assert.equal(await text(reader), '消される前の文')
  assert.equal(await tryType(reader, '新しい文'), false)

  // 新しい作品としては始まらず、一覧にも出ない
  await shelfDo(shelf, 'reconcile')
  await shelf.waitForTimeout(500)
  assert.deepEqual(await shelfRows(shelf), [])
  assert.deepEqual(await shelfRows(shelf, true), [])
  const left = await files(shelf, 'wx')
  assert.ok(left === null || Object.values(left).every((size) => size === 0), '中身のあるファイルが残っている')
})

await chromiumAlone('消す途中で強制終了しても、作品は新しく現れず、もう一度消せる', async (ctx) => {
  const first = await trashed(ctx, 'wx', '消す文')
  const sizes = await files(first, 'wx')
  assert.deepEqual(Object.keys(sizes).sort(), ['a', 'b'])
  // 1つめのファイルを消したところで止め、そのまま落とす
  await first.evaluate(() => {
    const removeEntry = FileSystemDirectoryHandle.prototype.removeEntry
    FileSystemDirectoryHandle.prototype.removeEntry = function (name, options) {
      return name === 'b' ? new Promise(() => {}) : removeEntry.call(this, name, options)
    }
  })
  assert.equal(await shelfDo(first, 'erase', 'wx'), 'ok')
  for (let wait = 0; (await files(first, 'wx'))?.a !== undefined; wait++) {
    assert.ok(wait < 100, '消し始めない')
    await first.waitForTimeout(50)
  }
  const half = await files(first, 'wx')
  assert.deepEqual(Object.keys(half), ['b'])
  const cdp = await ctx.newCDPSession(first)
  const crashed = first.waitForEvent('crash')
  cdp.send('Page.crash').catch(() => {})
  await crashed
  await first.close()

  const again = await openShelf(ctx, url)
  // 節は残っていて、新しい作品としては一覧に出ない
  await untilRows(again, (rows) => rows.length === 1, { trash: true })
  await again.waitForTimeout(500)
  assert.deepEqual(await shelfRows(again), [])
  assert.deepEqual(await files(again, 'wx'), half, '照らし合わせでは、フォルダに触らない')
  assert.equal(await shelfDo(again, 'erase', 'wx'), 'ok')
  assert.equal(await outcome(again, 'wx'), 'Done')
  assert.equal(await files(again, 'wx'), null)
  await untilRows(again, (rows) => rows.length === 0, { trash: true })
}, ['crash'])

await chromiumAlone('節だけが残ってフォルダが無くても、もう一度消して節を消せる', async (ctx) => {
  const page = await trashed(ctx, 'wx')
  const other = await bare(ctx)
  await other.evaluate(async () => (await (await navigator.storage.getDirectory()).getDirectoryHandle('works')).removeEntry('wx', { recursive: true }))
  await shelfDo(page, 'reconcile')
  await untilRows(page, (rows) => rows[0]?.missing, { trash: true })
  assert.equal(await shelfDo(page, 'erase', 'wx'), 'ok')
  assert.equal(await outcome(page, 'wx'), 'Done')
  await untilRows(page, (rows) => rows.length === 0, { trash: true })
})

/**
 * 壊れた本棚を作る：本棚の記録（a・b）の6字目を書き換える。
 * 前のタブの裏の処理は、タブを閉じたあとも少しの間、記録の書く手を持っている。
 * 書く手が離れるまで、上限つきで待つ（決まった時間は待たない）。上限を超えたら、そのときの状態を文にして落とす。
 */
const damageShelf = (page) =>
  page.evaluate(async () => {
    const limit = 10_000
    const started = performance.now()
    const directory = await (await navigator.storage.getDirectory()).getDirectoryHandle('shelf')
    let tries = 0
    for (const name of ['a', 'b']) {
      const file = await directory.getFileHandle(name)
      if (!(await file.getFile()).size) continue
      for (;;) {
        try {
          const stream = await file.createWritable({ keepExistingData: true })
          await stream.write({ type: 'write', position: 5, data: new Uint8Array([0xff]) })
          await stream.close()
          break
        } catch (error) {
          if (error.name !== 'NoModificationAllowedError' || performance.now() - started > limit)
            throw new Error(`${error.name}：${name} の書く手が${Math.round(performance.now() - started)}ms たっても離れない（${tries}回目）：${error.message}`)
          tries++
          await new Promise((done) => setTimeout(done, 20))
        }
      }
    }
  })

await alone('本棚の記録が壊れていたら、別の名前で残して作り直し、作品を一覧に戻す', async (ctx) => {
  const page = await openShelf(ctx, url, { work: 'wd' })
  await type(page, '大事な文')
  await setTitle(page, '題名')
  await saved(page)
  await mirror(page, 'wd')
  await page.waitForFunction(() => window.app.shelf_state()[1])
  await page.close()
  const other = await bare(ctx)
  const sizes = await files(other, 'shelf', '')
  assert.ok(sizes.a > 0 || sizes.b > 0)
  await damageShelf(other)
  const again = await openShelf(ctx, url)
  const [row] = await untilRows(again, (rows) => rows.length === 1 && rows[0].title === '題名')
  assert.deepEqual([row.name, row.count], ['wd', 4])
  assert.equal((await shelfState(again)).problem, undefined)
  // 壊れたものは捨てずに、別の名前で残している
  const root = await other.evaluate(async () => {
    const names = []
    for await (const name of (await navigator.storage.getDirectory()).keys()) names.push(name)
    return names.sort()
  })
  const kept = root.filter((name) => name.startsWith('shelf-damaged-'))
  assert.equal(kept.length, 1, root.join())
  assert.deepEqual(await files(other, kept[0], ''), sizes)
  // 作品は、そのまま
  assert.equal(await text(await open(ctx, url, { work: 'wd' })), '大事な文')
})

await alone('本棚を何度壊しても、壊れた本棚の写しは新しい1つだけ残る', async (ctx) => {
  const first = await openShelf(ctx, url, { work: 'wd' })
  await type(first, '大事な文')
  await setTitle(first, '題名')
  await saved(first)
  await mirror(first, 'wd')
  await first.waitForFunction(() => window.app.shelf_state()[1])
  await first.close()
  const other = await bare(ctx)
  const kept = async () => {
    const names = await other.evaluate(async () => {
      const names = []
      for await (const name of (await navigator.storage.getDirectory()).keys()) names.push(name)
      return names.sort()
    })
    return names.filter((name) => name.startsWith('shelf-damaged-'))
  }
  const names = []
  for (let round = 0; round < 3; round++) {
    assert.ok((await files(other, 'shelf', '')).a > 0 || (await files(other, 'shelf', '')).b > 0)
    const sizes = await files(other, 'shelf', '')
    await damageShelf(other)
    const again = await openShelf(ctx, url)
    await untilRows(again, (rows) => rows.length === 1 && rows[0].title === '題名')
    await again.waitForFunction(() => window.app.shelf_state()[1])
    const found = await kept()
    assert.equal(found.length, 1, found.join())
    // 新しい写しだけが残る。中身は、今壊したもの
    assert.ok(!names.includes(found[0]), `前の写しが残っている：${found[0]}`)
    assert.deepEqual(await files(other, found[0], ''), sizes)
    names.push(found[0])
    assert.equal((await shelfState(again)).problem, undefined)
    await again.close()
    // 時刻の名前が重ならないように待つ
    await other.waitForTimeout(5)
  }
  assert.equal(await text(await open(ctx, url, { work: 'wd' })), '大事な文')
})

await alone('書く権利が移らなければ、変更は列に残り、次に用事ができたときに頼み直す', async (ctx) => {
  const fault = (page, value) => page.evaluate((value) => new BroadcastChannel('faults').postMessage(value), value)
  // 1つめのタブの本棚は、ときどき保存できない裏の処理で動かす
  const one = await openShelf(ctx, url, { work: 'wq', 'shelf-worker': './faulty-worker.js' })
  await type(one, '一つめ')
  await saved(one)
  await mirror(one, 'wq')
  await one.waitForFunction(() => window.app.shelf_state()[1])
  await fault(one, 1)
  await setTitle(one, '後の題')
  await saved(one)
  await mirror(one, 'wq')
  await one.waitForFunction(() => window.app.shelf_state()[2])

  // 2つめのタブは、書く権利を頼んでも渡されない。利用者には知らせない
  const two = await openShelf(ctx, url, { work: 'wr' })
  await type(two, '二つめ')
  await saved(two)
  await mirror(two, 'wr')
  await two.waitForFunction(() => window.app.shelf_state()[0] === 'read-only', null, { timeout: 15_000 })
  assert.deepEqual(await shelfState(two), { access: 'read-only', saved: false, problem: undefined, loaded: true })
  // 列に残った変更も、一覧に映る
  await untilRows(two, (rows) => rows.some((row) => row.name === 'wr'))

  // 保存できるようになると、1つめが書いたものが2つめにも届く
  await fault(one, 0)
  await untilRows(two, (rows) => rows.some((row) => row.title === '後の題'))
  assert.equal((await shelfState(two)).saved, false)

  // 次に用事ができたとき、頼み直して、ためてあった分も書く
  await mirror(two, 'wr', true, true)
  await two.waitForFunction(() => window.app.shelf_state()[0] === 'writing' && window.app.shelf_state()[1], null, { timeout: 15_000 })
  await Promise.all([one.close(), two.close()])
  const again = await openShelf(ctx, url)
  const rows = await untilRows(again, (rows) => rows.length === 2)
  assert.deepEqual(rows.map((row) => [row.name, row.title, row.count]).sort(), [
    ['wq', '後の題', 3],
    ['wr', '', 3],
  ])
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
  assert.equal(await decode([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d]), null, '画像（NUL を含む）は、Shift_JIS で読めても文字にしない')
})

await context.close()
await place.remove()
suite.finish()

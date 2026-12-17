// WebDriver の環境で、ページの頭に差し込む台本（#248）。配る側（試験のサーバー）が `/__check/collect.js` として返す。
//
// Playwright では `page.on('pageerror')`・`page.on('console')`・`framenavigated`・試験用のクリップボードに当たるものを、
// WebDriver はページに渡す手段が無い。ページが読み込まれる前に動く台本で貯め、試験の道具が操作のたびに受け取る（webdriver.mjs の `drain`）。
// 台本の本文は関数で書き、文字にして配る。

/** ページの中で動く。ほかのどの台本より前に読まれる。 */
function collect() {
  const events = (window.__events = [])
  const text = (value) => {
    try {
      return String(value)
    } catch {
      return Object.prototype.toString.call(value)
    }
  }

  // --- エラーとコンソール ---
  addEventListener('error', (event) => events.push(['pageerror', event.error ? text(event.error) : text(event.message)]))
  // 失敗した Promise に、少しあとで受け口が付くことがある（アプリの裏の処理を待つ側が、次の周回で付ける）。
  // Chromium はそれを「受けていない失敗」に数えないので、受け口が付かないまま少し経ったものだけを数える
  const loose = new Set()
  addEventListener('unhandledrejection', (event) => {
    loose.add(event.promise)
    setTimeout(() => {
      if (loose.delete(event.promise)) events.push(['pageerror', text(event.reason)])
    }, 300)
  })
  addEventListener('rejectionhandled', (event) => loose.delete(event.promise))
  const original = console.error.bind(console)
  console.error = (...args) => {
    events.push(['console', 'error', args.map(text).join(' ')])
    original(...args)
  }

  // 裏の処理（Worker）の失敗は、ページのエラーに数えない（Playwright の `pageerror` にも入らない）。
  // 受けた側が `preventDefault` すると、ページの `error` へ伝わらない。受け口はアプリが別に持つので、アプリの処理は変わらない
  const Original = window.Worker
  window.Worker = class extends Original {
    constructor(...args) {
      super(...args)
      this.addEventListener('error', (event) => event.preventDefault())
    }
  }

  // 合成した変換（synthetic.mjs）が終わる場面。ブラウザは、変換の途中でどこかを押すと、そのときの字で確定して変換を終える。
  // 押した処理がすんでから終える（アプリが先に変換の字を確定していれば、二重に入らない）。
  // 焦点が外れたときは終えない：アプリは、渡す途中などで自分で入力欄の焦点を外すが、Chromium の変換は、そのあとも続く
  addEventListener(
    'pointerdown',
    () =>
      setTimeout(() => {
        const ime = window.__ime
        if (!ime?.composing) return
        ime.composing = false
        ime.field.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, composed: true, data: ime.text ?? '' }))
      }, 0),
    true,
  )

  // --- 窓の焦点と見えているか ---
  // Playwright は、どのページも「焦点があり、見えている」ことにして動かす。WebDriver の窓は、ほかの窓へ移ったり、重なったりすると、
  // 焦点を失い、見えない扱いになる。アプリは、焦点を失うと題名の欄を閉じるなどの動きをするので、Playwright と同じに、いつも焦点があり、
  // 見えていることにする。試験が `visibilityState` を自分で替える場合（隠れたときの動き）は、それが先に効く。
  for (const type of ['blur', 'focus']) addEventListener(type, (event) => event.target === window && event.stopImmediatePropagation(), true)
  document.addEventListener('visibilitychange', (event) => event.isTrusted && event.stopImmediatePropagation(), true)
  Object.defineProperty(Document.prototype, 'visibilityState', { get: () => 'visible', configurable: true })
  Object.defineProperty(Document.prototype, 'hidden', { get: () => false, configurable: true })
  Document.prototype.hasFocus = () => true

  // --- 動きを減らす設定 ---
  // Playwright は、指定が無ければ「動きを減らす」を求めない。GitHub の macOS の機械は、OS の設定が「減らす」のことがあり（診断：diag-safari.mjs）、
  // そのままだと動きの試験が「減らす」で動く。明暗や「減らす」を指定する試験は、webdriver.mjs の `mediaPatch` が、この上に重ねる
  const realMedia = (window.__matchMedia ??= window.matchMedia.bind(window))
  window.matchMedia = (query) => {
    const list = realMedia(query)
    if (!/\(\s*prefers-reduced-motion\s*:\s*reduce\s*\)/.test(query)) return list
    return new Proxy(list, { get: (target, name) => (name === 'matches' ? false : typeof target[name] === 'function' ? target[name].bind(target) : target[name]) })
  }

  // --- ページの移り変わり（`framenavigated`） ---
  // 前のページが知らせる前に次のページへ移ることがあるので、sessionStorage に貯めて、次のページが読めるようにする
  const nav = (url) => {
    try {
      const list = JSON.parse(sessionStorage.getItem('__check_nav') || '[]')
      list.push(url)
      sessionStorage.setItem('__check_nav', JSON.stringify(list))
    } catch {
      events.push(['nav', url])
    }
  }
  nav(location.href)
  for (const name of ['pushState', 'replaceState']) {
    const call = history[name].bind(history)
    history[name] = (...args) => {
      const result = call(...args)
      nav(location.href)
      return result
    }
  }
  addEventListener('popstate', () => nav(location.href))
  addEventListener('hashchange', () => nav(location.href))

  // --- 書き出し（`download`） ---
  // `<a download>` を押すと、Safari は保存してよいかを尋ねる。ファイルは作らず、名前と中身だけを知らせる。
  const blobs = new Map()
  const create = URL.createObjectURL.bind(URL)
  URL.createObjectURL = (object) => {
    const url = create(object)
    blobs.set(url, object)
    return url
  }
  addEventListener(
    'click',
    (event) => {
      const link = event.target instanceof Element ? event.target.closest('a[download]') : null
      const blob = link && blobs.get(link.href)
      if (!blob) return
      event.preventDefault()
      const name = link.download
      blob.arrayBuffer().then((buffer) => {
        const bytes = new Uint8Array(buffer)
        let binary = ''
        for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000))
        events.push(['download', name, btoa(binary)])
      })
    },
    true,
  )

  // --- 試験用のクリップボード ---
  // Safari のクリップボードは、人の操作の中でしか読み書きできない。WebDriver から送ったものがそう扱われるとは限らないので、
  // ページの中だけで読み書きできるものに替える。本物のクリップボードとの受け渡しは、Chromium の試験で見る。
  const store = (window.__clipboard = { text: '', items: [] })
  const clipboard = {
    readText: async () => store.text,
    writeText: async (value) => {
      store.text = text(value)
      store.items = []
    },
    read: async () => {
      if (store.items.length) return store.items
      return store.text ? [new ClipboardItem({ 'text/plain': new Blob([store.text], { type: 'text/plain' }) })] : []
    },
    write: async (items) => {
      store.items = [...items]
      const first = items[0]
      store.text = first?.types.includes('text/plain') ? await (await first.getType('text/plain')).text() : ''
    },
    addEventListener() {},
    removeEventListener() {},
    dispatchEvent: () => false,
  }
  Object.defineProperty(navigator, 'clipboard', { value: clipboard, configurable: true })

  // --- safaridriver の道具の不具合を直す ---
  // Shift を押したまま矢印や Home・End・PageUp・PageDown・F10 を送ると、`keydown` の `key` が古い Mac の字（下矢印なら `\u001f`、
  // PageDown は `Unidentified`）になって届く。本物のキーボードでは起きない。`code` と `keyCode` は正しい（#248 の調べで確認）ので、
  // 道具の側の誤りとして、ページが読む前に `key` を直す。
  const KEY_CODES = {
    8: 'Backspace',
    9: 'Tab',
    13: 'Enter',
    27: 'Escape',
    33: 'PageUp',
    34: 'PageDown',
    35: 'End',
    36: 'Home',
    37: 'ArrowLeft',
    38: 'ArrowUp',
    39: 'ArrowRight',
    40: 'ArrowDown',
    46: 'Delete',
    121: 'F10',
  }
  const fix = (event) => {
    const { key } = event
    if (typeof key !== 'string') return
    const broken = key === 'Unidentified' || (key.length === 1 && (key.charCodeAt(0) < 0x20 || key.charCodeAt(0) === 0x7f || (key.charCodeAt(0) >= 0xf700 && key.charCodeAt(0) <= 0xf8ff)))
    const name = KEY_CODES[event.keyCode]
    if (!broken || !name) return
    Object.defineProperty(event, 'key', { value: name, configurable: true })
    events.push(['keyfix', name])
  }
  for (const type of ['keydown', 'keyup', 'keypress']) addEventListener(type, fix, true)
}

export const collectScript = `(${collect})()`

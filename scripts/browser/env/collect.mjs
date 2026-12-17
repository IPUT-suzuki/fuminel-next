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
  addEventListener('unhandledrejection', (event) => events.push(['pageerror', text(event.reason)]))
  const original = console.error.bind(console)
  console.error = (...args) => {
    events.push(['console', 'error', args.map(text).join(' ')])
    original(...args)
  }

  // --- ページの移り変わり（`framenavigated`） ---
  events.push(['nav', location.href])
  for (const name of ['pushState', 'replaceState']) {
    const call = history[name].bind(history)
    history[name] = (...args) => {
      const result = call(...args)
      events.push(['nav', location.href])
      return result
    }
  }
  addEventListener('popstate', () => events.push(['nav', location.href]))
  addEventListener('hashchange', () => events.push(['nav', location.href]))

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
  // Shift を押したまま矢印やそのほかの特別なキーを送ると、`keydown` の `key` が古い Mac の字（下矢印なら `\u001f`）になって届く。
  // 本物のキーボードでは起きない。`keyCode` は正しいので、道具の側の誤りとして `key` と `code` を直す（#248）。
  const KEY_CODES = {
    8: ['Backspace', 'Backspace'],
    9: ['Tab', 'Tab'],
    13: ['Enter', 'Enter'],
    27: ['Escape', 'Escape'],
    33: ['PageUp', 'PageUp'],
    34: ['PageDown', 'PageDown'],
    35: ['End', 'End'],
    36: ['Home', 'Home'],
    37: ['ArrowLeft', 'ArrowLeft'],
    38: ['ArrowUp', 'ArrowUp'],
    39: ['ArrowRight', 'ArrowRight'],
    40: ['ArrowDown', 'ArrowDown'],
    46: ['Delete', 'Delete'],
  }
  const fix = (event) => {
    const { key } = event
    if (typeof key !== 'string' || key.length !== 1) return
    const code = key.charCodeAt(0)
    if (code >= 0x20 && code !== 0x7f && !(code >= 0xf700 && code <= 0xf8ff)) return
    const found = KEY_CODES[event.keyCode]
    if (!found) return
    Object.defineProperty(event, 'key', { value: found[0], configurable: true })
    if (!event.code) Object.defineProperty(event, 'code', { value: found[1], configurable: true })
    events.push(['keyfix', found[0]])
  }
  for (const type of ['keydown', 'keyup', 'keypress']) addEventListener(type, fix, true)
}

export const collectScript = `(${collect})()`

import init, * as app from './tategaki_web.js'
const status = document.getElementById('status')
try {
  const [font] = await Promise.all([
    fetch('./NotoSerifJP-Regular.otf').then((r) => {
      if (!r.ok) throw new Error(`フォントを読めません（${r.status}）`)
      return r.arrayBuffer()
    }),
    init(),
  ])
  app.start_app(new Uint8Array(font))
  window.tategaki = app
  status.remove()
} catch (error) {
  status.textContent = `開けませんでした：${error.message}`
  throw error
}

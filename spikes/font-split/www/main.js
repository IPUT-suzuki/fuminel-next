// ?whole=1     分ける前のフォントで描く（比べる相手）
// ?prepare=1   描く前に、文章に要る部品を頼む
import init, * as app from './font_split.js'
import { read } from './fonts.js'

const query = new URLSearchParams(location.search)
const bytes = async (url) => new Uint8Array(await (await fetch(url)).arrayBuffer())
const status = document.getElementById('status')
try {
  const whole = query.has('whole')
  const [serif, sans] = await Promise.all([
    whole ? bytes('./NotoSerifJP-Regular.otf') : read('CORE_FONT'),
    bytes('./NotoSansJPUI-Regular.otf'),
    init(),
  ])
  app.start(serif, sans, whole, query.has('prepare'))
  window.probe = () => JSON.parse(app.probe() || 'null')
  status.remove()
} catch (error) {
  status.textContent = `開けませんでした：${error.message}`
  throw error
}

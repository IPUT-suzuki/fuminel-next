// アドレスに ?viewport を付けたときだけ、画面の位置と高さの値を左下に出す。iPhone で画面がずれたとき、原因を見るためのもの。
// 本文や題名は出さない。押しても邪魔にならず、0.5秒ごとに書き換える。キーボードに隠れないよう、ブラウザが言う「見えている範囲」の左下に置く。

const number = (value) => (Number.isFinite(value) ? Math.round(value * 10) / 10 : '-')

export const show = (app) => {
  const panel = document.createElement('pre')
  panel.id = 'viewport-debug'
  const style = {
    position: 'fixed',
    left: '0',
    bottom: '0',
    margin: '0',
    padding: '2px 4px',
    zIndex: '3',
    pointerEvents: 'none',
    font: '10px/1.3 ui-monospace, monospace',
    color: '#0f0',
    background: 'rgb(0 0 0 / 70%)',
    whiteSpace: 'pre',
  }
  for (const [name, value] of Object.entries(style)) panel.style[name] = value
  document.body.append(panel)

  const lines = () => {
    const seen = window.visualViewport
    const canvas = document.querySelector('canvas')?.getBoundingClientRect()
    const field = document.querySelector('textarea')
    const focus = field && document.activeElement === field ? 'あり' : 'なし'
    const room = app.room()
    const [top, height] = room ? room.split(' ') : ['全面', '全面']
    return [
      `offsetTop ${number(seen?.offsetTop)}  height ${number(seen?.height)}  scale ${number(seen?.scale)}`,
      `innerHeight ${number(innerHeight)}  scrollY ${number(scrollY)}`,
      `canvas 上端 ${number(canvas?.top)}  高さ ${number(canvas?.height)}`,
      `入力欄 フォーカス ${focus}  inputmode ${field?.getAttribute('inputmode') ?? '-'}`,
      `画面 上端 ${top}  高さ ${height}`,
    ].join('\n')
  }
  const draw = () => {
    try {
      const seen = window.visualViewport
      const below = seen ? Math.max(0, innerHeight - seen.offsetTop - seen.height) : 0
      panel.style.bottom = `${below}px`
      panel.textContent = lines()
    } catch {
      // 画面が止まっているとき、値は読めない。次の回でまた試す
    }
  }
  draw()
  setInterval(draw, 500)
}

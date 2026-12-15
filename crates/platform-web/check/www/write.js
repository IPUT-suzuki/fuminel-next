// 「1、2、3、…」と打ち続ける。ときどき長い文を挟む。
const expected = (count) => `${count}${'長'.repeat(count % 40 ? 0 : 4000)}`

/** 開いたときに残っていた数を返す。1から順に、欠けずに並んでいなければエラーにする。 */
export const check = (app) => {
  const [access, , problem] = app.state()
  if (access !== 'writing') throw new Error(`書けない：${access} ${problem}`)
  const words = app.text().split('、')
  if (words.pop() !== '') throw new Error('最後の文が途中で切れている')
  const wrong = words.findIndex((word, index) => word !== expected(index + 1))
  if (wrong >= 0) throw new Error(`${wrong + 1}番目が違う：${words[wrong].slice(0, 20)}`)
  return words.length
}

/** 打つたびに保存し、保存済みになった数を saved に渡す。 */
export const write = (app, count, saved) => {
  window.changed = () => app.state()[1] && saved(count)
  const next = () => {
    count++
    app.type_text(`${expected(count)}、`)
    app.save_now()
    setTimeout(next, Math.random() * 12)
  }
  next()
}

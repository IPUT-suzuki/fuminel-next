// macOS のクラッシュの記録（.ips）から、落ちた理由と、落ちたスレッドの上のほうの関数を出す（#367）。
// 使い方：node scripts/browser/crash-report.mjs <.ips のファイル>…
// 先頭の1行が見出し、残りが本体（どちらも JSON）。本体の形が変わっても止まらないよう、無い項目は飛ばす。
import { readFileSync } from 'node:fs'

for (const file of process.argv.slice(2)) {
  console.log(`== ${file}`)
  try {
    const text = readFileSync(file, 'utf8')
    const body = JSON.parse(text.slice(text.indexOf('\n') + 1))
    const say = (name, value) => value !== undefined && console.log(`${name}: ${JSON.stringify(value)}`)
    say('プロセス', body.procName)
    say('起動', body.procLaunch)
    say('記録', body.captureTime)
    say('exception', body.exception)
    say('termination', body.termination)
    say('asi', body.asi)
    say('vmregioninfo', body.vmregion ?? body.vmRegionInfo)
    const thread = body.threads?.[body.faultingThread ?? 0]
    say('落ちたスレッド', thread && { name: thread.name, queue: thread.queue, triggered: thread.triggered })
    const images = body.usedImages ?? []
    for (const [i, frame] of (thread?.frames ?? []).slice(0, 20).entries()) {
      console.log(`  ${i} ${frame.symbol ?? '?'} (${images[frame.imageIndex]?.name ?? '?'} +${frame.imageOffset})`)
    }
  } catch (error) {
    console.log(`読めなかった：${error.message}`)
  }
}

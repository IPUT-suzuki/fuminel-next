// 裏の処理の入口。build.sh が作る storage-worker.js と同じ場所に置く。
import init from './storage-worker.js'

try {
  await init()
} catch (error) {
  // ここでの失敗は、Worker の error としては画面に届かない
  postMessage(['stopped', 'other', `保存の処理を読めない ${error}`])
}

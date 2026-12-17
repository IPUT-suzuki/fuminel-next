// 本棚の試験と写真に使う本（#219）。`window.fuminel.seed_shelf` に渡す。
//
// 新しい順に並べる。1冊目が今日、2冊目が昨日で、そこから離れていく。1冊目には文の続きと場面の名前がある。
// 作品のフォルダは作らないので、開くと空の作品として開く。
const DAY = 24 * 60 * 60 * 1000 * 1000

/** 1〜4冊目。書いたとおりの題名と字数。 */
const FIRST = [
  ['海辺の町', 84210],
  ['港の灯り', 12003],
  ['雨の降る駅で、来ないはずの手紙を待っていた', 3210],
  ['星の庭', 540],
]

/** 5冊目から。 */
const TITLES = [
  '夏の標本', '月を売る店', '辺境の港町に追放された元宮廷料理人', '今日も魚をさばいていたら竜になつかれました',
  '眠る都市の地図', '三番線の幽霊', '青い電話', '無人島で拾った', '宛名のない百通の手紙', '塩の道', '硝子の犬',
  '最後の授業', '夜の図書館', '遠い雷', 'わたしが魔王になるまでの七日間', '花と歯車', '砂の時計', '七階の住人',
  '北へ行く船', '窓辺の猫は何を見たか', '線香花火', '古い鍵', '終点のひとつ前', '水の記憶', '偽物の王女と本物の竜',
  '朝焼けの約束', '影踏み', '転校生は嘘をつく', '百年後の天気予報', 'つばめの帰る家', '紙の城', '空き地の王様',
  '真夜中の食堂車', '海鳴り', '雪の匂い', '言葉の薬屋',
]
const COUNTS = [61200, 8400, 150300, 22700, 4100, 96800, 1300, 33000, 540, 71200]

export const EXCERPT =
  '改札を抜けると、雨はもう上がっていた。待合室の長椅子には、誰かの傘が一本だけ残されている。「まだ来ないね」時計の針は、約束の時刻を少しだけ過ぎていた。'
export const PLACE = '待合室'

/**
 * 試験に使う40冊（新しい順）。`now` は1970年からのマイクロ秒。
 * `first` は1冊目（開いた本）が横書きか。`mixed` なら、2冊目からは縦書きと横書きの作品を交互にする（2冊目が横書き）。
 */
export const books = ({ now = Date.now() * 1000, mixed = false, first = false } = {}) =>
  [...FIRST, ...TITLES.map((title, k) => [title, COUNTS[k % 10] + k * 37])].map(([title, count], index) => ({
    title,
    count,
    // 1冊目は今日、2冊目は昨日。そこから日を離していき、前の年のものも出す
    changed: index === 0 ? now : now - index * index * DAY,
    excerpt: index === 0 ? EXCERPT : '',
    place: index === 0 ? PLACE : '',
    horizontal: index === 0 ? first : mixed && index % 2 === 1,
  }))

const LONG = '遠い港の古い灯台で、毎晩あかりをともし続けた見張り番と、一匹の猫と、海から届いた手紙のはなし、その後の物語'.slice(0, 50)

/** 端の本。字数・題名の長さが極端なもの。 */
export const edges = (now = Date.now() * 1000) => [
  { title: LONG, count: 12000, changed: now - 50 * DAY, excerpt: '', place: '', horizontal: false },
  { title: '', count: 800, changed: now - 51 * DAY, excerpt: '', place: '', horizontal: false },
  { title: '字のない作品', count: 0, changed: now - 52 * DAY, excerpt: '', place: '', horizontal: false },
  { title: '百万字の大作', count: 1000000, changed: now - 53 * DAY, excerpt: '', place: '', horizontal: false },
]

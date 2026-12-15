//! 3台以上の端末とサーバーが、でたらめな順に書き、切れ、落ち、まとめ直す試験。
//!
//! 回数は `SYNC_RUNS`、始めの種は `SYNC_SEED` で変える。失敗すると種が出るので、
//! `SYNC_SEED=<種> SYNC_RUNS=1` で同じことを繰り返せる。

mod support;

use std::panic::{AssertUnwindSafe, catch_unwind};

use support::{Random, device::Device, world::World};
use sync::{Record, ToServer};

#[derive(Clone, Copy, Debug, Default)]
struct Totals {
    runs: usize,
    records: usize,
    kept: usize,
    crashes: usize,
    lost: usize,
    relayed: usize,
    duplicates: usize,
    rejected: usize,
    compacted: usize,
    refused: usize,
    snapshots_sent: usize,
    attached: usize,
    skipped: usize,
    torn: usize,
    overlapped: usize,
    failed_saves: usize,
    rewound: usize,
    stopped: usize,
    conflicts: usize,
    held: usize,
    put_in_trash: usize,
    edited_in_trash: usize,
    anchors: usize,
}

fn run(world: &mut World, random: &mut Random, steps: usize) {
    // 回ごとに、つながりやすさと書く速さを変える
    let cut = [0, 1, 3][random.below(3)];
    let join = [10, 25, 60][random.below(3)];
    let crash = [0, 1, 2][random.below(3)];
    let write = [10, 20, 40][random.below(3)];
    let store = [3, 6, 12][random.below(3)];
    let actions = [
        write, 12, 12, 45, 60, store, crash, cut, join, 1, 5, 3, 20, 20, 20, 3,
    ];
    let total: usize = actions.iter().sum();
    // 長く離れている端末を1台決める。たまにしかつながらない
    let away = random.chance(60).then_some(0);
    // 時計を止めた回は、番号の使い回しをファイルだけで防げることを見る。
    // データが戻る回は、ファイルだけでは分からないので、時計も使う
    let rewinds = random.chance(25);
    if rewinds || random.chance(50) {
        (world.now, world.tick) = (1_800_000_000_000_000, 1_000_000);
    }
    for _ in 0..steps {
        world.now += world.tick;
        let device = random.below(world.devices.len());
        let mut chosen = random.below(total);
        let action = actions.iter().position(|weight| {
            let hit = chosen < *weight;
            chosen = chosen.wrapping_sub(if hit { 0 } else { *weight });
            hit
        });
        match action.expect("重みの合計より小さい") {
            0 => world.with(device, |device, ledger| device.act(random, ledger)),
            1 => world.devices[device].replica.seal(),
            2 => world.flush(device),
            3 => world.up(device),
            4 => world.down(device),
            5 => world.server.write(true),
            6 => world.crash(random.chance(30)),
            7 => world.cut(device),
            8 if Some(device) == away && random.chance(97) => world.cut(device),
            8 => world.connect(device),
            9 => {
                if rewinds && random.chance(30) && world.rewind(device) {
                    continue;
                }
                world.power_off(device, random);
            }
            10 => {
                let replica = &world.devices[device].replica;
                let floor = match random.below(3) {
                    0 => replica.number(),
                    1 => replica.usual_floor(),
                    _ => replica.number().saturating_sub(random.below(8) as u64),
                };
                world.compact(device, floor, random.chance(20));
            }
            12 => world.with(device, Device::start_save),
            13 if random.chance(5) => {
                world.with(device, |device, ledger| device.fail_save(random, ledger));
            }
            13 => world.with(device, Device::finish_save),
            14 => world.send(device),
            15 => world.copy(device),
            _ => {
                if let Some(link) = world.server.links.get_mut(&device) {
                    link.up.push_back(ToServer::Fetch);
                }
            }
        }
    }
}

fn one(seed: u64, steps: usize) -> Totals {
    let mut random = Random::new(seed);
    let mut world = World::new(3 + random.below(3));
    // 10回に1回は長く続け、記録とぶつかりを積み重ねる
    let steps = if seed.is_multiple_of(10) {
        steps * 10
    } else {
        steps
    };
    run(&mut world, &mut random, steps);
    let kept = world.check();
    let counts = world.server.counts;
    let sum = |count: fn(&Device) -> usize| world.devices.iter().map(count).sum();
    let opened = |sealed| Record::open(sealed).unwrap().batch.attached.len();
    Totals {
        runs: 1,
        records: world.server.archive.len(),
        kept,
        crashes: counts.crashes,
        lost: counts.lost,
        relayed: counts.relayed,
        duplicates: counts.duplicates,
        rejected: counts.rejected,
        compacted: counts.compacted,
        refused: counts.refused,
        snapshots_sent: counts.snapshots_sent,
        skipped: counts.skipped,
        overlapped: sum(|d| d.overlapped),
        failed_saves: sum(|d| d.failed_saves),
        rewound: world.rewound,
        stopped: world.stopped,
        attached: world.server.archive.iter().map(|(_, s)| opened(s)).sum(),
        torn: sum(|d| d.torn),
        conflicts: sum(|d| d.conflicts),
        held: sum(|d| d.held),
        put_in_trash: sum(|d| d.put_in_trash),
        edited_in_trash: sum(|d| d.edited_in_trash),
        anchors: sum(|d| d.anchors),
    }
}

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name).map_or(default, |value| value.parse().expect("数を入れる"))
}

#[test]
fn devices_agree_and_nothing_is_lost() {
    let runs = setting("SYNC_RUNS", 300);
    let first = setting("SYNC_SEED", 1);
    let steps = setting("SYNC_STEPS", 800) as usize;
    let threads = setting("SYNC_THREADS", 3);
    let work = |thread: u64| {
        let mut totals = Vec::new();
        for seed in (first + thread..first + runs).step_by(threads as usize) {
            match catch_unwind(AssertUnwindSafe(|| one(seed, steps))) {
                Ok(total) => totals.push(total),
                Err(_) => panic!("失敗した種：SYNC_SEED={seed} SYNC_RUNS=1 SYNC_STEPS={steps}"),
            }
        }
        totals
    };
    let totals: Vec<Totals> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|t| scope.spawn(move || work(t))).collect();
        let done = workers.into_iter().map(|worker| worker.join());
        done.flat_map(|done| done.expect("上に種が出ている"))
            .collect()
    });

    let mut all = Totals::default();
    macro_rules! add {
        ($($field:ident)*) => { $(all.$field = totals.iter().map(|t| t.$field).sum();)* };
    }
    add!(runs records kept crashes lost relayed duplicates rejected compacted refused
         snapshots_sent attached skipped torn overlapped failed_saves rewound stopped conflicts held put_in_trash edited_in_trash anchors);
    println!("{all:#?}");
    // 起こしたい場面が、どれも実際に起きたことを見る
    if runs >= 100 {
        for (name, count) in [
            ("消えた仮の記録", all.lost),
            ("ほかの端末が送り直した記録", all.relayed),
            ("重複", all.duplicates),
            ("古くて受けなかった記録", all.rejected),
            ("まとめ直し", all.compacted),
            ("受けなかったまとめ", all.refused),
            ("まとめから始めた端末", all.snapshots_sent),
            ("添えた中身", all.attached),
            ("断ったあと捨てた記録", all.skipped),
            ("途中で切れた保存", all.torn),
            ("書いている間に続きが書かれた保存", all.overlapped),
            ("書けなかった保存", all.failed_saves),
            ("端末のデータの巻き戻り", all.rewound),
            ("同期を止めた端末", all.stopped),
            ("ぶつかり", all.conflicts),
            ("ロックで守った変更", all.held),
            ("ゴミ箱に入れた文章", all.put_in_trash),
            ("ゴミ箱の中の変更", all.edited_in_trash),
            ("本文の目印", all.anchors),
        ] {
            assert!(count > 0, "{name}が1度も起きていない");
        }
    }
}

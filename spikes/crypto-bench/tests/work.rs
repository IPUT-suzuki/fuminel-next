//! 測る作品の作り方の試験。速さは測らない（`bench.mjs` が測る）。

use std::time::Instant;

use crypto_bench::{Spec, Work};

const SMALL: Spec = Spec {
    letters: 6000,
    scenes: 6,
    tail: 30,
};

const OPS: &[&str] = &[
    "open_cloud",
    "open_device",
    "receive_1",
    "receive_1000",
    "decrypt_1000",
    "rebuild_all",
    "rebuild_scene",
    "rebuild_scene_sealed",
    "copy_state",
    "seal_snapshot_all",
    "open_snapshot_all",
];

fn clock() -> impl Fn() -> f64 {
    let start = Instant::now();
    move || start.elapsed().as_secs_f64() * 1000.
}

#[test]
fn small_work_opens_the_same_from_both_forms() {
    let work = Work::build(SMALL);
    work.check().unwrap();
    let facts = work.facts();
    assert_eq!(facts.letters, 6000);
    assert_eq!(facts.tail, 30);
    assert!(facts.records >= 6000 / 15);
}

#[test]
fn the_same_seed_makes_the_same_work() {
    let (a, b) = (Work::build(SMALL), Work::build(SMALL));
    assert_eq!(format!("{:?}", a.facts()), format!("{:?}", b.facts()));
}

#[test]
fn every_measurement_runs() {
    let work = Work::build(SMALL);
    let clock = clock();
    for op in OPS {
        let ms = work
            .run(op, 3, &clock)
            .unwrap_or_else(|e| panic!("{op}: {e}"));
        assert!(ms >= 0., "{op}");
    }
    assert!(work.run("unknown", 1, &clock).is_err());
}

#[test]
fn receive_one_wraps_around_the_tail() {
    // 記録が30件しかなくても、100回まわせる
    let work = Work::build(SMALL);
    work.run("receive_1", 100, &clock()).unwrap();
}

/// 20万字を作る時間と数。`cargo test --release -p crypto-bench -- --ignored --nocapture`
#[test]
#[ignore = "20万字を作る。数秒かかる"]
fn full_work_facts() {
    let start = Instant::now();
    let work = Work::build(Spec::FULL);
    println!("作る：{:.1} 秒", start.elapsed().as_secs_f64());
    println!("{:#?}", work.facts());
    work.check().unwrap();
    let clock = clock();
    for op in OPS {
        let iters = if op.starts_with("receive_1000") || op.starts_with("decrypt") {
            3
        } else {
            5
        };
        let ms = work.run(op, iters, &clock).unwrap();
        println!("{op}: {:.3} ms/回", ms / f64::from(iters));
    }
}

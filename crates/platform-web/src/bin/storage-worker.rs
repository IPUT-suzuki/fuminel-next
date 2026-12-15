//! 裏の処理の入口。`web/worker.js` から読む。

fn main() {
    #[cfg(target_family = "wasm")]
    platform_web::worker::run();
}

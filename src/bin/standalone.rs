//! DAW なしで動かすスタンドアロン版（音声と MIDI の入出力を自分で開く）。
//!
//! `cargo run --release --bin variable_piano_standalone -- --help` でオプション一覧。
//! MIDI キーボードは `--midi-input <名前>` で繋ぐ（画面の鍵盤はマウスでも弾ける）。

use nih_plug::prelude::*;
use variable_piano::VariablePiano;

/// WASAPI の共有モードは 512 より大きな塊で要求してくることがあり、nih-plug は
/// 設定より大きな塊を受け取ると止まってしまう。指定がなければ余裕のある大きさにする
const DEFAULT_PERIOD: &str = "2048";

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == "-p" || a.starts_with("--period-size")) {
        args.extend(["--period-size".to_owned(), DEFAULT_PERIOD.to_owned()]);
    }
    nih_export_standalone_with_args::<VariablePiano, _>(args);
}

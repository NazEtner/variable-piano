# Variable Piano

弦の硬さ（非調和性係数 B）を、理想弦から剛体の棒まで連続的に変えられるピアノ音源。
Rust + [nih-plug](https://github.com/robbert-vdh/nih-plug) で VST3 / CLAP を出力する。
設計は [docs/DESIGN.md](docs/DESIGN.md)。

## ダウンロード

[Releases](https://github.com/NazEtner/variable-piano/releases) に Windows / macOS（universal）/ Linux 用の zip がある。
中身は VST3・CLAP・スタンドアロン版と、OS ごとのインストール方法（README.txt）。

## ビルド

```powershell
cargo xtask bundle variable_piano --release
```

`target/bundled/` に `Variable Piano.vst3` と `Variable Piano.clap` ができる。
自分のユーザーだけに入れるなら、次のフォルダへコピーする（管理者権限は要らない）:

```powershell
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Programs\Common\VST3", "$env:LOCALAPPDATA\Programs\Common\CLAP" | Out-Null; Copy-Item -Recurse -Force "target\bundled\Variable Piano.vst3" "$env:LOCALAPPDATA\Programs\Common\VST3\"; Copy-Item -Force "target\bundled\Variable Piano.clap" "$env:LOCALAPPDATA\Programs\Common\CLAP\"
```

この場所を見ない DAW では、`C:\Program Files\Common Files\VST3`（と `...\CLAP`）へコピーする（管理者権限が要る）。

### スタンドアロン版

DAW なしで GUI を開いて音を出せる（WASAPI）。画面の鍵盤はマウスで弾ける:

```powershell
cargo run --release --bin variable_piano_standalone
```

MIDI キーボードを使うときは `-- --midi-input <デバイス名>`、出力先は `-- --output-device <デバイス名>`
（`-- --help` で一覧）。

ペダルは CC64（サステイン、連続値を送るペダルではハーフペダルになる）、CC66（ソステヌート）、
CC67（ソフト〈ウナ・コルダ〉）に対応する。

ホストなしで音を確認する（WAV に書き出し、区間ごとの音量と速度を表示）:

```powershell
cargo run --release --example render -- render.wav
```

2 つ目の引数で log₁₀ B を変えられる（例: `-- bar.wav 2`）。

単音だけを書き出す（`-- 出力.wav ノート ベロシティ 秒数 離鍵までの秒数 名前=値 ...`）:

```powershell
cargo run --release --example note -- c4.wav 60 0.6 8 8 body_mix=0.5
```

実録音との比較の結果とやり方は [docs/comparison/README.md](docs/comparison/README.md)（スクリプトは `tools/compare/`）。

## リリースの作り方

`.github/workflows/build.yml` が、main への push と PR のたびに 3 OS でテストとビルドをし、
成果物を Actions の Artifacts に置く。`v` で始まるタグを push すると、加えて GitHub Release を作る。
タグは `Cargo.toml` の `version` と一致していないと失敗する（`version = "0.1.0"` なら `v0.1.0`）。

```powershell
git tag v0.1.0
```

```powershell
git push origin v0.1.0
```

## プリセット

画面のタブの右側で選ぶ（`<` `>` で順に切り替え）。組み込みのプリセット 34 個（Piano / String <-> Bar / Tuning / Utility の分類）と、自分で保存したプリセットがある。

プリセット名を押すと、ノブの場所（鍵盤の上まで）にブラウザが出る。

- 上の 3 つの欄で絞り込む: **Category**（分類。自分のプリセットは User）、**Character**（Bright・Dark・Bell などの音の性格）、
  **Space**（残響の種類。Off は Dry）。項目の横の数は、ほかの欄の絞り込みで当てはまる数。Ctrl か Shift を押しながら押すと、同じ欄で複数を選べる
- 検索欄は名前と Character を探す。検索欄にいるあいだは ↑↓ で一覧を移る
- 一覧の行を押すと読み込む（**Keep open** なら開いたままで、続けて聞き比べられる）。☆ を押すとお気に入りになり、**★ Favorites** でお気に入りだけを出す
- 閉じるのは Close・Esc・プリセット名をもう一度押す・一覧のダブルクリック。絞り込みは閉じても残り、`<` `>` は絞り込んだ中を移る
- 自分のプリセットの Character は、JSON ファイルの `"tags"` に書く（例: `"tags": ["Bright", "Vintage"]`）。上書き保存では残り、Save As では元のプリセットのものを引き継ぐ
- お気に入りは `presets` フォルダの隣の `favorites.json` に保存する

- **Save**: 自分のプリセットなら上書き、組み込みのプリセットなら名前を付けて新しく保存する。**Save As…** はいつも新しく保存する
- 保存先（1 プリセット = 1 つの JSON ファイル。ほかの人に渡せる）
  - Windows: `%APPDATA%\variable-piano\presets\`
  - macOS: `~/Library/Application Support/variable-piano/presets/`
  - Linux: `$XDG_CONFIG_HOME/variable-piano/presets/`（なければ `~/.config/...`）
- プリセットには Gain 以外の全部のパラメータと、微分音の設定が入る。**Keep tuning** にチェックを入れて読み込むと、
  Tuning A4 と微分音の設定は今のまま変わらない（そのプリセットの調律が今と違えば、横に「Tuning kept」と出る）
- 今の音がプリセットから変わっていれば、名前の後ろに `*` が付く

## ハンマーが弦を叩いた音（Impact）

HAMMER の **Impact** で、打鍵直後の「コン」という音（フェルトが弦を急に動かし始めた音と、それで鳴る響板の音）の
大きさを変える。Noise とは別で、0 % で柔らかい立ち上がりになり、100 % がモデルのまま、300 % まで上げられる。
効くのは打鍵から百数十 ms だけで、その後の音は変わらない（大きくすると打鍵直後のピークも上がる）。

## PC のキーボードで弾く

画面をクリックしてから、PC のキーボードで弾ける（鍵盤の上の **PC keyboard** で入り切り）。

FL Studio やトラッカーと同じ、2 オクターブの並び。

| キー | 内容 |
|---|---|
| Z X C V B N M / S D G H J | 下のオクターブの白鍵 / 黒鍵（Z = C3） |
| Q W E R T Y U I O P / 2 3 5 6 7 9 0 | 上のオクターブの白鍵 / 黒鍵（Q = C4 から E5 まで） |
| ← / → | オクターブを下げる / 上げる（Z が C1〜C6） |
| ↓ / ↑ | ベロシティを 20 ずつ下げる / 上げる（初めは 100） |

鳴らせる範囲は、画面の鍵盤の下にオレンジの線で出る。文字入力欄を選んでいるときや、Shift・Ctrl・Alt を押しているときは鳴らない。

## ベロシティと音色（VELOCITY）

ふだんはベロシティでハンマーの速さが変わるので、強く弾くほど音が大きく、明るくなる。
**Follow** を下げると、音色は **Timbre Vel** で弾いたときに近づき、ベロシティは音量だけを変える。

| ノブ | 内容 | 既定 |
|---|---|---|
| Timbre Vel | 音色を固定するベロシティ（1〜127） | 80 |
| Follow | 音色がベロシティにどれだけついていくか。0 % で完全に固定、100 % で今までどおり | 100 % |
| Range | ベロシティ 1 と 127 の音量差。26 dB で今までと同じ強弱、0 dB でどの強さでも同じ音量 | 26 dB |

## ソースの構成

| パス | 内容 |
|---|---|
| `src/lib.rs` | nih-plug のプラグイン本体（MIDI・ブロック分割） |
| `src/editor/` | GUI: ノブ、倍音系列の表示、微分音の入力、プリセットの選択、鍵盤 |
| `src/preset.rs` | プリセット: 組み込みのプリセットと、ユーザーのプリセットの読み書き |
| `src/shared.rs` | 音声スレッドと GUI のあいだの原子変数 |
| `src/bin/standalone.rs` | スタンドアロン版 |
| `.github/` | CI とリリース（OS ごとの同梱 README も） |
| `src/params.rs` | ホストに見せるパラメータ |
| `src/patch.rs` | DSP が読むパラメータのスナップショット |
| `src/physics/` | 分散関係・減衰・鍵ごとの弦とハンマーの物理量・駒アドミタンス（§1） |
| `src/voice/` | 1 鍵ぶんの発音体: 駒で結合したモード列、ハンマー、張力変調、雑音（§2, §3.3-1,3,4,5,6） |
| `src/body/` | 全ボイス共有の響板と共鳴弦（§3.3-2, §3.3-6） |
| `src/engine/` | ボイス割り当てと全体の合成 |
| `src/space.rs` | 空間系（残響: Room / Chamber / Hall / Plate / Church） |
| `src/microtone.rs` | 微分音: 「ドとミの間の5段階」のような文を読んで鍵盤の音律を作る |
| `src/util/` | 乱数・簡単なフィルタ |

## ライセンス

VST3 ラッパーが GPLv3 の `vst3-sys` に依存するため GPL-3.0-or-later。

//! プリセット: パラメータの値（と微分音の設定）に名前を付けて読み書きする。
//!
//! - 組み込み（Factory）: コードに書いてあり、書き換えられない
//! - ユーザー（User）: 設定フォルダ（`user_dir`）の JSON ファイル 1 つが 1 プリセット
//!
//! 値はパラメータの id ごとの実際の値で持つ（範囲が後で変わっても読めるように）。
//! 知らない id は無視し、書いていない id は既定値にする。出力の Gain は演奏の場で決める
//! 音量なので、プリセットには入れない。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use nih_plug::prelude::*;
use serde::{Deserialize, Serialize};

use crate::microtone::{self, MicroTuning};
use crate::params::VariablePianoParams;

/// ファイルの形式の版
pub const FORMAT_VERSION: u32 = 1;
const EXTENSION: &str = "json";
/// プリセットで扱わないパラメータ
const EXCLUDED: &[&str] = &["gain"];
/// 「調律はそのまま」のとき触らないパラメータ（微分音の設定も触らない）
const TUNING_IDS: &[&str] = &["a4"];
/// 値が同じとみなす差（0 … 1 に直した値で）
const SAME: f32 = 1e-4;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    #[serde(default)]
    pub version: u32,
    /// パラメータの id → 実際の値
    #[serde(default)]
    pub params: BTreeMap<String, f32>,
    /// 微分音の設定（`None` なら 12 平均律）
    #[serde(default)]
    pub microtuning: Option<MicroTuning>,
    /// 音の性格の印（ブラウザの Character 欄で絞り込む。`TAGS` の語）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// プロジェクトに保存する「今のプリセット」
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetRef {
    pub name: String,
    /// ユーザーのプリセットか（組み込みと同じ名前でも区別する）
    pub user: bool,
}

impl Default for PresetRef {
    fn default() -> Self {
        Self { name: FACTORY[0].name.to_owned(), user: false }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub preset: Preset,
    /// ユーザーのプリセットならファイルの場所
    pub path: Option<PathBuf>,
    /// 組み込みのプリセットの分類（ユーザーのプリセットは `None`）
    pub category: Option<Category>,
}

impl Entry {
    pub fn is_user(&self) -> bool {
        self.path.is_some()
    }

    pub fn reference(&self) -> PresetRef {
        PresetRef { name: self.preset.name.clone(), user: self.is_user() }
    }
}

/// 組み込みのプリセットの分類（プルダウンの見出し）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// いろいろなピアノ
    Piano,
    /// 弦と棒のあいだ（この音源ならではの音）
    Morph,
    /// 調律
    Tuning,
    /// 演奏・録音向け
    Utility,
}

impl Category {
    pub const ALL: [Category; 4] = [Category::Piano, Category::Morph, Category::Tuning, Category::Utility];

    pub fn name(self) -> &'static str {
        match self {
            Category::Piano => "Piano",
            Category::Morph => "String <-> Bar",
            Category::Tuning => "Tuning",
            Category::Utility => "Utility",
        }
    }
}

struct Factory {
    category: Category,
    name: &'static str,
    /// 音の性格（`TAGS` の語）
    tags: &'static [&'static str],
    /// 既定値から変える値（id, 実際の値）
    values: &'static [(&'static str, f32)],
    /// 微分音の指定（`microtone::parse` が読める文）
    micro: Option<&'static str>,
}

impl Factory {
    const fn tags(self, tags: &'static [&'static str]) -> Self {
        Factory { tags, ..self }
    }
}

/// 音の性格の印（ブラウザの Character 欄はこの順に並べる）
pub const NATURAL: &str = "Natural";
pub const BRIGHT: &str = "Bright";
pub const DARK: &str = "Dark";
pub const SOFT: &str = "Soft";
pub const RICH: &str = "Rich";
pub const VINTAGE: &str = "Vintage";
pub const DETUNED: &str = "Detuned";
pub const PURE: &str = "Pure";
pub const METALLIC: &str = "Metallic";
pub const BELL: &str = "Bell";
pub const SUSTAIN: &str = "Long Sustain";
pub const SHORT: &str = "Short";
pub const MICROTONAL: &str = "Microtonal";
pub const EVEN: &str = "Even Dynamics";
pub const TAGS: &[&str] =
    &[NATURAL, BRIGHT, DARK, SOFT, RICH, VINTAGE, DETUNED, PURE, METALLIC, BELL, SUSTAIN, SHORT, MICROTONAL, EVEN];

/// Space の値（`SpaceParam` の並び順）
const ROOM: f32 = 1.0;
const CHAMBER: f32 = 2.0;
const HALL: f32 = 3.0;
const PLATE: f32 = 4.0;
const CHURCH: f32 = 5.0;
/// No Dampers From をなくす値
const ALL_DAMPED: f32 = 109.0;
/// No Dampers From の一番下（C4 から上にダンパーがない）
const UNDAMPED_FROM_C4: f32 = 60.0;

const fn piano(name: &'static str, values: &'static [(&'static str, f32)]) -> Factory {
    Factory { category: Category::Piano, name, tags: &[], values, micro: None }
}

const fn morph(name: &'static str, values: &'static [(&'static str, f32)]) -> Factory {
    Factory { category: Category::Morph, name, tags: &[], values, micro: None }
}

const fn tuning(name: &'static str, values: &'static [(&'static str, f32)], micro: Option<&'static str>) -> Factory {
    Factory { category: Category::Tuning, name, tags: &[], values, micro }
}

const fn utility(name: &'static str, values: &'static [(&'static str, f32)]) -> Factory {
    Factory { category: Category::Utility, name, tags: &[], values, micro: None }
}

/// 分類ごとにまとめて並べる（プルダウンもこの順）。初めは既定値そのもの
const FACTORY: &[Factory] = &[
    // --- ピアノ ---
    piano("Grand Piano", &[]).tags(&[NATURAL]),
    piano(
        "Concert Grand in Hall",
        &[("hard", 0.55), ("body", 0.6), ("space", HALL), ("spacemix", 0.22), ("spacetail", 1.1)],
    ).tags(&[NATURAL]),
    // 全長 2.7 m ほどのコンサートグランド。弦が長く（低音の B が小さい）、響板が大きく、よく伸びる。
    // ハンマーは重めで、強弱の幅が広い。響板を大きくすると高域も下がるので（Body 0.8 では 2〜10 kHz が
    // 5〜7 dB 暗かった）、0.7 にとどめ、ハンマーを少し硬くして輝きを保つ
    piano(
        "Big Concert Grand",
        &[
            ("stiff", -3.55),
            ("decay", 26.0),
            ("hard", 0.65),
            ("hmass", 1.1),
            ("detune", 0.15),
            ("body", 0.7),
            ("reso", 0.4),
        ],
    ).tags(&[NATURAL, RICH, SUSTAIN]),
    // 全長 1.7 m ほどのスタジオ向けグランド。低音の弦が短い（B が大きく、伸びも大きい）、
    // 響板が小さく、減衰が早い。明るく締まった音で、響板を通らない弦の音を多めにする
    // （マイクを弦に近づけた録り方）。HF Damping を下げすぎると高音が金属的になる
    piano(
        "Studio Grand",
        &[
            ("stiff", -3.45),
            ("stifftrk", 0.85),
            ("decay", 16.0),
            ("hfdamp", 0.09),
            ("hard", 0.72),
            ("hmass", 0.95),
            ("detune", 0.3),
            ("body", 0.35),
            ("bodymix", 0.6),
            ("reso", 0.25),
        ],
    ).tags(&[NATURAL, BRIGHT]),
    piano("Bright Grand", &[("hard", 0.85), ("strike", 0.105), ("hfdamp", 0.05), ("space", ROOM), ("spacemix", 0.15)]).tags(&[BRIGHT]),
    piano(
        "Dark Ballad Grand",
        &[("hard", 0.35), ("hfdamp", 0.25), ("reso", 0.5), ("space", HALL), ("spacemix", 0.3), ("spacetail", 1.4)],
    ).tags(&[DARK, RICH]),
    piano("Close-Mic Pop", &[("hard", 0.75), ("bodymix", 0.4), ("noise", 0.5)]).tags(&[BRIGHT]),
    piano(
        "Soft Felt",
        &[
            ("hard", 0.12),
            ("hmass", 1.2),
            ("hfdamp", 0.4),
            ("noise", 0.5),
            ("keybed", 1.5),
            ("damprub", 1.3),
            ("space", CHAMBER),
            ("spacemix", 0.2),
        ],
    ).tags(&[SOFT, DARK]),
    piano(
        "Muted Felt",
        &[
            ("hard", 0.05),
            ("hmass", 1.3),
            ("decay", 6.0),
            ("hfdamp", 0.8),
            ("release", 0.1),
            ("noise", 0.8),
            ("keybed", 1.8),
            ("damprub", 1.2),
            ("space", ROOM),
            ("spacemix", 0.15),
        ],
    ).tags(&[SOFT, DARK, SHORT]),
    piano(
        "Upright",
        &[
            ("decay", 12.0),
            ("hard", 0.6),
            ("strike", 0.14),
            ("detune", 0.35),
            ("body", 0.3),
            ("bodymix", 0.8),
            ("noise", 0.4),
            ("space", ROOM),
            ("spacemix", 0.18),
        ],
    ).tags(&[NATURAL, VINTAGE]),
    piano(
        "Old Upright",
        &[
            ("decay", 8.0),
            ("hard", 0.65),
            ("strike", 0.14),
            ("detune", 0.6),
            ("hfdamp", 0.6),
            ("body", 0.25),
            ("bodymix", 0.8),
            ("reso", 0.15),
            ("noise", 0.7),
            ("keyret", 1.4),
            ("space", ROOM),
            ("spacemix", 0.15),
        ],
    ).tags(&[VINTAGE, DETUNED, DARK]),
    piano(
        "Honky-Tonk",
        &[
            ("decay", 10.0),
            ("hard", 0.7),
            ("detune", 1.5),
            ("body", 0.3),
            ("bodymix", 0.8),
            ("noise", 0.45),
            ("space", ROOM),
            ("spacemix", 0.15),
        ],
    ).tags(&[VINTAGE, DETUNED]),
    piano("Church Grand", &[("hard", 0.45), ("space", CHURCH), ("spacemix", 0.35), ("spacetail", 1.3)]).tags(&[NATURAL, RICH]),
    // C5 から上はダンパーがなく、共鳴弦がよく鳴る
    piano("Open Strings", &[("reso", 0.8), ("nodamper", 72.0), ("release", 0.5), ("space", CHAMBER), ("spacemix", 0.25)]).tags(&[RICH, SUSTAIN]),
    // --- 弦と棒のあいだ ---
    morph("Ideal String", &[("stiff", -6.0), ("stifftrk", 0.0), ("detune", 0.0), ("noise", 0.1), ("stretch", 0.0)]).tags(&[PURE]),
    morph(
        "Hammered Harp",
        &[
            ("stiff", -6.0),
            ("stifftrk", 0.0),
            ("unison", 1.0),
            ("strike", 0.3),
            ("hard", 0.9),
            ("hmass", 0.6),
            ("decay", 8.0),
            ("detune", 0.0),
            ("stretch", 0.0),
            ("noise", 0.1),
            ("space", HALL),
            ("spacemix", 0.25),
        ],
    ).tags(&[PURE, BRIGHT]),
    morph(
        "Hammered Dulcimer",
        &[
            ("hard", 0.9),
            ("hmass", 0.6),
            ("strike", 0.1),
            ("detune", 1.2),
            ("decay", 10.0),
            ("body", 0.2),
            ("bodymix", 0.6),
            ("nodamper", UNDAMPED_FROM_C4),
            ("noise", 0.2),
            ("space", ROOM),
            ("spacemix", 0.2),
        ],
    ).tags(&[BRIGHT, DETUNED, METALLIC]),
    morph("Metallic Piano", &[("stiff", -1.0), ("hfdamp", 0.05)]).tags(&[METALLIC, BRIGHT]),
    morph(
        "Toy Piano",
        &[
            ("stiff", 1.0),
            ("clamp", 1.0),
            ("decay", 2.5),
            ("hfdamp", 0.2),
            ("release", 0.1),
            ("hard", 1.0),
            ("unison", 1.0),
            ("tmod", 0.0),
            ("body", 0.1),
            ("bodymix", 0.5),
            ("noise", 0.6),
            ("knock", 1.5),
            ("stretch", 0.0),
        ],
    ).tags(&[METALLIC, SHORT]),
    morph(
        "Celesta-like",
        &[
            ("stiff", 1.8),
            ("clamp", 0.3),
            ("decay", 5.0),
            ("hard", 0.5),
            ("unison", 1.0),
            ("tmod", 0.0),
            ("body", 0.7),
            ("bodymix", 0.9),
            ("noise", 0.15),
            ("stretch", 0.0),
            ("space", ROOM),
            ("spacemix", 0.2),
        ],
    ).tags(&[BELL, SOFT]),
    morph(
        "Music Box",
        &[
            ("stiff", 2.5),
            ("clamp", 1.0),
            ("decay", 4.0),
            ("strike", 0.05),
            ("hard", 1.0),
            ("hmass", 0.5),
            ("unison", 1.0),
            ("tmod", 0.0),
            ("body", 0.1),
            ("noise", 0.05),
            ("stretch", 0.0),
            ("space", ROOM),
            ("spacemix", 0.25),
        ],
    ).tags(&[BELL, SHORT]),
    morph(
        "Metal Bars",
        &[
            ("stiff", 1.5),
            ("clamp", 0.5),
            ("decay", 6.0),
            ("hfdamp", 0.3),
            ("release", 0.4),
            ("strike", 0.22),
            ("hard", 0.8),
            ("unison", 1.0),
            ("tmod", 0.0),
            ("noise", 0.1),
            ("stretch", 0.0),
            ("space", PLATE),
            ("spacemix", 0.3),
        ],
    ).tags(&[METALLIC, BELL]),
    morph(
        "Soft Mallet Bars",
        &[
            ("stiff", 1.5),
            ("clamp", 0.5),
            ("decay", 10.0),
            ("hfdamp", 0.2),
            ("release", 0.6),
            ("strike", 0.22),
            ("hard", 0.2),
            ("hmass", 1.5),
            ("unison", 1.0),
            ("tmod", 0.0),
            ("noise", 0.05),
            ("stretch", 0.0),
            ("space", HALL),
            ("spacemix", 0.3),
        ],
    ).tags(&[SOFT, BELL]),
    morph(
        "Glass",
        &[
            ("stiff", 2.5),
            ("clamp", 1.0),
            ("decay", 25.0),
            ("hfdamp", 0.05),
            ("hard", 1.0),
            ("hmass", 0.5),
            ("strike", 0.08),
            ("unison", 1.0),
            ("detune", 0.0),
            ("nodamper", ALL_DAMPED),
            ("noise", 0.05),
            ("stretch", 0.0),
            ("space", HALL),
            ("spacemix", 0.35),
        ],
    ).tags(&[BELL, SUSTAIN, BRIGHT]),
    morph(
        "Bell Tower",
        &[
            ("stiff", 3.0),
            ("clamp", 1.0),
            ("decay", 40.0),
            ("hfdamp", 0.02),
            ("hard", 0.9),
            ("unison", 1.0),
            ("tmod", 0.0),
            ("nodamper", UNDAMPED_FROM_C4),
            ("noise", 0.05),
            ("stretch", 0.0),
            ("space", CHURCH),
            ("spacemix", 0.4),
        ],
    ).tags(&[BELL, SUSTAIN, METALLIC]),
    morph(
        "Endless Pad",
        &[
            ("decay", 60.0),
            ("hfdamp", 0.02),
            ("release", 2.0),
            ("hard", 0.3),
            ("nodamper", UNDAMPED_FROM_C4),
            ("reso", 1.0),
            ("noise", 0.1),
            ("space", CHURCH),
            ("spacemix", 0.4),
            ("spacetail", 1.5),
        ],
    ).tags(&[SUSTAIN, RICH]),
    // --- 調律 ---
    tuning("Baroque A415", &[("a4", 415.0), ("space", CHAMBER), ("spacemix", 0.2)], None).tags(&[NATURAL, VINTAGE]),
    tuning("Pure Octaves", &[("stretch", 0.0)], None).tags(&[NATURAL, PURE]),
    tuning("Wide Stretch", &[("stretch", 1.6)], None).tags(&[NATURAL, BRIGHT]),
    tuning("Quarter-Tone Grand", &[("space", CHAMBER), ("spacemix", 0.2)], Some("24平均律")).tags(&[MICROTONAL]),
    tuning("19-EDO Grand", &[("space", CHAMBER), ("spacemix", 0.2)], Some("19 EDO")).tags(&[MICROTONAL]),
    tuning("31-EDO Grand", &[("space", CHAMBER), ("spacemix", 0.2)], Some("31 EDO")).tags(&[MICROTONAL]),
    // --- 演奏・録音向け ---
    // 音色はいつもベロシティ 80 のもので、ベロシティは音量だけを変える
    utility("Fixed Timbre Grand", &[("tfollow", 0.0)]).tags(&[NATURAL, EVEN]),
    // 強弱の差を小さくする（打ち込み・練習向け）
    utility("Even Velocity", &[("tfollow", 0.0), ("velrange", 12.0)]).tags(&[NATURAL, EVEN]),
];

/// 組み込みのプリセット
pub fn factory() -> Vec<Entry> {
    FACTORY
        .iter()
        .map(|f| Entry {
            preset: Preset {
                name: f.name.to_owned(),
                version: FORMAT_VERSION,
                params: f.values.iter().map(|(id, v)| ((*id).to_owned(), *v)).collect(),
                microtuning: f.micro.map(|text| {
                    let request = microtone::parse(text).expect("factory microtuning must parse");
                    request.tuning(text, &MicroTuning::default())
                }),
                tags: f.tags.iter().map(|t| (*t).to_owned()).collect(),
            },
            path: None,
            category: Some(f.category),
        })
        .collect()
}

/// Space の種類の名前（`SpaceParam` の並び順。Off は「響きを足さない」の意味で Dry と呼ぶ）
pub const SPACE_NAMES: [&str; 6] = ["Dry", "Room", "Chamber", "Hall", "Plate", "Church"];

/// プリセットの Space の名前（書いていなければ既定の Off）
pub fn space_name(preset: &Preset) -> &'static str {
    let v = preset.params.get("space").copied().filter(|v| v.is_finite()).unwrap_or(0.0);
    SPACE_NAMES[(v.round().max(0.0) as usize).min(SPACE_NAMES.len() - 1)]
}

/// お気に入りのファイル（プリセットのフォルダの隣）
fn favorites_path() -> Option<PathBuf> {
    Some(user_dir()?.parent()?.join("favorites.json"))
}

/// お気に入りのプリセット（ファイルがなければ空）
pub fn load_favorites() -> Vec<PresetRef> {
    favorites_path().map(|p| read_favorites(&p)).unwrap_or_default()
}

fn read_favorites(path: &Path) -> Vec<PresetRef> {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_favorites(list: &[PresetRef]) -> std::io::Result<()> {
    let path = favorites_path().ok_or_else(|| std::io::Error::other("no folder for user settings"))?;
    write_favorites(&path, list)
}

fn write_favorites(path: &Path, list: &[PresetRef]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(list).map_err(std::io::Error::other)?;
    std::fs::write(path, text)
}

/// ユーザーのプリセットを置くフォルダ
pub fn user_dir() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(target_os = "windows") {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library").join("Application Support"))
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    }?;
    Some(base.join("variable-piano").join("presets"))
}

/// ユーザーのプリセットを名前順に読む（読めないファイルは飛ばす）
pub fn load_user() -> Vec<Entry> {
    let Some(dir) = user_dir() else {
        return Vec::new();
    };
    load_dir(&dir)
}

fn load_dir(dir: &Path) -> Vec<Entry> {
    let Ok(files) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut list: Vec<Entry> = files
        .filter_map(|f| f.ok().map(|f| f.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION)))
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            let preset: Preset = serde_json::from_str(&text).ok()?;
            Some(Entry { preset, path: Some(path), category: None })
        })
        .collect();
    list.sort_by_key(|e| e.preset.name.to_lowercase());
    list
}

/// 組み込みとユーザーのプリセットを全部（組み込みが先）
pub fn all() -> Vec<Entry> {
    let mut list = factory();
    list.extend(load_user());
    list
}

/// ユーザーのプリセットとして保存する（同じ名前のファイルは上書き）。保存したファイルを返す
pub fn save_user(preset: &Preset) -> std::io::Result<PathBuf> {
    let dir = user_dir().ok_or_else(|| std::io::Error::other("no folder for user presets"))?;
    save_to(&dir, preset)
}

fn save_to(dir: &Path, preset: &Preset) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.{EXTENSION}", file_stem(&preset.name)));
    let text = serde_json::to_string_pretty(preset).map_err(std::io::Error::other)?;
    std::fs::write(&path, text)?;
    Ok(path)
}

/// 名前をファイル名に使える形にする（文字・数字・空白・- _ 以外は _ に）
fn file_stem(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '_' })
        .collect();
    if stem.trim().is_empty() {
        "Preset".to_owned()
    } else {
        stem
    }
}

fn skipped(id: &str, keep_tuning: bool) -> bool {
    EXCLUDED.contains(&id) || (keep_tuning && TUNING_IDS.contains(&id))
}

/// 今の値をプリセットにする
pub fn capture(params: &VariablePianoParams, name: &str) -> Preset {
    let values = params
        .param_map()
        .into_iter()
        .filter(|(id, _, _)| !skipped(id, false))
        // SAFETY: ポインタは `params` が生きている間有効
        .map(|(id, ptr, _)| (id, unsafe { ptr.unmodulated_plain_value() }))
        .collect();
    let micro = params.microtuning.read().map(|m| m.clone()).unwrap_or_default();
    Preset {
        name: name.trim().to_owned(),
        version: FORMAT_VERSION,
        params: values,
        microtuning: Some(micro),
        tags: Vec::new(),
    }
}

/// プリセットを読み込む。ホストには GUI でノブを回したのと同じように伝える（元に戻すが効く）
pub fn apply(preset: &Preset, params: &VariablePianoParams, setter: &ParamSetter, keep_tuning: bool) {
    let context = setter.raw_context;
    for (id, ptr, _) in params.param_map() {
        if skipped(&id, keep_tuning) {
            continue;
        }
        // SAFETY: ポインタは `params` が生きている間有効
        unsafe {
            let normalized = target_normalized(preset, &id, ptr);
            if (normalized - ptr.unmodulated_normalized_value()).abs() <= SAME {
                continue;
            }
            context.raw_begin_set_parameter(ptr);
            context.raw_set_parameter_normalized(ptr, normalized);
            context.raw_end_set_parameter(ptr);
        }
    }
    if !keep_tuning {
        if let Ok(mut m) = params.microtuning.write() {
            *m = preset.microtuning.clone().unwrap_or_default();
        }
    }
}

/// 今の値がプリセットのとおりか（違えば画面で「変更あり」と出す）
pub fn matches(preset: &Preset, params: &VariablePianoParams, keep_tuning: bool) -> bool {
    let values_match = params.param_map().into_iter().all(|(id, ptr, _)| {
        // SAFETY: ポインタは `params` が生きている間有効
        skipped(&id, keep_tuning)
            || unsafe { (target_normalized(preset, &id, ptr) - ptr.unmodulated_normalized_value()).abs() <= SAME }
    });
    let micro_matches = keep_tuning
        || params
            .microtuning
            .read()
            .map(|m| *m == preset.microtuning.clone().unwrap_or_default())
            .unwrap_or(true);
    values_match && micro_matches
}

/// 「調律はそのまま」で読み込むと、このプリセットの調律（A4・微分音）が今と違うのに使われないか
pub fn tuning_differs(preset: &Preset, params: &VariablePianoParams) -> bool {
    let a4_differs = params.param_map().into_iter().any(|(id, ptr, _)| {
        // SAFETY: ポインタは `params` が生きている間有効
        TUNING_IDS.contains(&id.as_str())
            && unsafe { (target_normalized(preset, &id, ptr) - ptr.unmodulated_normalized_value()).abs() > SAME }
    });
    let micro_differs = params
        .microtuning
        .read()
        .map(|m| *m != preset.microtuning.clone().unwrap_or_default())
        .unwrap_or(false);
    a4_differs || micro_differs
}

/// プリセットの値で `Patch` を作る（`VariablePianoParams::patch` と同じ対応。テストと、曲の書き出し
/// （`examples/midi.rs`）で使う）
pub fn patch_of(preset: &Preset) -> crate::patch::Patch {
    let params = VariablePianoParams::default();
    let mut p = crate::patch::Patch::default();
    for (id, ptr, _) in params.param_map() {
        let v = unsafe { ptr.preview_plain(target_normalized(preset, &id, ptr)) };
        match id.as_str() {
            "stiff" => p.log_b = v,
            "stifftrk" => p.stiffness_tracking = v,
            "clamp" => p.clamp = v,
            "decay" => p.decay = v,
            "hfdamp" => p.hf_damp = v,
            "release" => p.release = v,
            "strike" => p.strike_pos = v,
            "hard" => p.hardness = v,
            "hmass" => p.hammer_mass = v,
            "impact" => p.impact = v,
            "tvel" => p.timbre_velocity = v / 127.0,
            "tfollow" => p.timbre_follow = v,
            "velrange" => p.velocity_range_db = v,
            "unison" => p.unison = v as usize,
            "bichord" => p.bichord_from = v as u8,
            "trichord" => p.trichord_from = v as u8,
            "nodamper" => p.undamped_from = if v >= ALL_DAMPED { u8::MAX } else { v as u8 },
            "detune" => p.detune_cents = v,
            "bridge" => p.bridge_coupling = v,
            "pol" => p.polarization = v,
            "tmod" => p.tension_mod = v,
            "body" => p.body_size = v,
            "bodymix" => p.body_mix = v,
            "reso" => p.resonance = v,
            "noise" => p.noise = v,
            "knock" => p.knock_level = v,
            "keybed" => p.keybed_level = v,
            "keyret" => p.key_return_level = v,
            "damprub" => p.damper_level = v,
            "space" => {
                p.space = [
                    crate::params::SpaceParam::Off,
                    crate::params::SpaceParam::Room,
                    crate::params::SpaceParam::Chamber,
                    crate::params::SpaceParam::Hall,
                    crate::params::SpaceParam::Plate,
                    crate::params::SpaceParam::Church,
                ][v as usize]
                    .kind()
            }
            "spacemix" => p.space_mix = v,
            "spacetail" => p.space_size = v,
            "a4" => p.a4 = v,
            "stretch" => p.stretch = v,
            "gain" => p.gain = v,
            other => panic!("parameter {other} is missing from patch_of"),
        }
    }
    if let Some(m) = &preset.microtuning {
        p.micro = m.map();
    }
    p.refresh_stretch();
    p
}

/// プリセットでの、パラメータ `id` の 0 … 1 の値（書いていなければ既定値）
unsafe fn target_normalized(preset: &Preset, id: &str, ptr: ParamPtr) -> f32 {
    match preset.params.get(id) {
        Some(&plain) if plain.is_finite() => ptr.preview_normalized(plain),
        _ => ptr.default_normalized_value(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 組み込みのプリセットの id はどれも実在し、値は範囲内
    #[test]
    fn factory_values_are_valid() {
        let params = VariablePianoParams::default();
        let map: BTreeMap<String, ParamPtr> = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
        let presets = factory();
        let mut names = std::collections::BTreeSet::new();
        for e in &presets {
            assert!(names.insert(e.preset.name.clone()), "duplicate name {}", e.preset.name);
            for (id, &plain) in &e.preset.params {
                assert!(!EXCLUDED.contains(&id.as_str()), "{}: {id} is not part of presets", e.preset.name);
                let ptr = map.get(id).unwrap_or_else(|| panic!("{}: unknown id {id}", e.preset.name));
                // 範囲の外の値は丸められるので、行って戻ると変わる
                let back = unsafe { ptr.preview_plain(ptr.preview_normalized(plain)) };
                assert!((back - plain).abs() <= 1e-3 * plain.abs().max(1.0), "{}: {id} = {plain} -> {back}", e.preset.name);
            }
        }
        assert_eq!(presets[0].preset.name, PresetRef::default().name);
        // 同じ分類は続けて並ぶ（プルダウンの見出しが 1 回ずつ出る）
        let mut seen = Vec::new();
        for e in &presets {
            let c = e.category.unwrap();
            if seen.last() != Some(&c) {
                assert!(!seen.contains(&c), "{:?} is split", c);
                seen.push(c);
            }
        }
        // 初めのプリセットは既定値そのもの
        assert!(matches(&presets[0].preset, &params, false));
        assert!(!matches(&presets[1].preset, &params, false));
    }

    #[test]
    fn tuning_presets_report_kept_tuning() {
        let params = VariablePianoParams::default();
        let find = |n: &str| factory().into_iter().find(|e| e.preset.name == n).unwrap().preset;
        assert!(tuning_differs(&find("Baroque A415"), &params));
        assert!(tuning_differs(&find("31-EDO Grand"), &params));
        assert!(!tuning_differs(&find("Bright Grand"), &params));
        // Stretch は調律として残さない（音色の一部）
        assert!(!tuning_differs(&find("Pure Octaves"), &params));
    }

    /// 今の値を取り出したものは、今の値と一致する。Gain は入らない
    #[test]
    fn capture_matches_itself() {
        let params = VariablePianoParams::default();
        let p = capture(&params, "  Mine ");
        assert_eq!(p.name, "Mine");
        assert!(!p.params.contains_key("gain"));
        assert!(p.params.contains_key("stiff"));
        assert!(matches(&p, &params, false));
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!("variable-piano-preset-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let params = VariablePianoParams::default();
        let mut p = capture(&params, "My: Piano/1");
        p.params.insert("unknown-id".to_owned(), 3.0);
        let path = save_to(&dir, &p).unwrap();
        assert_eq!(path.file_name().unwrap().to_string_lossy(), "My_ Piano_1.json");
        std::fs::write(dir.join("broken.json"), "{ not json").unwrap();
        let list = load_dir(&dir);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].preset, p);
        assert!(list[0].is_user());
        // 知らない id があっても、ほかの値は一致する
        assert!(matches(&list[0].preset, &params, false));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 足りない項目があっても読める（古い版や手で書いたファイル）
    #[test]
    fn minimal_file_loads() {
        let p: Preset = serde_json::from_str(r#"{ "name": "Bare", "params": { "stiff": -2.0 } }"#).unwrap();
        assert_eq!(p.version, 0);
        assert!(p.microtuning.is_none());
        assert_eq!(p.params["stiff"], -2.0);
    }

    /// 組み込みのプリセットには性格の印があり、どれも `TAGS` の語
    #[test]
    fn factory_tags_are_known() {
        for e in factory() {
            assert!(!e.preset.tags.is_empty(), "{} has no tags", e.preset.name);
            for t in &e.preset.tags {
                assert!(TAGS.contains(&t.as_str()), "{}: unknown tag {t}", e.preset.name);
            }
        }
        let find = |n: &str| factory().into_iter().find(|e| e.preset.name == n).unwrap().preset;
        assert_eq!(space_name(&find("Grand Piano")), "Dry");
        assert_eq!(space_name(&find("Church Grand")), "Church");
        assert_eq!(space_name(&find("Metal Bars")), "Plate");
    }

    #[test]
    fn favorites_round_trip() {
        let dir = std::env::temp_dir().join(format!("variable-piano-fav-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("favorites.json");
        assert!(read_favorites(&path).is_empty());
        let list = vec![PresetRef { name: "Glass".into(), user: false }, PresetRef { name: "Mine".into(), user: true }];
        write_favorites(&path, &list).unwrap();
        assert_eq!(read_favorites(&path), list);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn microtonal_factory_preset_has_tuning() {
        for (name, steps) in [("Quarter-Tone Grand", 24.0), ("19-EDO Grand", 19.0), ("31-EDO Grand", 31.0)] {
            let e = factory().into_iter().find(|e| e.preset.name == name).unwrap();
            assert_eq!(e.category, Some(Category::Tuning));
            let m = e.preset.microtuning.unwrap();
            assert!(m.active, "{name}");
            assert!((m.step - 12.0 / steps).abs() < 1e-4, "{name}: step {}", m.step);
        }
    }


    /// どの組み込みプリセットも、低音・中音・高音を弱・強で鳴らして、無音にも過大にもならない
    #[test]
    fn factory_presets_render_sensibly() {
        let fs = 48_000.0;
        for e in factory() {
            let patch = patch_of(&e.preset);
            for (note, velocity) in [(36u8, 0.3f32), (60, 0.7), (84, 1.0)] {
                let mut engine = crate::engine::Engine::new(fs);
                let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
                // エンジンは render で patch を受け取る。打鍵のときに読む値（Hardness など）が
                // 効くよう、打鍵の前に一度渡す
                engine.render(&patch, &mut l[..32], &mut r[..32]);
                engine.note_on(note, velocity);
                let mut peak = 0.0f32;
                for _ in 0..(fs as usize / 2 / 512) {
                    engine.render(&patch, &mut l, &mut r);
                    for x in l.iter().chain(&r) {
                        assert!(x.is_finite(), "{}: not finite", e.preset.name);
                        peak = peak.max(x.abs());
                    }
                }
                println!("{:24} note {note:3} vel {velocity:.1}: peak {:6.1} dB", e.preset.name, 20.0 * peak.log10());
                assert!(peak > 1e-3 && peak < 1.5, "{} note {note}: peak {peak}", e.preset.name);
            }
        }
    }
}

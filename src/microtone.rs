//! 微分音: 「ドとミの間の5段階」のような文から、鍵盤の音律を作る。
//!
//! 2 つの音のあいだを N 等分した音程を 1 鍵ぶんの幅にし、鍵に並べる。並べ方は 2 通り:
//! - 鍵盤全体: 初めの音の鍵を基準に、鍵盤全体をその幅で並べ直す（「C4 と E4 の間を 5 等分」なら
//!   1 鍵 = 80 セント。C4 はそのまま C4、C#4 の鍵が C4 + 80 セント、… F4 の鍵がちょうど E4）
//! - 鍵に割り当て: 指定した鍵（ふだん使わない低音など）から N + 1 個の鍵にだけ並べ、
//!   ほかの鍵は 12 平均律のまま
//!
//! 読める書き方の例:
//! - `ドとミの間の5段階` `ドからミを5等分` `ド#とソの間を7分割`（ひらがな・カタカナ・全角も可）
//! - `C4とE4の間の5階` `between C and E in 5 steps` `C4-E4 5` `Bb3 to D4, 3`
//! - 日本音名: `ハとホの間の5段階` `嬰ハとト`、オクターブ上下: `ドと高いド` `低いラとド`
//! - `24平均律` `19 EDO`（C4 から 1 オクターブを N 等分）
//!
//! オクターブを書かなければ 4（C4 = 中央のド）。終わりの音が初めの音以下なら 1 オクターブ上とみなす。

use serde::{Deserialize, Serialize};

use crate::patch::MicroMap;

/// 1 段の最小の幅 [半音]（1 セント）
const MIN_STEP: f32 = 0.01;
const MAX_STEPS: u32 = 96;

/// 読み取った指定: 鍵 `from` から `to` まで（MIDI ノート番号）を `steps` 等分
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub from: i32,
    pub to: i32,
    pub steps: u32,
}

impl Request {
    /// 1 鍵ぶんの音程 [半音]
    pub fn step(&self) -> f32 {
        (self.to - self.from) as f32 / self.steps as f32
    }

    /// 鍵 `first_key` から並べたときの、初めの音から終わりの音までの (鍵, 高さ) の列
    /// （steps + 1 個）。鍵が 127 を超える分は含まない
    pub fn pitches(&self, first_key: i32) -> impl Iterator<Item = (u8, f32)> + '_ {
        (0..=self.steps as i32).filter_map(move |i| {
            let key = first_key + i;
            (0..=127).contains(&key).then(|| (key as u8, self.from as f32 + i as f32 * self.step()))
        })
    }

    pub fn describe(&self) -> String {
        format!(
            "{} -> {} in {} steps of {:.1} cents",
            note_name(self.from),
            note_name(self.to),
            self.steps,
            self.step() * 100.0,
        )
    }

    /// この指定の設定。並べ方（`mapped`, `map_key`）は `prev` のものを引き継ぐ
    pub fn tuning(&self, text: &str, prev: &MicroTuning) -> MicroTuning {
        MicroTuning {
            text: text.to_owned(),
            active: true,
            anchor: self.from as f32,
            step: self.step(),
            count: self.steps + 1,
            ..prev.clone()
        }
    }
}

/// プロジェクトに保存する微分音の設定
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MicroTuning {
    /// 入力された文
    pub text: String,
    pub active: bool,
    /// 基準の鍵（この鍵は 12 平均律と同じ高さ）
    pub anchor: f32,
    /// 1 鍵ぶんの音程 [半音]
    pub step: f32,
    /// できた音の数（初めの音と終わりの音を含む）
    #[serde(default)]
    pub count: u32,
    /// true: 鍵 `map_key` から `count` 個の鍵にだけ割り当てる。false: 鍵盤全体を並べ直す
    #[serde(default)]
    pub mapped: bool,
    #[serde(default = "default_map_key")]
    pub map_key: u8,
}

/// 割り当て先の既定: C1（88 鍵の低いほうで、ふだんあまり使わない）
pub const DEFAULT_MAP_KEY: u8 = 24;

fn default_map_key() -> u8 {
    DEFAULT_MAP_KEY
}

impl Default for MicroTuning {
    fn default() -> Self {
        Self {
            text: String::new(),
            active: false,
            anchor: 60.0,
            step: 1.0,
            count: 0,
            mapped: false,
            map_key: DEFAULT_MAP_KEY,
        }
    }
}

impl MicroTuning {
    /// DSP に渡す割り当て。無効なら 12 平均律（音声スレッドで呼ぶので確保をしない）
    pub fn map(&self) -> MicroMap {
        if !(self.active && self.step.is_finite() && self.step >= MIN_STEP) {
            return MicroMap::EQUAL;
        }
        let keys = self.mapped.then(|| {
            let first = self.map_key.min(127);
            (first, self.count.clamp(1, 128 - first as u32) as u8)
        });
        MicroMap { anchor: self.anchor, step: self.step, keys }
    }

    /// 初めの音を鳴らす鍵
    pub fn first_key(&self) -> i32 {
        if self.mapped {
            self.map_key as i32
        } else {
            self.anchor as i32
        }
    }
}

pub fn note_name(note: i32) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[note.rem_euclid(12) as usize], note.div_euclid(12) - 1)
}

/// 端数のある高さを「いちばん近い音名 ± セント」で書く
pub fn pitch_name(pitch: f32) -> String {
    let nearest = pitch.round();
    let cents = ((pitch - nearest) * 100.0).round() as i32;
    if cents == 0 {
        note_name(nearest as i32)
    } else {
        format!("{}{:+}c", note_name(nearest as i32), cents)
    }
}

/// 鍵の名前（「C1」「ド2」など）を MIDI ノート番号にする
pub fn parse_key(text: &str) -> Option<u8> {
    let chars = normalize(text.trim());
    let i = skip_spaces(&chars, 0);
    let (note, end) = parse_note(&chars, i)?;
    (skip_spaces(&chars, end) == chars.len() && (0..=127).contains(&note.key)).then_some(note.key as u8)
}

pub fn parse(text: &str) -> Result<Request, String> {
    let chars = normalize(text);
    let (pair, span) = match find_pair(&chars) {
        Some((a, b, span)) => (Some((a, b)), span),
        None => (None, (0, 0)),
    };
    let rest: Vec<char> = chars[..span.0].iter().chain(&chars[span.1..]).copied().collect();
    let steps = find_number(&rest);

    let (from, to) = match pair {
        Some((a, b)) => order(a, b),
        None => {
            let lower: String = rest.iter().collect::<String>().to_lowercase();
            if steps.is_some() && ["平均律", "edo", "tet", "等分平均"].iter().any(|k| lower.contains(k)) {
                (60, 72)
            } else {
                return Err("Write two notes, e.g. \"C4 to E4 in 5 steps\"".into());
            }
        }
    };
    let steps = steps.ok_or("Write how many steps, e.g. \"in 5 steps\"")?;
    if steps == 0 || steps > MAX_STEPS {
        return Err(format!("Steps must be 1..{MAX_STEPS}"));
    }
    if !(0..=127).contains(&from) || !(0..=127).contains(&to) {
        return Err("Notes are out of the MIDI range".into());
    }
    let req = Request { from, to, steps };
    if req.step() < MIN_STEP {
        return Err("Steps are smaller than 1 cent".into());
    }
    Ok(req)
}

/// 読み取った 1 つの音
#[derive(Clone, Copy, Debug)]
struct Note {
    /// MIDI ノート番号
    key: i32,
    /// オクターブを数字で書いたか
    explicit: bool,
}

/// 初めの音と終わりの音を、低い → 高いの順に並べる
fn order(a: Note, b: Note) -> (i32, i32) {
    let mut to = b.key;
    if to <= a.key && !b.explicit {
        while to <= a.key {
            to += 12;
        }
        return (a.key, to);
    }
    if to == a.key {
        return (a.key, a.key + 12);
    }
    (a.key.min(to), a.key.max(to))
}

fn normalize(text: &str) -> Vec<char> {
    text.chars()
        .map(|c| match c {
            // 全角英数・記号 → 半角
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{3000}' => ' ',
            '♯' => '#',
            '♭' => 'b',
            '〜' => '~',
            '−' | '–' | '—' => '-',
            _ => c,
        })
        .collect()
}

fn starts_with(chars: &[char], i: usize, s: &str) -> bool {
    s.chars().enumerate().all(|(k, c)| chars.get(i + k) == Some(&c))
}

fn skip_spaces(chars: &[char], mut i: usize) -> usize {
    while chars.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    i
}

fn is_ascii_letter(c: Option<&char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphabetic())
}

/// 位置 `i` から始まる音を読む。読めたら (音, 終わりの位置)
fn parse_note(chars: &[char], i: usize) -> Option<(Note, usize)> {
    let mut j = i;
    let mut octave_shift = 0;
    for (word, shift) in [("高い", 1), ("上の", 1), ("低い", -1), ("下の", -1)] {
        if starts_with(chars, j, word) {
            octave_shift = shift;
            j = skip_spaces(chars, j + word.chars().count());
            break;
        }
    }
    let mut accidental = 0;
    for (word, acc) in [("嬰", 1), ("変", -1)] {
        if starts_with(chars, j, word) {
            accidental = acc;
            j += 1;
            break;
        }
    }

    // 階名（カタカナ・ひらがな）、日本音名（カタカナ）
    const KANA: [(&str, i32); 22] = [
        ("ファ", 5), ("ふぁ", 5), ("ティ", 11), ("てぃ", 11),
        ("ド", 0), ("ど", 0), ("レ", 2), ("れ", 2), ("ミ", 4), ("み", 4),
        ("ソ", 7), ("そ", 7), ("ラ", 9), ("ら", 9), ("シ", 11), ("し", 11),
        ("ハ", 0), ("ニ", 2), ("ホ", 4), ("ヘ", 5), ("ト", 7), ("イ", 9),
    ];
    let mut pc = None;
    let mut letter = false;
    for (word, p) in KANA.iter().chain([("ロ", 11)].iter()) {
        if starts_with(chars, j, word) {
            pc = Some(*p);
            j += word.chars().count();
            break;
        }
    }
    if pc.is_none() {
        // 英語の音名（単語の途中の文字は音名とみなさない）
        let c = *chars.get(j)?;
        if j > 0 && is_ascii_letter(chars.get(j - 1)) {
            return None;
        }
        pc = Some(match c.to_ascii_uppercase() {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        });
        letter = true;
        j += 1;
    }

    // 変化記号（2 つまで）
    for _ in 0..2 {
        if starts_with(chars, j, "#") {
            accidental += 1;
            j += 1;
        } else if starts_with(chars, j, "b") && !is_ascii_letter(chars.get(j + 1)) {
            accidental -= 1;
            j += 1;
        } else if let Some((w, a)) =
            [("シャープ", 1), ("しゃーぷ", 1), ("フラット", -1), ("ふらっと", -1)].iter().find(|(w, _)| starts_with(chars, j, w))
        {
            accidental += a;
            j += w.chars().count();
        }
    }

    // オクターブ（数字 1 桁。−1 も可）
    let mut octave = 4;
    let mut explicit = false;
    if starts_with(chars, j, "-") && chars.get(j + 1) == Some(&'1') && !chars.get(j + 2).is_some_and(|c| c.is_ascii_digit()) {
        octave = -1;
        explicit = true;
        j += 2;
    } else if let Some(d) = chars.get(j).and_then(|c| c.to_digit(10)) {
        if !chars.get(j + 1).is_some_and(|c| c.is_ascii_digit()) {
            octave = d as i32;
            explicit = true;
            j += 1;
        }
    }
    if letter && is_ascii_letter(chars.get(j)) {
        return None;
    }
    let key = 12 * (octave + 1) + pc? + accidental + 12 * octave_shift;
    Some((Note { key, explicit }, j))
}

/// 「音 + つなぎの言葉 + 音」を探す。見つかれば (初めの音, 終わりの音, 文中の範囲)
fn find_pair(chars: &[char]) -> Option<(Note, Note, (usize, usize))> {
    const JOINERS: [&str; 13] = ["から", "と", "~", "->", "→", "-", "...", "..", "、", ",", "・", "to", "and"];
    for i in 0..chars.len() {
        let Some((a, end_a)) = parse_note(chars, i) else { continue };
        let j = skip_spaces(chars, end_a);
        for joiner in JOINERS {
            if !starts_with(chars, j, joiner) {
                continue;
            }
            let after = j + joiner.chars().count();
            if joiner.chars().all(|c| c.is_ascii_alphabetic()) && is_ascii_letter(chars.get(after)) {
                continue;
            }
            let k = skip_spaces(chars, after);
            if let Some((b, end_b)) = parse_note(chars, k) {
                return Some((a, b, (i, end_b)));
            }
        }
    }
    None
}

/// 最初の数（算用数字か漢数字）
fn find_number(chars: &[char]) -> Option<u32> {
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let mut n: u32 = 0;
            while let Some(d) = chars.get(i).and_then(|c| c.to_digit(10)) {
                n = n.saturating_mul(10).saturating_add(d);
                i += 1;
            }
            return Some(n);
        }
        if kanji_digit(chars[i]).is_some() {
            let start = i;
            while i < chars.len() && kanji_digit(chars[i]).is_some() {
                i += 1;
            }
            return Some(kanji_number(&chars[start..i]));
        }
        i += 1;
    }
    None
}

fn kanji_digit(c: char) -> Option<u32> {
    "〇一二三四五六七八九十百".chars().position(|k| k == c).map(|p| p as u32)
}

/// 漢数字（百まで）: 「五」「十二」「二十四」「百」
fn kanji_number(chars: &[char]) -> u32 {
    let mut total = 0;
    let mut digit = 0;
    for &c in chars {
        match kanji_digit(c) {
            Some(10) => {
                total += digit.max(1) * 10;
                digit = 0;
            }
            Some(11) => {
                total += digit.max(1) * 100;
                digit = 0;
            }
            Some(d) => digit = digit * 10 + d,
            None => {}
        }
    }
    total + digit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Request {
        parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn the_original_request() {
        let r = p("ドとミの間の5階微分音くれ");
        assert_eq!(r, Request { from: 60, to: 64, steps: 5 });
        assert!((r.step() * 100.0 - 80.0).abs() < 1e-3);
        let keys: Vec<u8> = r.pitches(60).map(|(k, _)| k).collect();
        assert_eq!(keys, vec![60, 61, 62, 63, 64, 65]);
        let last = r.pitches(60).last().unwrap().1;
        assert!((last - 64.0).abs() < 1e-4);
    }

    #[test]
    fn whole_keyboard_and_mapped_keys() {
        let r = p("ドとミの間の5段階");
        let whole = r.tuning("", &MicroTuning::default()).map();
        assert_eq!(whole.pitch(60), 60.0);
        assert!((whole.pitch(65) - 64.0).abs() < 1e-4);
        assert!((whole.pitch(55) - 56.0).abs() < 1e-4);

        let prev = MicroTuning { mapped: true, map_key: 24, ..MicroTuning::default() };
        let mapped = r.tuning("", &prev).map();
        assert_eq!(mapped.keys, Some((24, 6)));
        assert_eq!(mapped.pitch(24), 60.0);
        assert!((mapped.pitch(25) - 60.8).abs() < 1e-4);
        assert!((mapped.pitch(29) - 64.0).abs() < 1e-4);
        // 割り当てた鍵の外は 12 平均律のまま
        for k in [23u8, 30, 60, 65, 108] {
            assert_eq!(mapped.pitch(k), k as f32);
        }
        // 鍵盤の端からはみ出す分は割り当てない
        let top = r.tuning("", &MicroTuning { map_key: 125, ..prev }).map();
        assert_eq!(top.keys, Some((125, 3)));

        let off = MicroTuning { active: false, ..r.tuning("", &MicroTuning::default()) };
        assert_eq!(off.map(), MicroMap::EQUAL);
    }

    #[test]
    fn many_spellings() {
        assert_eq!(p("どとみのあいだを５等分"), Request { from: 60, to: 64, steps: 5 });
        assert_eq!(p("ドからミを五段階で"), Request { from: 60, to: 64, steps: 5 });
        assert_eq!(p("C4とE4の間の5階"), Request { from: 60, to: 64, steps: 5 });
        assert_eq!(p("between C and E in 5 steps"), Request { from: 60, to: 64, steps: 5 });
        assert_eq!(p("C4-E4 5"), Request { from: 60, to: 64, steps: 5 });
        assert_eq!(p("Bb3 to D4, 3"), Request { from: 58, to: 62, steps: 3 });
        assert_eq!(p("ド#とソの間を7分割"), Request { from: 61, to: 67, steps: 7 });
        assert_eq!(p("ハとホの間の5段階"), Request { from: 60, to: 64, steps: 5 });
        assert_eq!(p("嬰ハとト 3"), Request { from: 61, to: 67, steps: 3 });
        assert_eq!(p("ファシャープとラ 2"), Request { from: 66, to: 69, steps: 2 });
    }

    #[test]
    fn octaves() {
        // 終わりの音が下なら 1 オクターブ上へ
        assert_eq!(p("ラとドの間の4段階"), Request { from: 69, to: 72, steps: 4 });
        assert_eq!(p("ドとドを十二等分"), Request { from: 60, to: 72, steps: 12 });
        assert_eq!(p("ドと高いドの間を24段階"), Request { from: 60, to: 72, steps: 24 });
        assert_eq!(p("低いラとド 3"), Request { from: 57, to: 60, steps: 3 });
        // オクターブを書いて逆順なら入れ替える
        assert_eq!(p("E5 to C5 in 2 steps"), Request { from: 72, to: 76, steps: 2 });
    }

    #[test]
    fn equal_temperaments() {
        assert_eq!(p("24平均律"), Request { from: 60, to: 72, steps: 24 });
        assert_eq!(p("19 EDO"), Request { from: 60, to: 72, steps: 19 });
    }

    #[test]
    fn errors() {
        assert!(parse("ドとミ").is_err());
        assert!(parse("こんにちは").is_err());
        assert!(parse("ドとミの間の0段階").is_err());
        assert!(parse("ドとミの間の500段階").is_err());
    }

    #[test]
    fn key_names() {
        assert_eq!(parse_key("C1"), Some(24));
        assert_eq!(parse_key(" ド2 "), Some(36));
        assert_eq!(parse_key("A0"), Some(21));
        assert_eq!(parse_key("C1 x"), None);
    }

    #[test]
    fn kanji_numbers() {
        let k = |s: &str| kanji_number(&s.chars().collect::<Vec<_>>());
        assert_eq!(k("五"), 5);
        assert_eq!(k("十"), 10);
        assert_eq!(k("十二"), 12);
        assert_eq!(k("二十四"), 24);
        assert_eq!(k("百"), 100);
    }

    #[test]
    fn names() {
        assert_eq!(pitch_name(60.8), "C#4-20c");
        assert_eq!(pitch_name(64.0), "E4");
    }
}

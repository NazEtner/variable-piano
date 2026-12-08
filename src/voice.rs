//! 1 鍵ぶんの発音体（docs/DESIGN.md §2, §3.3-1〜5）。
//!
//! 1 ボイス = 1 鍵 = 1〜3 本の弦（各弦に垂直・水平の 2 偏波）。
//! 全オシレータのモード列を共通の駒で結合し、ハンマーをサンプル単位で衝突させる。

pub mod hammer;
pub mod modes;
pub mod noise;
pub mod tension;

use std::f32::consts::{PI, TAU};

use crate::patch::Patch;
use crate::physics::{bridge, damping, dispersion, string_props::StringProps};
use crate::util::rng::{hash_bipolar, Rng};
use hammer::Hammer;
use modes::{ModeBank, MAX_MODES, MAX_OSC, MAX_STRINGS};
use crate::body::frame::{FrameBody, N_DRIVES};
use noise::{DamperRub, Thud, KEYBED, KEY_RETURN};
use tension::TensionMod;

/// 水平偏波が駒に伝える力の割合（垂直 = 1）
const HORIZONTAL_COUPLING: f32 = 0.35;
/// 出力の正規化目標（最強打でもピークが 1 を超えにくい大きさ）
const OUTPUT_LEVEL: f32 = 0.042;
/// 駒への損失率のスケール（無次元アドミタンスの大きさ）
const BRIDGE_ADMITTANCE_SCALE: f32 = 0.006;
/// 弦 1 本あたりのハンマー質量 = 全質量 / 本数^split。split は C4 以下で HAMMER_MASS_SPLIT、
/// C7 で HAMMER_MASS_SPLIT_TOP になるよう滑らかにつなぐ。
/// 中低音で 1（等分）だと軽すぎて mf から明るく、第 2 倍音が基音より強くなる。0（全質量）だと
/// 接触時間が弦の反射で決まってしまい、強く弾いても明るくならない。実録音に合わせた値。
/// 高音では弦が軽く、0.3 のままだと接触時間（C6 で約 1 ms）が周期より長くなって
/// 第 3 倍音から上がほとんど出ず、サイン波に近い（エレピのような）音になる。そこで等分に近づける
/// （1 まで上げると、実録音の C6 より第 2・3 倍音が 10 dB 以上強くなる）
const HAMMER_MASS_SPLIT: f32 = 0.3;
const HAMMER_MASS_SPLIT_TOP: f32 = 0.45;
/// 弦ごとのハンマーの当たる速さのばらつき（割合）
/// （大きいほど逆相の成分が増え、後に長く残る響きが強くなる。0.2 では C4 の 2〜4 s が実録音より 7 dB ほど弱かった）
const HAMMER_UNEVENNESS: f32 = 0.3;
/// 中音域より下で駒の結合を弱める傾き（f₁ の比のべき）
const BASS_COUPLING_SLOPE: f32 = 0.25;
/// 中音域より上で駒の結合を弱める傾き（f₁ の比のべき）。−1.2 では C6 の基音が
/// 実録音の 3 倍近い速さで減衰した
const TREBLE_COUPLING_SLOPE: f32 = -2.0;
/// ハンマーのフェルトが弦に当たる幅 [m]
const HAMMER_WIDTH: f32 = 0.01;
/// 弦ごとの打点のずれ（打点に対する割合）
const STRIKE_SPREAD: f32 = 0.04;
/// 弦ごとの非調和性のばらつき（割合）。同じ鍵の弦でも太さや張りが少しずつ違う。
/// これがないと弦どうしのずれが全部の部分音で同じ cent になり、うなりの谷が全部の部分音を
/// 規則正しく掃いていく（フェイザーやコーラスのような、作り物っぽいうねりになる）
const INHARMONICITY_SPREAD: f32 = 0.01;
/// 部分音ごとの、弦どうしのずれのばらつき [cent]。実物では駒や響板のモードとの結合で、
/// 部分音ごとにずれ方が不規則に変わる。非調和性のばらつきだけでは、ずれが次数に対して
/// 滑らかに変わるので、うなりの谷が双曲線状に掃いていくのが残る
const PARTIAL_DETUNE_SPREAD: f32 = 0.25;
/// C5 から上で弦どうしのずれを Detune の何倍にするか（C4 は 1 倍、その間は滑らかにつなぐ）。
/// cent で同じずれだと Hz では高音ほど広がるが、それでも足りない: 0.2 cent では C5 の弦どうしの
/// ずれが 0.06 Hz で、うなりの 1 周期が十数秒かかる。鳴っている間に揺れが出ず、部分音がどれも
/// 同じ速さの指数関数で減っていく（加算合成のような音）。C5〜C6 で約 1 cent にすると、包絡の起伏と
/// 二段減衰が実録音の C4・C6 と同じくらいになった。C4 以下は、ずれを広げると部分音の多い音で
/// うなりの谷が掃いていくように聞こえるので、Detune の値のままにする
const DETUNE_TREBLE_SCALE: f32 = 5.0;
/// 打鍵ごとのばらつき（上の鍵ごとに決まったばらつきに足す）。同じ鍵を同じ強さで連打しても
/// 毎回少しずつ違う音にする（全く同じ音が続くと、サンプル音源の連打のように機械的に聞こえる）。
/// 弦ごとのハンマーの当たる速さ（割合）、打点（打点に対する割合）、水平偏波への入り方（割合）
const STRIKE_VARIATION_VELOCITY: f32 = 0.06;
const STRIKE_VARIATION_POS: f32 = 0.015;
const STRIKE_VARIATION_POL: f32 = 0.3;
/// 弦の本数ごとの音量の補正 [dB]（1, 2, 3 本）。1/√本数 の正規化だけでは、1 本の弦は 3 本より
/// 5.5 dB、2 本は 0.8 dB 小さかった（ハンマーの質量の分け方と、弦どうしの結合の違い）。
/// 弦の本数が変わる鍵（F1 → F#1 など）で音量の段がつかないよう、測った差を戻す
const STRING_COUNT_GAIN_DB: [f32; MAX_STRINGS] = [5.5, 0.8, 0.0];
/// 出力への寄与がこれ（約 −114 dB）を下回ったモードは計算しない
const LIVE_MODE_THRESHOLD: f32 = 2e-6;
/// ダンパーのフェルトが弦に触れる位置（弦長に対する割合、アグラフ側から）
const DAMPER_POS: f32 = 0.17;
/// ダンパーが降りてから押しつけ終わるまで [s]。この間に減衰が 0 から Release の値まで増える
const DAMPER_LAND_TIME: f32 = 0.015;
/// ダンパーは高い部分音ほどよく止める: σ_n = σ_release · (1 + DAMPER_HF·(√(f_n/f₁) − 1))
const DAMPER_HF: f32 = 0.5;
/// ハーフペダル（フェルトが軽く触れているだけ）で、高い部分音をさらに強く止める割合。
/// 軽く触れたフェルトは振幅の大きい基音は止めきれず、細かく揺れる高い部分音から先に消す
const HALF_DAMPER_HF: f32 = 1.5;
/// ウナ・コルダ（CC67）で、ハンマーがずれて 3 本目の弦に当たらなくなる割合
const UNA_CORDA_MISS: f32 = 0.9;
/// 2 本弦の鍵では、ずれたハンマーの端が 2 本目の弦に当たる。その弱まり方
const UNA_CORDA_MISS_BICHORD: f32 = 0.35;
/// ウナ・コルダで、弦の溝がついていない柔らかいフェルトに当たる分の Hardness の下がり方
const UNA_CORDA_SOFTEN: f32 = 0.2;
/// ダンパーが弦を擦る力の大きさ（ダンパーの位置での弦の復元力 × 振幅 に対する割合、
/// C4・Noise = 1 のとき）。弦に入る量は f₁ に比例するので、その分を戻して音域によらずそろえる
const DAMPER_RUB: f32 = 0.3;
/// 打鍵時の筐体へのノック（ハンマーの力）の大きさ（Noise = 1 のとき、弦の音に対する比）。
/// 打鍵の雑音はほぼ聞こえない程度がよい（実録音の値まで上げると、曲では打鍵音が目立ちすぎた）
const KNOCK_LEVEL: f32 = 0.05;
/// C4 より上でノックを大きくする傾き（f₁ の比のべき、実録音で確かめた C6 で頭打ち）。高音は弦の音が小さく短いので、
/// 実物では打撃音（響板と枠が鳴る「ゴン」「コツ」）の割合が大きい。実録音の C6 は打鍵直後 60 ms の
/// 部分音の間（150 Hz〜2 kHz）に、C4 の傾きのままの合成音より 8〜15 dB 多くの音を含んでいた
const KNOCK_TREBLE_SLOPE: f32 = 2.25;
/// ノックの高い「コツ」の大きさ。力の変化（衝撃の鋭さ）で枠・アクションの共振（`FrameBody`）を叩く
/// （力そのものは滑らかなので、それだけでは高域が出ない）。以前は力の変化を振幅にしたホワイトノイズを
/// 響板に直接入れていたが、響板の高域はすぐ止まるので数 ms の「チッ」になり、実録音の「コッ」
/// （1.5〜4 kHz が 15 ms ほど続き、約 120 ms で減る）と質感が違った
const KNOCK_HF: f32 = 1.0;
/// 枠・アクションの共振を叩く大きさ（力そのものは低い「ゴン」として響板に直接入れる）
const KNOCK_RING: f32 = 0.035;
/// 鍵が棚板に当たる音の大きさ（Noise = 1、ベロシティ 1 のとき）
const KEYBED_LEVEL: f32 = 0.012;
/// 離した鍵が戻る音の大きさ（Noise = 1 のとき）
const KEY_RETURN_LEVEL: f32 = 0.08;
/// Impact（ハンマーが弦を叩いた音の大きさ）を効かせる時間（時定数）[s]。
/// 打鍵直後は、フェルトが弦を急に動かし始めたことによる音（高い部分音の束と、急な立ち上がりで
/// 鳴る響板の「コン」）が強く、それが百数十 ms で持続する音に変わる。その間の弦の音を
/// 1 + (Impact − 1)·e^{−t/τ} 倍にする。0 % ではこの部分が消え、柔らかく立ち上がる
const IMPACT_TIME: f32 = 0.03;

pub struct Voice {
    pub note: u8,
    /// 鳴らしている高さにいちばん近い鍵（微分音では `note` と違う。音域で変わる量に使う）
    register: u8,
    active: bool,
    key_down: bool,
    /// 発音順（ボイススティール用）
    pub age: u64,

    props: StringProps,
    n_strings: usize,
    use_pol: bool,
    /// ハンマーが水平偏波にも入れる力の割合（打撃方向のわずかなずれ）
    pol_excite: f32,
    /// 今回の打鍵のばらつき: 弦ごとの打点の倍率、水平偏波への入り方の倍率
    strike_pos_jitter: [f32; MAX_STRINGS],
    pol_jitter: f32,
    modes: ModeBank,
    /// まだエネルギーが残っているモード数（打鍵で MAX_MODES に戻る）
    n_live: usize,
    /// strike() の途中（まだ弦が揺れていないので n_live を縮めない）
    striking: bool,
    hammer: Hammer,
    tension: TensionMod,

    /// 弦ごとの打点でのモード形（ハンマーの幅で平均した sin(nπx₀)）
    phi: [[f32; MAX_MODES]; MAX_STRINGS],
    /// ハンマー力を各モードに入れる係数 β（弦ごと、複素）
    beta_re: [[f32; MAX_STRINGS]; MAX_MODES],
    beta_im: [[f32; MAX_STRINGS]; MAX_MODES],
    /// 打点のコンプライアンス（1 サンプル後の変位 / 力）
    hammer_compliance: [f32; MAX_STRINGS],

    /// ハンマー力 [N] → 出力単位
    out_gain: f32,
    /// ベロシティのうち、音色ではなく音量として掛ける倍率（`Patch::velocity_response`）。
    /// 弦・ハンマー・雑音は音色を決めるベロシティで動かし、出力だけをこの倍率で大きく・小さくする
    level: f32,
    /// 張力変調で、弦の振幅に掛けて読む倍率。叩き直しで弦の状態を `level` に合わせて
    /// 大きくしたとき、もとの音の音程の揺れまで大きくならないようにする（ふだんは 1）
    tension_amp: f32,
    knock_gain: f32,
    /// fs / 48 kHz（ノックの高域成分をサンプルレートによらない大きさにする）
    knock_rate: f32,
    /// 直前のサンプルのハンマーの力（ノックの高域成分 = 力の変化）
    last_force: f32,
    /// 衝撃を枠の入力点にどう配るか（鍵の位置で決まる）
    drive: [f32; N_DRIVES],

    /// ダンパーのフェルトが弦に当たっている度合い 0…1（0 = 離れている、1 = 押しつけ終わった）。
    /// ペダルの位置から決まる目標へ、DAMPER_LAND_TIME で全行程を動く速さで近づける
    damper: f32,
    /// ダンパーの位置でのモード形と、擦る力を各モードに入れる係数
    phi_damper: [f32; MAX_MODES],
    rub_re: [f32; MAX_MODES],
    rub_im: [f32; MAX_MODES],
    /// 擦る力 [N]（DamperRub の出力 1 あたり）
    rub_force: f32,
    rub: DamperRub,

    keybed: Thud,
    key_return: Thud,

    /// 弦の音に掛ける倍率から 1 を引いたもの（打鍵で Impact − 1、だんだん 0 へ）
    impact_excess: f32,
    /// `impact_excess` の 1 サンプルごとの減り方
    impact_decay: f32,

    peak: f32,
    quiet_blocks: u32,
}

impl Voice {
    pub fn new() -> Self {
        Self {
            note: 0,
            register: 60,
            active: false,
            key_down: false,
            age: 0,
            props: StringProps::new(60, 0.5, 1.0),
            n_strings: 1,
            use_pol: false,
            pol_excite: 0.0,
            strike_pos_jitter: [1.0; MAX_STRINGS],
            pol_jitter: 1.0,
            modes: ModeBank::new(),
            n_live: MAX_MODES,
            striking: false,
            hammer: Hammer::default(),
            tension: TensionMod::default(),
            phi: [[0.0; MAX_MODES]; MAX_STRINGS],
            beta_re: [[0.0; MAX_STRINGS]; MAX_MODES],
            beta_im: [[0.0; MAX_STRINGS]; MAX_MODES],
            hammer_compliance: [0.0; MAX_STRINGS],
            out_gain: 0.0,
            level: 1.0,
            tension_amp: 1.0,
            knock_gain: 0.0,
            knock_rate: 1.0,
            last_force: 0.0,
            drive: [0.0; N_DRIVES],
            damper: 1.0,
            phi_damper: [0.0; MAX_MODES],
            rub_re: [0.0; MAX_MODES],
            rub_im: [0.0; MAX_MODES],
            rub_force: 0.0,
            rub: DamperRub::new(2),
            keybed: Thud::new(1),
            key_return: Thud::new(3),
            impact_excess: 0.0,
            impact_decay: 0.0,
            peak: 0.0,
            quiet_blocks: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn is_key_down(&self) -> bool {
        self.key_down
    }

    /// ダンパーがおおむね弦に当たっている（ハーフペダルの半分より深く当たっている）
    pub fn is_damped(&self) -> bool {
        self.damper >= 0.5
    }

    /// 直近ブロックのピーク（ボイススティールの優先度に使う）
    pub fn loudness(&self) -> f32 {
        self.peak
    }

    pub fn kill(&mut self) {
        self.active = false;
        self.key_down = false;
        self.damper = 1.0;
        self.modes.clear();
        self.hammer.stop();
        self.tension.reset();
        self.rub.stop();
        self.keybed.stop();
        self.key_return.stop();
        self.impact_excess = 0.0;
        self.last_force = 0.0;
        self.peak = 0.0;
    }

    /// 打鍵。同じ鍵が鳴っていれば状態を残したまま叩き直す。
    pub fn strike(&mut self, note: u8, velocity: f32, age: u64, patch: &Patch, fs: f32, pedals: Pedals) {
        let (velocity, level) = patch.velocity_response(velocity);
        if !self.active || self.note != note {
            self.kill();
            self.note = note;
            self.tension_amp = 1.0;
        } else if level != self.level {
            // 叩き直し: 鳴っている音の大きさが変わらないよう、弦の状態を新しい倍率に合わせる
            // （出力は 状態 × level なので、状態を 前の level / 新しい level 倍にする）
            let r = self.level / level;
            self.modes.scale(r);
            // 弦の状態を大きくしたとき（強打の後に弱く叩き直した）は、残っている前の音が支配的。
            // その音の張力変調が元のままになるよう、振幅を読む倍率を下げる。
            // 小さくしたときは新しい打鍵が支配的なので、ふつうの倍率に戻す
            self.tension_amp = if r > 1.0 { self.tension_amp / r } else { 1.0 };
        }
        self.level = level;
        self.active = true;
        self.key_down = true;
        // 鍵を押すとダンパーはハンマーより先に上がりきる
        self.damper = 0.0;
        self.age = age;
        self.quiet_blocks = 0;
        self.n_live = MAX_MODES;
        self.striking = true;
        // ウナ・コルダではハンマーが横にずれ、弦の溝がついていない柔らかいフェルトで叩く
        let soft = pedals.soft.clamp(0.0, 1.0);
        let hardness = (patch.hardness - UNA_CORDA_SOFTEN * soft).max(0.0);
        self.props = StringProps::at(patch.pitch(note), patch.a4, hardness, patch.hammer_mass);
        self.register = patch.register(note);
        // 打鍵ごとのばらつき（発音順から決まるので、同じ演奏は同じ音で書き出される）
        let mut rng = Rng::new((age as u32).wrapping_mul(0x2545_F491) ^ note as u32);
        for j in self.strike_pos_jitter.iter_mut() {
            *j = 1.0 + STRIKE_VARIATION_POS * rng.bipolar();
        }
        self.pol_jitter = 1.0 + STRIKE_VARIATION_POL * rng.bipolar();
        self.update_coeffs(patch, fs, pedals.lift);

        self.hammer.configure(
            self.n_strings,
            self.props.hammer_mass / (self.n_strings as f32).powf(hammer_mass_split(self.register)),
            self.props.felt_k,
            self.props.felt_p,
            self.props.felt_alpha,
            fs,
        );
        // ハンマーの面は 3 本の弦に完全に平らには当たらない。弦ごとの当たり方の違いが
        // 弦どうしの逆相の動きになり、駒へ逃げにくい「後に長く残る音」（aftersound）を作る
        let v0 = hammer_velocity(velocity);
        let shift = una_corda(self.n_strings, soft);
        for s in 0..self.n_strings {
            let y = self.string_displacement(s);
            let unevenness = 1.0
                + HAMMER_UNEVENNESS * hash_bipolar(self.note as u32, 32 + s as u32)
                + STRIKE_VARIATION_VELOCITY * rng.bipolar();
            self.hammer.start(s, y, v0 * unevenness * shift[s]);
        }
        // β と打点コンプライアンスはハンマーが動いているときだけ計算するので、もう一度
        self.update_coeffs(patch, fs, pedals.lift);

        // ハンマーが弦を叩いた音の大きさ（叩き直しでは、鳴っていた音にもしばらく掛かる）
        self.impact_excess = patch.impact.max(0.0) - 1.0;
        self.impact_decay = (-1.0 / (IMPACT_TIME * fs)).exp();
        self.striking = false;

        // 鍵が棚板に当たる音。強く弾くほど大きく、ハンマーが弦に当たるのとほぼ同時
        self.rub.stop();
        let v2 = velocity * velocity;
        self.keybed.trigger(patch.noise * patch.keybed_level * KEYBED_LEVEL * v2 * self.level, &KEYBED, 0.002, fs);
    }

    /// 離鍵。ペダルが踏まれていればダンパーは降りない。
    pub fn release(&mut self, patch: &Patch, fs: f32) {
        if !self.key_down {
            return;
        }
        self.key_down = false;
        // 鍵が上の止めに戻る音（ダンパーが降りたすぐ後）
        self.key_return.trigger(patch.noise * patch.key_return_level * KEY_RETURN_LEVEL, &KEY_RETURN, 0.035, fs);
    }

    /// 32 サンプルごとの係数再計算（§2: 係数は 32 サンプルごと）。
    /// `pedal_lift` はペダル（サステイン・ソステヌート）がこの鍵のダンパーを上げている度合い 0…1
    pub fn update_coeffs(&mut self, patch: &Patch, fs: f32, pedal_lift: f32) {
        // --- ダンパー ---
        // 最高音域の鍵にはダンパーがない（離しても自然に減衰するまで鳴る）。
        // 押さえている鍵のダンパーは上がりきっている。それ以外はペダルの位置で、
        // ハーフペダルではフェルトが弦に軽く触れたままになる
        let target = if !patch.has_damper(self.note) || self.key_down {
            0.0
        } else {
            1.0 - pedal_lift.clamp(0.0, 1.0)
        };
        // フェルトはすぐには押しつけられない（上がるのも同じ速さ）。7 bit の CC64 で
        // ペダルが段々に動いても、減衰が急に変わらないようにする
        let step = crate::engine::BLOCK as f32 / (DAMPER_LAND_TIME * fs);
        let landing = self.damper == 0.0 && target > 0.0;
        self.damper = if target > self.damper {
            (self.damper + step).min(target)
        } else {
            (self.damper - step).max(target)
        };

        let p = &self.props;
        let f1 = p.f1;
        let log_b = patch.log_b_for(self.note);
        let b = 10f32.powf(log_b);
        let clamp = patch.clamp;

        // --- 弦と偏波の構成 ---
        // 弦の本数は音域で決まる（最低音域は 1 本、低音は 2 本）
        let n_str = patch.strings_for(self.note).clamp(1, MAX_STRINGS);
        let use_pol = patch.polarization > 1e-3;
        if (n_str, use_pol) != (self.n_strings, self.use_pol) {
            // 水平偏波の並び位置が変わるので、ずれる部分の状態は捨てる
            self.modes.clear_osc_from(n_str.min(self.n_strings));
        }
        self.n_strings = n_str;
        self.use_pol = use_pol;
        self.pol_excite = if use_pol { 0.2 * patch.polarization * self.pol_jitter } else { 0.0 };
        let n_osc = if use_pol { 2 * n_str } else { n_str };

        // 弦ごとのデチューン（cent）。鍵ごとに決まった小さなばらつきを足す
        let d = patch.detune_cents * detune_register_scale(self.register);
        let mut cents = [0.0f32; MAX_OSC];
        for s in 0..n_str {
            let base = match n_str {
                1 => 0.0,
                2 => [-0.5, 0.5][s] * d,
                _ => [-1.0, 0.0, 1.0][s] * d,
            };
            let jitter = 0.15 * d * hash_bipolar(self.note as u32, s as u32);
            cents[s] = base + jitter;
            if use_pol {
                // 水平偏波は駒の支え方が違うのでわずかに音程がずれる
                cents[n_str + s] = cents[s] + 0.4 * patch.polarization;
            }
        }
        let mut b_spread = [1.0f32; MAX_STRINGS];
        for (s, b) in b_spread.iter_mut().enumerate().take(n_str) {
            *b = 1.0 + INHARMONICITY_SPREAD * hash_bipolar(self.note as u32, 64 + s as u32);
        }
        let mut detune = [1.0f32; MAX_OSC];
        let mut max_detune = 1.0f32;
        for j in 0..n_osc {
            detune[j] = 2f32.powf(cents[j] / 1200.0);
            max_detune = max_detune.max(detune[j]);
        }

        // --- 張力変調（§3.3-4）---
        let mut eps = self.tension.update(
            &self.modes,
            n_str,
            use_pol,
            patch.tension_mod * self.tension_amp * self.tension_amp,
            p,
        );
        // 同じ鍵の弦は駒でつながり、音程の上がり下がりもほぼそろって動く。弦ごとの振幅の差
        // （ハンマーの当たり方のばらつき）で別々に上がり下がりさせると、弦どうしのずれが時間とともに
        // 変わり、うなりの谷が曲線を描いて掃いていく（フェイザーのような、作り物っぽいうねりになる）。
        // そこで全弦の平均を使う
        let mean_eps = eps[..n_str].iter().sum::<f32>() / n_str as f32;
        eps[..n_str].fill(mean_eps);

        // --- 有効なモード数（ナイキスト超えはミュート）---
        let limit = (0.45 * fs).min(18_000.0);
        let mut n_act = 0;
        let mut ratio_t = [0.0f32; MAX_MODES];
        let mut ratio_e = [0.0f32; MAX_MODES];
        for k in 0..MAX_MODES {
            let (t, e) = dispersion::ratio_sq_terms(k + 1, b, clamp);
            if f1 * (t + e).sqrt() * max_detune >= limit {
                break;
            }
            ratio_t[k] = t;
            ratio_e[k] = e;
            n_act = k + 1;
        }
        if !self.hammer.is_active() && !self.striking {
            self.n_live = self.n_live.min(self.modes.live_modes(LIVE_MODE_THRESHOLD));
        }
        let n_act = n_act.min(self.n_live);
        self.modes.set_active(n_act, n_osc);

        // --- 減衰 ---
        let sigma1 = damping::sigma_from_t60(damping::fundamental_t60(patch.decay, f1));
        let sigma_release = damping::sigma_from_t60(patch.release);

        // --- 各オシレータのモード係数 ---
        for (j, &det) in detune.iter().enumerate().take(n_osc) {
            let s = j % n_str;
            let horizontal = j >= n_str;
            self.modes.u[j] = if horizontal { HORIZONTAL_COUPLING } else { 1.0 };
            // 水平偏波は内部損失がやや小さい（後に長く残る成分）
            let sig_scale = if horizontal { 0.8 } else { 1.0 };
            for k in 0..n_act {
                let jitter = 1.0 + PARTIAL_DETUNE_SPREAD / 1731.234 * hash_bipolar(self.note as u32 * 8 + j as u32, 128 + k as u32);
                let ratio = (ratio_t[k] * (1.0 + eps[s]) + ratio_e[k] * b_spread[s]).sqrt() * det * jitter;
                let f = f1 * ratio;
                let damper = damper_sigma(sigma_release, self.damper, ratio);
                let sigma = damping::mode_sigma(sigma1 * sig_scale, patch.hf_damp, f) + damper;
                self.modes.set_mode(j, k, TAU * f / fs, (-sigma / fs).exp());
            }
        }

        // --- 駒の結合（§3.3-1）---
        let size_scale = body_size_scale(patch.body_size);
        // 駒への逃げやすさは中音域で最大。高音は短い弦が駒の硬い部分に、
        // 低音は重い低音駒につながっているので、どちらも逃げにくい（実録音の減衰に合わせた）
        let rel = f1 / 261.6;
        let register = if rel > 1.0 { rel.powf(TREBLE_COUPLING_SLOPE) } else { rel.powf(BASS_COUPLING_SLOPE) };
        let y_scale = 2.0 * f1 / fs * patch.bridge_coupling * BRIDGE_ADMITTANCE_SCALE * register;
        let sum_u2: f32 = self.modes.u[..n_osc].iter().map(|u| u * u).sum();
        for k in 0..n_act {
            let f = f1 * (ratio_t[k] + ratio_e[k]).sqrt();
            let y = bridge::admittance(f, size_scale) * y_scale;
            // 安定のため、対称モードに加わる減衰が 1 サンプルで 20% を超えないようにする
            let mag = y.norm() * sum_u2;
            let y = if mag > 0.2 { y * (0.2 / mag) } else { y };
            self.modes.set_coupling(k, y.re, y.im);
        }

        // --- 出力（駒にかかる力）の重み ---
        // 弦の端の力 = M ω_n² / (nπ) · q_n （理想弦なら T·nπ/L·q_n に一致）
        let w1 = 2.0 * PI * f1;
        let f_ref = p.tension * p.wavenumber() / w1; // 1 m/s で打ったときの目安 [N]
        // ハンマーは弦の本数で等分している。打鍵直後は全弦が同相なので和は本数に比例し、
        // 持続部ではほぼ本数に依らない。その間をとって 1/√本数 で正規化する
        self.out_gain = OUTPUT_LEVEL * stiffness_compensation(log_b) * register_gain(self.register) / f_ref
            / (n_str as f32).sqrt()
            * 10f32.powf(STRING_COUNT_GAIN_DB[n_str - 1] / 20.0)
            * self.level;
        self.knock_gain = KNOCK_LEVEL
            * (f1 / 261.6).clamp(1.0, 4.0).powf(KNOCK_TREBLE_SLOPE)
            * patch.noise
            * patch.knock_level
            * self.out_gain;
        self.knock_rate = fs / 48_000.0;
        if self.striking {
            self.drive = FrameBody::drive_weights(self.register);
        }
        // 打点（x₀）はアグラフ側の端 x = 0 から測り、駒は反対側の端 x = L にある。
        // そこでのモード n の傾きは cos(nπ) = (−1)ⁿ 倍になる。この符号がないと、打撃が
        // 駒まで伝わる時間（C4 で約 1.7 ms）がなくなり、打鍵の瞬間に鋭い山が出る
        for k in 0..n_act {
            let w = TAU * f1 * (ratio_t[k] + ratio_e[k]).sqrt();
            let sign = if k % 2 == 0 { -1.0 } else { 1.0 };
            self.modes.w[k] = sign * p.mass * w * w / ((k + 1) as f32 * PI) * self.out_gain;
        }

        // --- 縦振動（ファントム部分音）---
        self.tension.configure_longitudinal(p, patch.tension_mod, limit, fs, self.out_gain);

        // --- ハンマー（§3.3-3）---
        // 弦ごとに打点が少しずれ（弦の高さやハンマーの面の傾き）、ハンマーには幅がある。
        // そのため、打点の節にあたる部分音も完全には消えない
        let width = HAMMER_WIDTH / p.length;
        for s in 0..n_str {
            let x0 = patch.strike_pos
                * (1.0 + STRIKE_SPREAD * hash_bipolar(self.note as u32, 16 + s as u32))
                * self.strike_pos_jitter[s];
            for k in 0..n_act {
                let half = 0.5 * (k + 1) as f32 * PI * width;
                let sinc = if half > 1e-6 { half.sin() / half } else { 1.0 };
                self.phi[s][k] = dispersion::mode_shape(k + 1, x0) * sinc;
            }
        }
        // --- ダンパーが弦を擦る力（§3.3-6）---
        if landing || self.rub.is_active() {
            let xd = DAMPER_POS * (1.0 + 0.05 * hash_bipolar(self.note as u32, 48));
            let m = p.modal_mass();
            for k in 0..n_act {
                self.phi_damper[k] = dispersion::mode_shape(k + 1, xd);
                // 力のインパルスを各モードへ入れる係数（ハンマーの β と同じ形。力は雑音なので
                // 半サンプルの位相のずれは省く）
                let (pr, pi) = self.modes.pole(0, k);
                let omega = pi.atan2(pr) * fs; // rad/s
                self.rub_re[k] = self.phi_damper[k] / (m * omega * fs);
                self.rub_im[k] = 0.0;
            }
        }
        if landing {
            // 擦る力 ≈ 摩擦 × 押しつけ。押しつけの代わりに、ダンパーの位置での弦の振幅と
            // そこでの弦の固さ T / (L·x(1 − x)) の積を目安にする（揺れていなければ鳴らない）
            let xd = DAMPER_POS;
            let mut a2 = 0.0;
            for s in 0..n_osc {
                for k in 0..n_act {
                    let (zr, zi) = (self.modes.zr[s][k], self.modes.zi[s][k]);
                    a2 += (zr * zr + zi * zi) * self.phi_damper[k] * self.phi_damper[k];
                }
            }
            let amplitude = (a2 / n_osc as f32).sqrt();
            let stiffness = p.tension / (p.length * xd * (1.0 - xd));
            // 擦る強さは押しつけの強さ（ハーフペダルでは軽く触れるだけ）に比例させる
            self.rub_force = DAMPER_RUB * stiffness * amplitude * (261.6 / f1) * target;
            self.rub.trigger(patch.noise * patch.damper_level, 0.003, 0.03, 2500.0, fs);
        }

        if self.hammer.is_active() {
            let dt = 1.0 / fs;
            let m = p.modal_mass();
            for s in 0..n_str.min(self.hammer.strings()) {
                let mut g = 0.0;
                for k in 0..n_act {
                    let (pr, pi) = self.modes.pole(s, k);
                    let omega = pi.atan2(pr); // rad/sample
                    let r = (pr * pr + pi * pi).sqrt();
                    // 力のインパルスを半サンプルの位置に入れる: φ·dt/(mω)·√r·e^{iω/2}
                    let mag = self.phi[s][k] * dt / (m * omega * fs) * r.sqrt();
                    let (sn, cs) = (0.5 * omega).sin_cos();
                    self.beta_re[k][s] = mag * cs;
                    self.beta_im[k][s] = mag * sn;
                    g += self.phi[s][k] * self.beta_im[k][s];
                }
                self.hammer_compliance[s] = g;
            }
        }
    }

    /// 打点での弦 s の変位
    fn string_displacement(&self, s: usize) -> f32 {
        let zi = &self.modes.zi[s][..self.modes.n_active];
        zi.iter().zip(&self.phi[s]).map(|(z, p)| z * p).sum()
    }

    /// 1 ブロックぶん合成する。`bridge` に駒の力（弦の音）、`frame` に打鍵音など
    /// アクションと枠を伝わって響板に入る音（響板には駒とは別の場所から入る）、
    /// `impact` に枠・アクションの共振（`FrameBody`）の入力点ごとの衝撃を足す。
    pub fn render(&mut self, bridge: &mut [f32], frame: &mut [f32], impact: &mut [[f32; crate::engine::BLOCK]; N_DRIVES]) {
        let mut peak = 0.0f32;
        let n_str = self.n_strings;
        let n_act = self.modes.n_active;
        for (i, (out, body_out)) in bridge.iter_mut().zip(frame.iter_mut()).enumerate() {
            let mut y = self.modes.step();

            // ハンマー: 自由に進めた弦の位置に対して接触力を陰的に解く
            if self.hammer.is_active() {
                let mut force_sum = 0.0;
                for s in 0..n_str.min(self.hammer.strings()) {
                    let y_free = self.string_displacement(s);
                    let f = self.hammer.contact(s, y_free, self.hammer_compliance[s]);
                    if f > 0.0 {
                        for k in 0..n_act {
                            self.modes.zr[s][k] += self.beta_re[k][s] * f;
                            self.modes.zi[s][k] += self.beta_im[k][s] * f;
                        }
                        if self.pol_excite > 0.0 {
                            let fh = f * self.pol_excite;
                            let h = n_str + s;
                            for k in 0..n_act {
                                self.modes.zr[h][k] += self.beta_re[k][s] * fh;
                                self.modes.zi[h][k] += self.beta_im[k][s] * fh;
                            }
                        }
                        force_sum += f;
                    }
                }
                self.hammer.advance();
                // 筐体へのノック: 力そのもの（低い「トン」）と、力の変化（衝撃の鋭さ、高い「コツ」）。
                // 1 サンプルの変化はサンプル間隔に比例するので、48 kHz 基準に直す（20 は 1 ms の目安）
                let change = (force_sum - self.last_force) * self.knock_rate * 20.0;
                *body_out += force_sum * self.knock_gain;
                let ring = KNOCK_RING * KNOCK_HF * change * self.knock_gain;
                for (d, w) in self.drive.iter().enumerate() {
                    impact[d][i] += w * ring;
                }
                self.last_force = force_sum;
            } else {
                self.last_force = 0.0;
            }

            // ダンパーが弦を擦る
            if self.rub.is_active() {
                let mut rub = [0.0f32; MAX_STRINGS];
                self.rub.sample(&mut rub[..n_str]);
                for s in 0..n_str {
                    let f = rub[s] * self.rub_force;
                    for k in 0..n_act {
                        self.modes.zr[s][k] += self.rub_re[k] * f;
                        self.modes.zi[s][k] += self.rub_im[k] * f;
                    }
                }
            }

            y += self.tension.phantom(&self.modes, n_str);

            // ハンマーが弦を叩いた音: 打鍵直後だけ、弦の音を Impact 倍に近づける
            if self.impact_excess != 0.0 {
                y *= 1.0 + self.impact_excess;
                self.impact_excess *= self.impact_decay;
                if self.impact_excess.abs() < 1e-4 {
                    self.impact_excess = 0.0;
                }
            }

            peak = peak.max(y.abs());
            *out += y;
            *body_out += self.keybed.sample() + self.key_return.sample();
        }
        self.peak = peak;

        // 発音の終了判定
        let threshold = if self.is_damped() { 1e-4 } else { 1e-6 };
        let noise_done =
            self.keybed.is_done() && self.key_return.is_done() && !self.rub.is_active();
        if peak < threshold && !self.hammer.is_active() && noise_done {
            self.quiet_blocks += 1;
            if self.quiet_blocks > 8 {
                self.kill();
            }
        } else {
            self.quiet_blocks = 0;
        }
    }
}

impl Default for Voice {
    fn default() -> Self {
        Self::new()
    }
}

/// 打鍵のときのペダルの状態
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pedals {
    /// ペダルがこの鍵のダンパーを上げている度合い 0…1（サステイン・ソステヌート）
    pub lift: f32,
    /// ソフトペダル（ウナ・コルダ）0…1
    pub soft: f32,
}

/// ダンパーによる部分音の減衰 σ_n。`contact` はフェルトの当たり方 0…1、`ratio` は f_n / f₁。
/// 押しつけの強さの 3 乗で効かせ（2 乗ではペダル位置の真ん中で C4 の基音が 0.6 s で止まり、
/// ハーフペダルとして使える幅が狭かった）、浅く当たっているほど高い部分音に偏らせる
/// （ハーフペダルでは基音が残り、高い部分音から先に消える）
fn damper_sigma(sigma_release: f32, contact: f32, ratio: f32) -> f32 {
    if contact <= 0.0 {
        return 0.0;
    }
    let hf = DAMPER_HF + HALF_DAMPER_HF * (1.0 - contact);
    sigma_release * contact * contact * contact * (1.0 + hf * (ratio.sqrt() - 1.0))
}

/// ウナ・コルダで弦ごとにハンマーの当たる速さに掛ける倍率。ハンマーが横にずれて、
/// 3 本弦の鍵では 3 本目に、2 本弦の鍵では 2 本目の弦に当たりにくくなる
fn una_corda(n_strings: usize, soft: f32) -> [f32; MAX_STRINGS] {
    let mut k = [1.0f32; MAX_STRINGS];
    match n_strings {
        3 => k[2] = 1.0 - UNA_CORDA_MISS * soft,
        2 => k[1] = 1.0 - UNA_CORDA_MISS_BICHORD * soft,
        _ => {}
    }
    k
}

/// 弦 1 本あたりのハンマー質量を決める指数（HAMMER_MASS_SPLIT の説明を参照）
fn detune_register_scale(note: u8) -> f32 {
    let x = ((note as f32 - 60.0) / 12.0).clamp(0.0, 1.0);
    1.0 + (DETUNE_TREBLE_SCALE - 1.0) * x * x * (3.0 - 2.0 * x)
}

fn hammer_mass_split(note: u8) -> f32 {
    let x = ((note as f32 - 60.0) / 36.0).clamp(0.0, 1.0);
    HAMMER_MASS_SPLIT + (HAMMER_MASS_SPLIT_TOP - HAMMER_MASS_SPLIT) * x * x * (3.0 - 2.0 * x)
}

/// ベロシティ 0…1 → ハンマー速度 [m/s]（0.3 … 6 m/s）
pub fn hammer_velocity(velocity: f32) -> f32 {
    0.3 * (20f32.ln() * velocity.clamp(0.0, 1.0)).exp()
}

/// 剛体側では高次モードほど駒に大きな力をかけるので音量が上がる。その分を戻す
/// （弦の領域 B ≲ 1e-2 では 1、棒の領域でおよそ 1/2.1）
fn stiffness_compensation(log_b: f32) -> f32 {
    let x = ((log_b + 2.0) / 3.0).clamp(0.0, 1.0);
    let smooth = x * x * (3.0 - 2.0 * x);
    1.0 / (1.0 + 1.1 * smooth)
}

/// 音域ごとの音量の補正。実録音（Steinway B、mf）の C2 / C4 / C6 の音量差に合わせた。
/// 放射効率（響板）で低音の基音が弱まるぶんと、高音の短い接触で失われるぶんを戻す
fn register_gain(note: u8) -> f32 {
    let st = note as f32 - 60.0;
    let db = if st < 0.0 { 0.4 * (-st).min(24.0) } else { 0.1 * st };
    10f32.powf(db / 20.0)
}

/// Body（響板サイズ）0…1 → 周波数の倍率（大きいほど低い）
pub fn body_size_scale(size: f32) -> f32 {
    2f32.powf((0.5 - size) * 1.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strike_and_render(age: u64, patch: &Patch) -> Vec<f32> {
        strike_and_render_at(age, 0.6, patch)
    }

    fn strike_and_render_at(age: u64, velocity: f32, patch: &Patch) -> Vec<f32> {
        let fs = 48_000.0;
        let mut v = Voice::new();
        v.strike(60, velocity, age, patch, fs, Pedals::default());
        let mut out = Vec::new();
        for _ in 0..64 {
            v.update_coeffs(patch, fs, 0.0);
            let mut bridge = [0.0f32; crate::engine::BLOCK];
            let mut body = [0.0f32; crate::engine::BLOCK];
            let mut impact = [[0.0f32; crate::engine::BLOCK]; N_DRIVES];
            v.render(&mut bridge, &mut body, &mut impact);
            out.extend_from_slice(&bridge);
        }
        out
    }

    /// ハーフペダルでは高い部分音に偏って止め、押しつけきると今までどおり
    #[test]
    fn half_damper_favours_high_partials() {
        let sr = 46.0;
        assert_eq!(damper_sigma(sr, 0.0, 4.0), 0.0);
        assert!((damper_sigma(sr, 1.0, 4.0) - sr * (1.0 + DAMPER_HF)).abs() < 1e-4);
        let mut last = 0.0;
        for c in [0.1, 0.3, 0.5, 0.8, 1.0] {
            let s1 = damper_sigma(sr, c, 1.0);
            assert!(s1 > last, "not increasing at {c}");
            last = s1;
        }
        let tilt = |c: f32| damper_sigma(sr, c, 9.0) / damper_sigma(sr, c, 1.0);
        assert!(tilt(0.3) > tilt(1.0) * 1.5, "half {} full {}", tilt(0.3), tilt(1.0));
    }

    fn render_with(patch: &Patch, pedals: Pedals, seconds: f32) -> Vec<f32> {
        let fs = 48_000.0;
        let mut v = Voice::new();
        v.strike(60, 0.6, 1, patch, fs, pedals);
        let mut out = Vec::new();
        while (out.len() as f32) < seconds * fs {
            v.update_coeffs(patch, fs, pedals.lift);
            let mut bridge = [0.0f32; crate::engine::BLOCK];
            let mut body = [0.0f32; crate::engine::BLOCK];
            let mut impact = [[0.0f32; crate::engine::BLOCK]; N_DRIVES];
            v.render(&mut bridge, &mut body, &mut impact);
            out.extend_from_slice(&bridge);
        }
        out
    }

    /// ウナ・コルダは小さく、柔らかい（高い成分の割合が減る）音にする
    #[test]
    fn una_corda_is_softer_and_darker() {
        let patch = Patch { noise: 0.0, ..Patch::default() };
        let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        let brightness = |x: &[f32]| {
            let d: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
            energy(&d) / energy(x)
        };
        let normal = render_with(&patch, Pedals::default(), 0.3);
        let soft = render_with(&patch, Pedals { soft: 1.0, ..Pedals::default() }, 0.3);
        assert!(energy(&soft) < 0.9 * energy(&normal), "soft {} normal {}", energy(&soft), energy(&normal));
        assert!(brightness(&soft) < brightness(&normal), "soft {} normal {}", brightness(&soft), brightness(&normal));
    }

    /// 離鍵後の残り方: ペダルを深く踏むほど長く残る（途中はハーフペダル）
    #[test]
    fn release_tail_grows_with_pedal_lift() {
        let fs = 48_000.0;
        let patch = Patch { noise: 0.0, ..Patch::default() };
        let tail = |lift: f32| {
            let mut v = Voice::new();
            v.strike(60, 0.6, 1, &patch, fs, Pedals { lift, soft: 0.0 });
            let mut e = 0.0;
            for b in 0..((0.8 * fs) as usize / crate::engine::BLOCK) {
                if b == (0.1 * fs) as usize / crate::engine::BLOCK {
                    v.release(&patch, fs);
                }
                v.update_coeffs(&patch, fs, lift);
                let mut bridge = [0.0f32; crate::engine::BLOCK];
                let mut body = [0.0f32; crate::engine::BLOCK];
                let mut impact = [[0.0f32; crate::engine::BLOCK]; N_DRIVES];
                v.render(&mut bridge, &mut body, &mut impact);
                if b as f32 * crate::engine::BLOCK as f32 > 0.4 * fs {
                    e += bridge.iter().map(|x| x * x).sum::<f32>();
                }
            }
            e
        };
        let (none, half, full) = (tail(0.0), tail(0.5), tail(1.0));
        assert!(none < 0.01 * half, "none {none} half {half}");
        assert!(half < 0.5 * full, "half {half} full {full}");
    }

    /// 同じ鍵を同じ強さで打っても、打鍵ごとに少し違う（ただし大きくは違わない）。
    /// 同じ発音順なら同じ音（書き出しが決まる）
    #[test]
    fn strikes_vary_slightly() {
        let patch = Patch::default();
        let a = strike_and_render(1, &patch);
        let b = strike_and_render(2, &patch);
        assert_eq!(a, strike_and_render(1, &patch));
        let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        let diff: Vec<f32> = a.iter().zip(&b).map(|(x, y)| x - y).collect();
        let rel = (energy(&diff) / energy(&a)).sqrt();
        assert!(rel > 0.01 && rel < 0.5, "relative difference {rel}");
    }

    #[test]
    fn top_keys_have_no_dampers() {
        let patch = Patch::default();
        assert!(patch.has_damper(89));
        assert!(!patch.has_damper(90));
        let none = Patch { undamped_from: u8::MAX, ..patch };
        assert!(none.has_damper(108));
    }

    #[test]
    fn string_count_follows_register() {
        let patch = Patch::default();
        assert_eq!(patch.strings_for(21), 1);
        assert_eq!(patch.strings_for(30), 2);
        assert_eq!(patch.strings_for(48), 3);
        let max2 = Patch { unison: 2, ..patch };
        assert_eq!(max2.strings_for(60), 2);
    }

    /// 既定（Timbre Follow 100 %、Velocity Range が自然な値）では今までどおり: 倍率 1
    #[test]
    fn default_velocity_response_is_natural() {
        let patch = Patch::default();
        for v in [0.05, 0.3, 0.63, 1.0] {
            let (hammer, level) = patch.velocity_response(v);
            assert!((hammer - v).abs() < 1e-6);
            assert!((level - 1.0).abs() < 1e-5, "level {level} at {v}");
        }
    }

    /// 音色を固定すると、ベロシティが違っても波形は同じで、大きさだけが変わる
    #[test]
    fn timbre_lock_changes_only_level() {
        let patch = Patch { timbre_follow: 0.0, keybed_level: 0.0, ..Patch::default() };
        let soft = strike_and_render_at(1, 0.3, &patch);
        let loud = strike_and_render_at(1, 0.9, &patch);
        let expected = 10f32.powf(patch.velocity_range_db * (0.9 - 0.3) / 20.0);
        let dot: f32 = soft.iter().zip(&loud).map(|(a, b)| a * b).sum();
        let e: f32 = soft.iter().map(|a| a * a).sum();
        let ratio = dot / e;
        assert!((ratio / expected - 1.0).abs() < 1e-3, "ratio {ratio}, expected {expected}");
        let residual: f32 = soft.iter().zip(&loud).map(|(a, b)| (b - a * ratio).powi(2)).sum();
        assert!(residual < 1e-8 * e * ratio * ratio, "waveforms differ");
    }

    /// 音量の範囲を 0 dB にすると、どのベロシティでも同じ音
    #[test]
    fn zero_velocity_range_is_constant_volume() {
        let patch = Patch { timbre_follow: 0.0, velocity_range_db: 0.0, ..Patch::default() };
        let (_, soft) = patch.velocity_response(0.1);
        let (_, loud) = patch.velocity_response(1.0);
        assert!((soft - loud).abs() < 1e-6);
    }

    /// 強打の後に、音色を固定して弱く叩き直しても、鳴っていた音が急に小さくならない
    #[test]
    fn restrike_keeps_ringing_level() {
        let fs = 48_000.0;
        let patch = Patch { timbre_follow: 0.0, noise: 0.0, ..Patch::default() };
        let mut v = Voice::new();
        let render = |v: &mut Voice, blocks: usize| {
            let mut out = Vec::new();
            for _ in 0..blocks {
                v.update_coeffs(&patch, fs, 0.0);
                let mut bridge = [0.0f32; crate::engine::BLOCK];
                let mut body = [0.0f32; crate::engine::BLOCK];
                let mut impact = [[0.0f32; crate::engine::BLOCK]; N_DRIVES];
                v.render(&mut bridge, &mut body, &mut impact);
                out.extend_from_slice(&bridge);
            }
            out
        };
        v.strike(60, 1.0, 1, &patch, fs, Pedals::default());
        let before = render(&mut v, 300);
        v.strike(60, 0.1, 2, &patch, fs, Pedals::default());
        let after = render(&mut v, 4);
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        let a = rms(&before[before.len() - 128..]);
        let b = rms(&after);
        assert!(b > 0.5 * a && b < 2.0 * a, "rms before {a}, after {b}");
    }

    /// Impact は打鍵直後の明るい成分（ハンマーが弦を叩いた音）だけを変え、しばらく後の音は変えない
    #[test]
    fn impact_changes_only_the_attack() {
        let fs = 48_000;
        let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        // 打鍵から 15 ms（叩く音）と 300 ms 以降（持続する音）
        let early = |x: &[f32]| energy(&x[..fs * 15 / 1000]);
        let late = |x: &[f32]| energy(&x[fs * 300 / 1000..]);
        // 0.6 s ぶん鳴らす
        let render = |patch: &Patch| {
            let mut v = Voice::new();
            v.strike(60, 0.6, 1, patch, fs as f32, Pedals::default());
            let mut out = Vec::new();
            while out.len() < fs * 6 / 10 {
                v.update_coeffs(patch, fs as f32, 0.0);
                let mut bridge = [0.0f32; crate::engine::BLOCK];
                let mut body = [0.0f32; crate::engine::BLOCK];
                let mut impact = [[0.0f32; crate::engine::BLOCK]; N_DRIVES];
                v.render(&mut bridge, &mut body, &mut impact);
                out.extend_from_slice(&bridge);
            }
            out
        };
        let base = render(&Patch::default());
        assert_eq!(base, render(&Patch { impact: 1.0, ..Patch::default() }));
        let soft = render(&Patch { impact: 0.0, ..Patch::default() });
        let loud = render(&Patch { impact: 2.5, ..Patch::default() });
        assert!(early(&soft) < 0.9 * early(&base), "hit 0 %: {} vs {}", early(&soft), early(&base));
        assert!(early(&loud) > 1.2 * early(&base), "hit 250 %: {} vs {}", early(&loud), early(&base));
        for x in [&soft, &loud] {
            let r = late(x) / late(&base);
            assert!((r - 1.0).abs() < 0.01, "sustain changed by {r}");
        }
    }
}

use crate::app::TunerApp;
use crate::copy_app;
use crate::engine::{
    PrecompTier, TextSpan, axis_max, curve_compact, curve_plain_phrase, engine_attr,
    glossary_short_label, pairings_for, span_compare_in_state, split_glossary_spans,
    trace_attr_in_state,
};
use crate::i18n::{AttrBadgeTone, Lang, attr_name, category_name, dossier_engine_notes};
use crate::model::attr_category;
use crate::tokens::{FONT_MONO, c, ca, tok, u};
use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, IntoElement, SharedString, div, prelude::*,
};

fn score5_samples(anchor: i32) -> [i32; 5] {
    let mut samples = [1, 10, 12, 18, 20];
    if !samples.contains(&anchor) {
        samples[2] = anchor;
        samples.sort_unstable();
    }
    samples
}

impl TunerApp {
    /// Renders an interactive glossary term span (subtle underline + hover tooltip).
    pub(crate) fn render_tip_term(
        &self,
        id_salt: impl Into<SharedString>,
        key: &'static str,
        label: impl Into<String>,
        bold: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label_s: String = label.into();
        let active = self.hover_tip.as_deref() == Some(key);
        let mut el = div()
            .id(id_salt.into())
            .cursor(CursorStyle::PointingHand)
            .px(u(1.5))
            .rounded(u(2.))
            .border_b_1()
            .border_color(if active { c(tok::PRIMARY) } else { ca(tok::PRIMARY_ANN_A) })
            .when(active, |d| d.bg(c(tok::PRIMARY_SOFT)).text_color(c(tok::PRIMARY)))
            .when(bold, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK)))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hover_tip = Some(key);
                    cx.notify();
                } else if this.hover_tip.as_deref() == Some(key) {
                    this.hover_tip = None;
                    cx.notify();
                }
            }))
            .child(label_s);
        if !bold && !active {
            el = el.text_color(c(tok::INK));
        }
        el.into_any_element()
    }

    /// Splits a plain sentence into flex-wrapped runs with interactive glossary hover spans.
    /// Wraps Latin/Korean cleanly at word spaces and CJK cleanly at clause punctuation / 8-char chunks.
    pub(crate) fn render_rich_line(
        &self,
        prefix_id: &str,
        text: &str,
        text_color: u32,
        text_px: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let spans = split_glossary_spans(text, self.lang);
        let word_spaced = matches!(self.lang, Lang::En | Lang::Ko);
        let mut children: Vec<AnyElement> = Vec::new();
        for (idx, sp) in spans.into_iter().enumerate() {
            match sp {
                TextSpan::Plain(s) => {
                    if word_spaced {
                        let mut chunk = String::new();
                        for ch in s.chars() {
                            chunk.push(ch);
                            if ch == ' ' {
                                children.push(div().child(std::mem::take(&mut chunk)).into_any_element());
                            }
                        }
                        if !chunk.is_empty() {
                            children.push(div().child(chunk).into_any_element());
                        }
                    } else {
                        let mut chunk = String::new();
                        let mut count = 0usize;
                        for ch in s.chars() {
                            chunk.push(ch);
                            count += 1;
                            let is_break = matches!(ch, '，' | '。' | '；' | '、' | '）' | ' ' | '·' | '：');
                            if is_break || count >= 8 {
                                children.push(div().child(std::mem::take(&mut chunk)).into_any_element());
                                count = 0;
                            }
                        }
                        if !chunk.is_empty() {
                            children.push(div().child(chunk).into_any_element());
                        }
                    }
                }
                TextSpan::Tip { key, text } => children.push(self.render_tip_term(
                    format!("{prefix_id}-tip-{idx}-{key}"),
                    key,
                    text,
                    false,
                    cx,
                )),
            }
        }
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_wrap()
            .items_baseline()
            .text_size(u(text_px))
            .line_height(u(text_px * 1.48))
            .text_color(c(text_color))
            .children(children)
            .into_any_element()
    }

    /// Column 3 (`444px`): Sticky header + ONE unified full-column scrollable body (`.dz-body`).
    pub(crate) fn render_dossier(&self, cx: &mut Context<Self>) -> AnyElement {
        let id = self.selected_id;
        let info = engine_attr(id);
        let name = attr_name(id, self.lang);
        let cat = category_name(attr_category(id), self.lang);
        let sp = span_compare_in_state(&self.config, id, self.match_state);
        let state_badge = self.match_state.badge_label(self.lang);
        let max_v = axis_max(id).max(1);
        let gated = info.gated();
        let help = self.config.help_share(id);
        let remap = self.config.channel(id).remap;

        // Pipeline summary tag
        let ref_tag = format!(
            "{} → {}",
            info.precomp_compact(self.lang),
            curve_compact(info.curve, self.lang)
        );

        // Plain vanilla explanation
        let van_lead_key: &'static str = if gated {
            "第一關預壓縮"
        } else if info.curve == Some(0) || info.curve == Some(1) {
            "第一關預壓縮"
        } else {
            "豁免不壓縮"
        };
        let van_lead_lbl: String = if gated {
            info.tier.short_label(self.lang).to_string()
        } else if id == 39 || id == 40 {
            self.t("雙腳豁免不壓縮", "双脚豁免不压缩", "Feet exempt from pre-comp", "양발 압축 면제", "両足は圧縮免除").to_string()
        } else if info.curve.is_none() {
            self.t("不經預壓縮", "不经预压缩", "No pre-compression", "1단계 비압축", "1段階圧縮なし").to_string()
        } else if info.curve == Some(0) || info.curve == Some(1) {
            self.t("不經第一關打折", "不经第一关打折", "Skips Stage-1 floor", "1단계 할인 생략", "第1段階割引なし").to_string()
        } else if info.jt1_exempt {
            self.t("豁免不壓縮", "豁免不压缩", "Exempt (no floor)", "압축 면제", "圧縮免除").to_string()
        } else {
            self.t("未列入預壓縮", "未列入预压缩", "Not pre-compressed", "비압축 항목", "非圧縮項目").to_string()
        };
        let van_tail = if gated {
            if info.tier == PrecompTier::Phys90 {
                match self.lang {
                    Lang::ZhTw => format!("，1–20 分保留 {}–{}（體能幾乎原汁原味）。", sp.v_lo, sp.v_hi),
                    Lang::ZhCn => format!("，1–20 分保留 {}–{}（体能几乎原汁原味）。", sp.v_lo, sp.v_hi),
                    Lang::En => format!(", keeping ratings 1–20 at {}–{} (physical stays almost untouched).", sp.v_lo, sp.v_hi),
                    Lang::Ko => format!(", 1–20점이 {}–{}로 유지됩니다 (피지컬은 거의 비압축).", sp.v_lo, sp.v_hi),
                    Lang::Ja => format!("。1–20点は{}–{}をほぼそのまま保持します。", sp.v_lo, sp.v_hi),
                }
            } else {
                let exp = info.tier.explain(self.lang);
                match self.lang {
                    Lang::ZhTw => format!("，讓 1–20 分被擠在 {}–{}（{exp}）。", sp.v_lo, sp.v_hi),
                    Lang::ZhCn => format!("，让 1–20 分被挤在 {}–{}（{exp}）。", sp.v_lo, sp.v_hi),
                    Lang::En => format!(", squeezing 1–20 into {}–{} ({exp}).", sp.v_lo, sp.v_hi),
                    Lang::Ko => format!(", 1–20점을 {}–{} 구간으로 압축합니다 ({exp}).", sp.v_lo, sp.v_hi),
                    Lang::Ja => format!("。1–20点を{}–{}へ圧縮します（{exp}）。", sp.v_lo, sp.v_hi),
                }
            }
        } else if info.curve == Some(0) || info.curve == Some(1) {
            copy_app::compressed_range(self.lang, sp.v_lo, sp.v_hi)
        } else {
            copy_app::direct_range(self.lang, sp.v_lo, sp.v_hi)
        };

        // Modded explanation + color class
        let has_neg = remap.map(|r| r.lo < 0).unwrap_or(false);
        let help_pct_int = (help * 100.0).round() as i32;
        let (mod_tag_bg, mod_tag_fg, mod_num_col, mod_summary) = if sp.m_span > sp.v_span {
            let neg = if has_neg {
                match self.lang {
                    Lang::ZhTw => "，含模組負值區",
                    Lang::ZhCn => "，含 Mod 负值区",
                    Lang::En => ", using Mod Negative Zone",
                    Lang::Ko => ", 모드 음수 구간 사용",
                    Lang::Ja => "、Mod負値領域を使用",
                }
            } else {
                ""
            };
            let mix_s = if help > 0.005 {
                match self.lang {
                    Lang::ZhTw => format!("，融入 {help_pct_int}% 關聯屬性"),
                    Lang::ZhCn => format!("，融入 {help_pct_int}% 关联属性"),
                    Lang::En => format!(", plus {help_pct_int}% linked stats"),
                    Lang::Ko => format!(", 연계 속성 {help_pct_int}% 반영"),
                    Lang::Ja => format!("、連動能力{help_pct_int}%を反映"),
                }
            } else {
                String::new()
            };
            let txt = match self.lang {
                Lang::ZhTw => format!("實得撐開成 {}–{}（全距 {}→{} · {:.2}×{}{}）。", sp.m_lo, sp.m_hi, sp.v_span, sp.m_span, sp.ratio, neg, mix_s),
                Lang::ZhCn => format!("实得撑开成 {}–{}（全距 {}→{} · {:.2}×{}{}）。", sp.m_lo, sp.m_hi, sp.v_span, sp.m_span, sp.ratio, neg, mix_s),
                Lang::En => format!("Expanded to {}–{} (span {}→{} · {:.2}×{}{}).", sp.m_lo, sp.m_hi, sp.v_span, sp.m_span, sp.ratio, neg, mix_s),
                Lang::Ko => format!("실효 구간 {}–{} 확대 (유효 폭 {}→{} · {:.2}×{}{}).", sp.m_lo, sp.m_hi, sp.v_span, sp.m_span, sp.ratio, neg, mix_s),
                Lang::Ja => format!("実効値を{}–{}へ拡大（レンジ{}→{}・{:.2}×{}{}）。", sp.m_lo, sp.m_hi, sp.v_span, sp.m_span, sp.ratio, neg, mix_s),
            };
            (tok::BOOST_SOFT, tok::BOOST_INK, tok::BOOST_INK, txt)
        } else if sp.m_span < sp.v_span {
            let tail = if help > 0.005 {
                match self.lang {
                    Lang::ZhTw => format!("，融入 {help_pct_int}% 關聯屬性"),
                    Lang::ZhCn => format!("，融入 {help_pct_int}% 关联属性"),
                    Lang::En => format!(", plus {help_pct_int}% linked stats"),
                    Lang::Ko => format!(", 연계 속성 {help_pct_int}% 반영"),
                    Lang::Ja => format!("、連動能力{help_pct_int}%を反映"),
                }
            } else {
                self.t(
                    "，避免單項主宰全場",
                    "，避免单项主宰全场",
                    ", preventing one stat from dominating",
                    ", 단일 능력 독주 완화",
                    "、単一能力の独走を抑制",
                ).to_string()
            };
            let txt = match self.lang {
                Lang::ZhTw => format!("實得收斂成 {}–{}（全距 {}→{} · {:.2}×{}）。", sp.m_lo, sp.m_hi, sp.v_span, sp.m_span, sp.ratio, tail),
                Lang::ZhCn => format!("实得收敛成 {}–{}（全距 {}→{} · {:.2}×{}）。", sp.m_lo, sp.m_hi, sp.v_span, sp.m_span, sp.ratio, tail),
                Lang::En => format!("Tightened to {}–{} (span {}→{} · {:.2}×{}).", sp.m_lo, sp.m_hi, sp.v_span, sp.m_span, sp.ratio, tail),
                Lang::Ko => format!("실효 구간 {}–{} 축소 (유효 폭 {}→{} · {:.2}×{}).", sp.m_lo, sp.m_hi, sp.v_span, sp.m_span, sp.ratio, tail),
                Lang::Ja => format!("実効値を{}–{}へ抑制（レンジ{}→{}・{:.2}×{}）。", sp.m_lo, sp.m_hi, sp.v_span, sp.m_span, sp.ratio, tail),
            };
            (tok::NERF_SOFT, tok::NERF_INK, tok::NERF_INK, txt)
        } else if sp.m_lo != sp.v_lo || sp.m_hi != sp.v_hi {
            let mix_s = if help > 0.005 {
                match self.lang {
                    Lang::ZhTw => format!("，並融入 {help_pct_int}% 關聯屬性"),
                    Lang::ZhCn => format!("，并融入 {help_pct_int}% 关联属性"),
                    Lang::En => format!(", plus {help_pct_int}% linked attributes"),
                    Lang::Ko => format!(", 연계 속성 {help_pct_int}% 합산"),
                    Lang::Ja => format!("、連動能力{help_pct_int}%を合算"),
                }
            } else {
                String::new()
            };
            let txt = match self.lang {
                Lang::ZhTw => format!("整體區間移至 {}–{}（原版 {}–{}，全距 {}{}）。", sp.m_lo, sp.m_hi, sp.v_lo, sp.v_hi, sp.m_span, mix_s),
                Lang::ZhCn => format!("整体区间移至 {}–{}（原版 {}–{}，全距 {}{}）。", sp.m_lo, sp.m_hi, sp.v_lo, sp.v_hi, sp.m_span, mix_s),
                Lang::En => format!("Range shifted to {}–{} (vanilla {}–{}, span {}{}).", sp.m_lo, sp.m_hi, sp.v_lo, sp.v_hi, sp.m_span, mix_s),
                Lang::Ko => format!("구간이 {}–{}로 이동했습니다 (원판 {}–{}, 폭 {}{}).", sp.m_lo, sp.m_hi, sp.v_lo, sp.v_hi, sp.m_span, mix_s),
                Lang::Ja => format!("レンジが{}–{}へ移動しました（原版{}–{}、幅{}{}）。", sp.m_lo, sp.m_hi, sp.v_lo, sp.v_hi, sp.m_span, mix_s),
            };
            (tok::PRIMARY_SOFT, tok::PRIMARY, tok::PRIMARY, txt)
        } else if sp.m_mid != sp.v_mid {
            let up = sp.m_mid > sp.v_mid;
            let mr = if sp.v_mid != 0 {
                format!("{:.2}×", sp.m_mid as f64 / sp.v_mid as f64)
            } else {
                "—".to_string()
            };
            let txt = match self.lang {
                Lang::ZhTw => format!("頭尾維持 {}–{}，中段 18 與 8 分差距由 {} 變為 {}（{}）。", sp.m_lo, sp.m_hi, sp.v_mid, sp.m_mid, mr),
                Lang::ZhCn => format!("头尾维持 {}–{}，中段 18 与 8 分差距由 {} 变为 {}（{}）。", sp.m_lo, sp.m_hi, sp.v_mid, sp.m_mid, mr),
                Lang::En => format!("Endpoints stay {}–{}, while the 18-vs-8 gap shifts from {} to {} ({}).", sp.m_lo, sp.m_hi, sp.v_mid, sp.m_mid, mr),
                Lang::Ko => format!("양끝은 {}–{} 유지, 18 대 8점 격차가 {}→{} ({}) 변경.", sp.m_lo, sp.m_hi, sp.v_mid, sp.m_mid, mr),
                Lang::Ja => format!("両端は{}–{}のまま、18点と8点の差が{}→{}（{}）へ変化。", sp.m_lo, sp.m_hi, sp.v_mid, sp.m_mid, mr),
            };
            (
                if up { tok::BOOST_SOFT } else { tok::NERF_SOFT },
                if up { tok::BOOST_INK } else { tok::NERF_INK },
                if up { tok::BOOST_INK } else { tok::NERF_INK },
                txt,
            )
        } else if help > 0.005 {
            let txt = match self.lang {
                Lang::ZhTw => format!("區間維持 {}–{}，但已融入 {help_pct_int}% 關聯屬性共同計算。", sp.m_lo, sp.m_hi),
                Lang::ZhCn => format!("区间维持 {}–{}，但已融入 {help_pct_int}% 关联属性共同计算。", sp.m_lo, sp.m_hi),
                Lang::En => format!("Range stays {}–{}, blended with {help_pct_int}% linked attributes.", sp.m_lo, sp.m_hi),
                Lang::Ko => format!("구간은 {}–{} 유지, 연계 속성 {help_pct_int}%가 합산됩니다.", sp.m_lo, sp.m_hi),
                Lang::Ja => format!("レンジは{}–{}のまま、連動能力{help_pct_int}%を合算します。", sp.m_lo, sp.m_hi),
            };
            (tok::PRIMARY_SOFT, tok::PRIMARY, tok::PRIMARY, txt)
        } else {
            let txt = match self.lang {
                Lang::ZhTw => format!("目前維持原版 {}–{}（全距 {}）；可拖動左側滑桿拉大差距。", sp.v_lo, sp.v_hi, sp.v_span),
                Lang::ZhCn => format!("当前维持原版 {}–{}（全距 {}）；可拖动左侧滑杆拉大差距。", sp.v_lo, sp.v_hi, sp.v_span),
                Lang::En => format!("Matches vanilla {}–{} (span {}); drag the Gap slider to widen separation.", sp.v_lo, sp.v_hi, sp.v_span),
                Lang::Ko => format!("원판 {}–{} (유효 폭 {}) 유지 중입니다. 왼쪽 배율 슬라이더로 격차를 조절하세요.", sp.v_lo, sp.v_hi, sp.v_span),
                Lang::Ja => format!("原版と同じ{}–{}（レンジ{}）です。左の倍率スライダーで差を広げられます。", sp.v_lo, sp.v_hi, sp.v_span),
            };
            (tok::PRIMARY_SOFT, tok::PRIMARY, tok::MUTED, txt)
        };

        // Span bars percentages (panic-free across ceiling-clamped, zero-span, and negative-slope configs)
        let (v_left_pct, v_w_pct) = span_bar_pcts(sp.v_lo, sp.v_hi, max_v);
        let (m_left_pct, m_w_pct) = span_bar_pcts(sp.m_lo, sp.m_hi, max_v);
        let m_bar_col = if sp.m_span > sp.v_span {
            tok::BOOST
        } else if sp.m_span < sp.v_span {
            tok::NERF
        } else {
            tok::PRIMARY
        };
        let m_rng_txt = if sp.m_span != sp.v_span {
            format!("{}–{} · {:.2}×", sp.m_lo, sp.m_hi, sp.ratio)
        } else if sp.m_mid != sp.v_mid {
            let mr = if sp.v_mid != 0 {
                sp.m_mid as f64 / sp.v_mid as f64
            } else {
                1.0
            };
            match self.lang {
                Lang::ZhTw | Lang::ZhCn => format!("{}–{} · 中段 {:.2}×", sp.m_lo, sp.m_hi, mr),
                Lang::En => format!("{}–{} · mid {:.2}×", sp.m_lo, sp.m_hi, mr),
                Lang::Ko => format!("{}–{} · 중반 {:.2}×", sp.m_lo, sp.m_hi, mr),
                Lang::Ja => format!("{}–{} · 中間 {:.2}×", sp.m_lo, sp.m_hi, mr),
            }
        } else {
            format!("{}–{} · 1.00×", sp.m_lo, sp.m_hi)
        };

        // Read census meter
        let live = info.live.max(1) as f32;
        let det_pct = info.det as f32 / live;
        let roll_pct = info.roll as f32 / live;
        let other_cnt = info.other();
        let other_pct = other_cnt as f32 / live;
        let roll_pct_num = info.roll_pct();
        let roll_pct_str = if roll_pct_num == 0.0 || roll_pct_num >= 1.0 {
            format!("{:.0}%", roll_pct_num)
        } else {
            format!("{:.1}%", roll_pct_num)
        };
        let read_takeaway = if roll_pct_num >= 70.0 {
            match self.lang {
                Lang::ZhTw => format!("{name}約 {roll_pct_str} 看臨場擲骰、其餘照實力穩定發揮；目前全距為 {}（原版 {}），長期表現差距更鮮明。", sp.m_span, sp.v_span),
                Lang::ZhCn => format!("{name}约 {roll_pct_str} 看临场掷骰、其余照实力稳定发挥；当前全距为 {}（原版 {}），长期表现差距更鲜明。", sp.m_span, sp.v_span),
                Lang::En => format!("{name} uses RNG Dice Rolls in ~{roll_pct_str} of checks and Deterministic Reads for the rest; current span is {} (base {}), making true skill stand out over time.", sp.m_span, sp.v_span),
                Lang::Ko => format!("{name}의 약 {roll_pct_str}는 임장 주사위, 나머지는 안정 발휘 판정입니다. 현재 유효 폭 {} (원판 {})로 장기 실력 차가 더 선명해집니다.", sp.m_span, sp.v_span),
                Lang::Ja => format!("{name}は約{roll_pct_str}が乱数ダイス、残りが安定反映です。現在レンジ{}（原版{}）で長期的な実力差がより鮮明になります。", sp.m_span, sp.v_span),
            }
        } else if info.det as f32 / live >= 0.7 {
            match self.lang {
                Lang::ZhTw => format!("{name}逾七成屬穩定發揮、幾乎不靠運氣浮動，每次判定都直接吃滿數值（目前全距 {}，原版 {}）。", sp.m_span, sp.v_span),
                Lang::ZhCn => format!("{name}逾七成属稳定发挥、几乎不靠运气浮动，每次判定都直接吃满数值（当前全距 {}，原版 {}）。", sp.m_span, sp.v_span),
                Lang::En => format!("Over 70% of {name} checks are Deterministic Reads with no RNG noise, applying full value every time (span {}, base {}).", sp.m_span, sp.v_span),
                Lang::Ko => format!("{name}의 70% 이상이 안정 발휘 판정으로 난수 없이 매번 실효치가 그대로 반영됩니다 (유효 폭 {}, 원판 {}).", sp.m_span, sp.v_span),
                Lang::Ja => format!("{name}は7割超が安定反映で運に左右されず毎回そのまま効きます（現在レンジ{}、原版{}）。", sp.m_span, sp.v_span),
            }
        } else {
            match self.lang {
                Lang::ZhTw => format!("{name}共 {} 次判定：穩定發揮 {}、臨場擲骰 {}、直接查表 {}。", info.live, info.det, info.roll, other_cnt),
                Lang::ZhCn => format!("{name}共 {} 次判定：稳定发挥 {}、临场掷骰 {}、直接查表 {}。", info.live, info.det, info.roll, other_cnt),
                Lang::En => format!("{name} has {} {}: {} Deterministic Reads, {} RNG Dice Rolls, and {} Direct Table Lookup.", info.live, if info.live == 1 { "match read" } else { "match reads" }, info.det, info.roll, other_cnt),
                Lang::Ko => format!("{name} 총 {}회 판정: 안정 발휘 {}, 임장 주사위 {}, 직접 참조 {}.", info.live, info.det, info.roll, other_cnt),
                Lang::Ja => format!("{name}は計{}回判定：安定反映{}・乱数ダイス{}・直接参照{}。", info.live, info.det, info.roll, other_cnt),
            }
        };

        // Pairings & impact summary
        let pairs = pairings_for(id);
        let (imp_bg, imp_bar, imp_txt) = if sp.m_mid > sp.v_mid {
            let r = if sp.v_mid != 0 {
                sp.m_mid as f64 / sp.v_mid as f64
            } else {
                1.0
            };
            let txt = match self.lang {
                Lang::ZhTw => format!("目前設定影響：在下列動作中，18 分與 8 分的{name}差距由原版 {} 拉大到 {}（{:.2}×），優勢更鮮明。", sp.v_mid, sp.m_mid, r),
                Lang::ZhCn => format!("当前设置影响：在下列动作中，18 分与 8 分的{name}差距由原版 {} 拉大到 {}（{:.2}×），优势更鲜明。", sp.v_mid, sp.m_mid, r),
                Lang::En => format!("Active impact: across the formulas below, the 18-vs-8 {name} gap grows from {} to {} ({:.2}×), making quality stand out.", sp.v_mid, sp.m_mid, r),
                Lang::Ko => format!("현재 설정 영향: 아래 공식에서 18점 대 8점 {name} 격차가 원판 {}에서 {} ({:.2}×)로 벌어져 우위가 선명합니다.", sp.v_mid, sp.m_mid, r),
                Lang::Ja => format!("現在の設定効果：以下の式で18点と8点の{name}差が原版{}→{}（{:.2}×）へ拡大し優位性が明確になります。", sp.v_mid, sp.m_mid, r),
            };
            (tok::BOOST_SOFT, tok::BOOST, txt)
        } else if sp.m_mid < sp.v_mid {
            let r = if sp.v_mid != 0 {
                sp.m_mid as f64 / sp.v_mid as f64
            } else {
                1.0
            };
            let txt = match self.lang {
                Lang::ZhTw => format!("目前設定影響：在下列動作中，18 分與 8 分的{name}差距由原版 {} 收斂為 {}（{:.2}×），不再單靠此項輾壓。", sp.v_mid, sp.m_mid, r),
                Lang::ZhCn => format!("当前设置影响：在下列动作中，18 分与 8 分的{name}差距由原版 {} 收敛为 {}（{:.2}×），不再单靠此项碾压。", sp.v_mid, sp.m_mid, r),
                Lang::En => format!("Active impact: across the formulas below, the 18-vs-8 {name} gap tightens from {} to {} ({:.2}×), curbing single-stat dominance.", sp.v_mid, sp.m_mid, r),
                Lang::Ko => format!("현재 설정 영향: 아래 공식에서 18점 대 8점 {name} 격차가 원판 {}에서 {} ({:.2}×)로 완화됩니다.", sp.v_mid, sp.m_mid, r),
                Lang::Ja => format!("現在の設定効果：以下の式で18点と8点の{name}差が原版{}→{}（{:.2}×）へ抑えられ独走を防ぎます。", sp.v_mid, sp.m_mid, r),
            };
            (tok::NERF_SOFT, tok::NERF, txt)
        } else if help > 0.005 {
            let txt = match self.lang {
                Lang::ZhTw => format!("目前設定影響：{name}已融入 {help_pct_int}% 關聯屬性，下列實戰公式會連帶體現球商／技術搭配。"),
                Lang::ZhCn => format!("当前设置影响：{name}已融入 {help_pct_int}% 关联属性，下列实战公式会连带体现球商／技术搭配。"),
                Lang::En => format!("Active impact: {name} blends {help_pct_int}% linked attributes, carrying tactical and technical synergy into these formulas."),
                Lang::Ko => format!("현재 설정 영향: {name}에 연계 속성 {help_pct_int}%가 반영되어 아래 공식에 시너지가 함께 적용됩니다."),
                Lang::Ja => format!("現在の設定効果：{name}へ連動能力{help_pct_int}%が反映され、以下の式に技術・知性の相乗効果が乗ります。"),
            };
            (tok::PRIMARY_SOFT, tok::PRIMARY, txt)
        } else {
            let txt = match self.lang {
                Lang::ZhTw => format!("目前設定影響：{name}維持原版曲線，下列實戰公式依 FM27 原版數值運作。"),
                Lang::ZhCn => format!("当前设置影响：{name}维持原版曲线，下列实战公式依 FM27 原版数值运作。"),
                Lang::En => format!("Active impact: {name} follows the vanilla FM27 curve in all match formulas below."),
                Lang::Ko => format!("현재 설정 영향: {name}은 원판 곡선을 유지하며 아래 공식도 FM27 기본값으로 작동합니다."),
                Lang::Ja => format!("現在の設定効果：{name}は原版カーブのままで、以下の式もFM27標準どおり動作します。"),
            };
            (tok::SURFACE, tok::GHOST, txt)
        };

        // Card 1: 原版 VS 改後 · 引擎實得
        let card1 = div()
            .flex_none()
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .rounded(u(10.))
            .p(u(10.))
            .flex()
            .flex_col()
            .gap(u(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(6.))
                    .child(
                        div()
                            .text_size(u(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(self.t(
                                "原版 VS 改後 · 引擎實得",
                                "原版 VS 改后 · 引擎实得",
                                "Vanilla vs Mod · Engine Output",
                                "원판 VS 모드 · 엔진 실효치",
                                "原版 VS 変更後 · エンジン実効値",
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(4.))
                            .when_some(state_badge.clone(), |row, sb| {
                                row.child(
                                    div()
                                        .px(u(5.))
                                        .py(u(1.))
                                        .rounded(u(4.))
                                        .bg(c(tok::BOOST_SOFT))
                                        .border_1()
                                        .border_color(c(tok::BOOST))
                                        .text_size(u(10.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(tok::BOOST_INK))
                                        .child(sb),
                                )
                            })
                            .child(
                                div()
                                    .px(u(6.))
                                    .py(u(1.))
                                    .rounded(u(4.))
                                    .bg(c(tok::CODE_BG))
                                    .border_1()
                                    .border_color(c(tok::LINE))
                                    .font_family(FONT_MONO)
                                    .text_size(u(10.5))
                                    .text_color(c(tok::SUBTLE))
                                    .child(ref_tag),
                            ),
                    ),
            )
            // Vanilla why line
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_start()
                    .gap(u(5.))
                    .child(
                        div()
                            .flex_none()
                            .mt(u(1.))
                            .px(u(5.))
                            .rounded(u(3.))
                            .bg(c(tok::FILL))
                            .text_size(u(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::MUTED))
                            .child(self.t("原版", "原版", "Vanilla", "원판", "原版")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .text_size(u(11.5))
                            .line_height(u(16.5))
                            .text_color(c(tok::MUTED))
                            .child(self.render_tip_term("dz-van-s1", van_lead_key, van_lead_lbl, true, cx))
                            .child(self.t("，", "，", ", ", ", ", "、"))
                            .child(self.render_tip_term(
                                "dz-van-s2",
                                "第二關曲線",
                                curve_plain_phrase(info.curve, gated, self.lang),
                                false,
                                cx,
                            ))
                            .child(self.render_rich_line("dz-van-tail", &van_tail, tok::MUTED, 11.5, cx)),
                    ),
            )
            // Mod why line
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_start()
                    .gap(u(5.))
                    .child(
                        div()
                            .flex_none()
                            .mt(u(1.))
                            .px(u(5.))
                            .rounded(u(3.))
                            .bg(c(mod_tag_bg))
                            .text_size(u(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(mod_tag_fg))
                            .child(self.t("改後", "改后", "Mod", "모드", "変更")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.render_rich_line("dz-mod-why", &mod_summary, tok::MUTED, 11.5, cx)),
                    ),
            )
            // Dual span track
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(3.))
                    .pt(u(2.))
                    .child(self.render_span_row(
                        self.t("原版", "原版", "Base", "원판", "原版"),
                        false,
                        v_left_pct,
                        v_w_pct,
                        tok::GHOST,
                        match self.lang {
                            Lang::ZhTw | Lang::ZhCn => format!("{}–{} · 差 {}", sp.v_lo, sp.v_hi, sp.v_span),
                            Lang::En => format!("{}–{} · span {}", sp.v_lo, sp.v_hi, sp.v_span),
                            Lang::Ko => format!("{}–{} · 폭 {}", sp.v_lo, sp.v_hi, sp.v_span),
                            Lang::Ja => format!("{}–{} · 差{}", sp.v_lo, sp.v_hi, sp.v_span),
                        },
                        tok::MUTED,
                    ))
                    .child(self.render_span_row(
                        self.t("改後", "改后", "Mod", "모드", "変更"),
                        true,
                        m_left_pct,
                        m_w_pct,
                        m_bar_col,
                        m_rng_txt,
                        mod_num_col,
                    ))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .pl(u(42.))
                            .pr(u(116.))
                            .font_family(FONT_MONO)
                            .text_size(u(10.5))
                            .text_color(c(tok::SUBTLE))
                            .child("0")
                            .child(match self.lang {
                                Lang::ZhTw | Lang::ZhCn => format!("上限 {max_v}"),
                                Lang::En => format!("Max {max_v}"),
                                Lang::Ko => format!("최대 {max_v}"),
                                Lang::Ja => format!("上限 {max_v}"),
                            }),
                    ),
            )
            // 5-score comparison table
            .child(self.render_score5_table(id));

        // Card 2: 比賽裡怎麼被用到？
        let card2 = div()
            .flex_none()
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .rounded(u(10.))
            .p(u(10.))
            .flex()
            .flex_col()
            .gap(u(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(6.))
                    .child(
                        div()
                            .text_size(u(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(self.t(
                                "比賽裡怎麼被用到？",
                                "比赛里怎么被用到？",
                                "How the Match Engine Reads It",
                                "경기 엔진 판정 방식",
                                "試合エンジンでの使われ方",
                            )),
                    )
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(u(11.))
                            .text_color(c(tok::MUTED))
                            .child(match self.lang {
                                Lang::ZhTw | Lang::ZhCn => format!("共 {} 次（{}＋{}＋{}）", info.live, info.det, info.roll, other_cnt),
                                Lang::En => format!("{} {} ({}+{}+{})", info.live, if info.live == 1 { "read" } else { "reads" }, info.det, info.roll, other_cnt),
                                Lang::Ko => format!("총 {}회 ({}+{}+{})", info.live, info.det, info.roll, other_cnt),
                                Lang::Ja => format!("計{}回（{}＋{}＋{}）", info.live, info.det, info.roll, other_cnt),
                            }),
                    ),
            )
            // 3-segment proportional meter
            .child(
                div()
                    .w_full()
                    .h(u(10.))
                    .rounded(u(999.))
                    .bg(c(tok::TRACK))
                    .overflow_hidden()
                    .flex()
                    .child(div().h_full().w(gpui::relative(det_pct)).bg(c(tok::PRIMARY)))
                    .child(div().h_full().w(gpui::relative(roll_pct)).bg(c(tok::ROLL)))
                    .child(div().h_full().w(gpui::relative(other_pct)).bg(c(tok::GHOST))),
            )
            // 3 breakdown cells
            .child(
                div()
                    .flex()
                    .gap(u(6.))
                    .child(self.render_meter_cell(
                        "mc-det",
                        tok::PRIMARY,
                        "穩定發揮",
                        format!("{}", info.det),
                        tok::INK,
                        self.t("照實力穩穩吃滿", "照实力稳稳吃满", "Full stat, no RNG", "실력 그대로 적용", "乱数なしで確実反映"),
                        cx,
                    ))
                    .child(self.render_meter_cell(
                        "mc-roll",
                        tok::ROLL,
                        "臨場擲骰",
                        format!("{} ({roll_pct_str})", info.roll),
                        tok::ROLL_INK,
                        self.t("先看運氣浮動稀釋", "先看运气浮动稀释", "Rolled 0..value", "운에 따라 변동", "乱数でブレる判定"),
                        cx,
                    ))
                    .child(self.render_meter_cell(
                        "mc-raw",
                        tok::GHOST,
                        "直接查表",
                        format!("{other_cnt}"),
                        tok::INK,
                        self.t("少數直接讀原值", "少数直接读原值", "Direct raw read", "원값 직접 조회", "原値を直接参照"),
                        cx,
                    )),
            )
            .child(self.render_rich_line("dz-m-note", &read_takeaway, tok::MUTED, 11.5, cx))
            .children({
                let v23_notes = dossier_engine_notes(id, self.lang);
                (!v23_notes.is_empty()).then(|| {
                    div()
                        .pt(u(4.))
                        .border_t_1()
                        .border_color(c(tok::LINE))
                        .flex()
                        .flex_col()
                        .gap(u(4.))
                        .children(v23_notes.into_iter().map(|(tone, txt)| {
                            let (bg, border, fg) = match tone {
                                AttrBadgeTone::Danger => (tok::ERR_SOFT, tok::ERR, tok::ERR),
                                AttrBadgeTone::FreshGreen => {
                                    (tok::PRIMARY_SOFT, tok::PRIMARY, tok::PRIMARY)
                                }
                                AttrBadgeTone::HeadroomBlue
                                | AttrBadgeTone::HeadroomBlueActive => {
                                    (tok::NERF_SOFT, tok::NERF, tok::NERF_INK)
                                }
                                AttrBadgeTone::FlatTopAmber | AttrBadgeTone::AvoidIsoAmber => {
                                    (tok::BOOST_SOFT, tok::BOOST, tok::BOOST_INK)
                                }
                            };
                            div()
                                .px(u(7.))
                                .py(u(4.))
                                .rounded(u(6.))
                                .bg(c(bg))
                                .border_1()
                                .border_color(c(border))
                                .text_size(u(11.))
                                .line_height(u(15.5))
                                .text_color(c(fg))
                                .child(txt)
                        }))
                })
            });

        // Section 3: 實戰動作搭配公式 (flows naturally inside unified `.dz-body`, NO nested scroll!)
        let pairs_section = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(u(6.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .px(u(2.))
                    .child(
                        div()
                            .text_size(u(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(self.t(
                                "實戰動作搭配公式",
                                "实战动作搭配公式",
                                "Verified Match Formulas",
                                "실전 동작 조합 공식",
                                "実戦アクション計算式",
                            )),
                    )
                    .child(
                        div()
                            .text_size(u(11.5))
                            .text_color(c(tok::MUTED))
                            .child(match self.lang {
                                Lang::ZhTw => format!("{} / 17 條使用{name}", pairs.len()),
                                Lang::ZhCn => format!("{} / 17 条使用{name}", pairs.len()),
                                Lang::En => format!("{} / 17 use {name}", pairs.len()),
                                Lang::Ko => format!("{} / 17개에서 {name} 사용", pairs.len()),
                                Lang::Ja => format!("{} / 17式で{name}を使用", pairs.len()),
                            }),
                    ),
            )
            // Live impact callout
            .child(
                div()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .rounded(u(8.))
                    .bg(c(imp_bg))
                    .border_1()
                    .border_color(c(tok::LINE))
                    .child(div().w(u(3.)).flex_none().bg(c(imp_bar)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(u(8.))
                            .py(u(6.))
                            .text_size(u(11.5))
                            .line_height(u(16.5))
                            .text_color(c(tok::INK))
                            .child(imp_txt),
                    ),
            )
            .children(if pairs.is_empty() {
                vec![
                    div()
                        .p(u(12.))
                        .rounded(u(10.))
                        .bg(c(tok::SURFACE))
                        .border_1()
                        .border_color(c(tok::LINE_STRONG))
                        .text_size(u(11.5))
                        .line_height(u(17.5))
                        .text_color(c(tok::MUTED))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(tok::INK))
                                .mb(u(3.))
                                .child(match self.lang {
                                    Lang::ZhTw => format!("{name}沒有出現在 17 條已驗證公式中。"),
                                    Lang::ZhCn => format!("{name}没有出现在 17 条已验证公式中。"),
                                    Lang::En => format!("{name} does not appear in the 17 verified formulas."),
                                    Lang::Ko => format!("{name}은 17개 검증 공식에 직접 등장하지 않습니다."),
                                    Lang::Ja => format!("{name}は検証済み17式には直接登場しません。"),
                                }),
                        )
                        .child(match self.lang {
                            Lang::ZhTw => format!("它在引擎裡仍有 {} 次判定（{roll_pct_str} 靠臨場擲骰），分散在戰術判斷、AI 決策等零散位置。調整左側差距倍率仍會影響這些判定。", info.live),
                            Lang::ZhCn => format!("它在引擎里仍有 {} 次判定（{roll_pct_str} 靠临场掷骰），分散在战术判断、AI 决策等零散位置。调整左侧差距倍率仍会影响这些判定。", info.live),
                            Lang::En => format!("It still has {} {} ({roll_pct_str} RNG rolls) across tactical and AI decisions. Adjusting the Gap slider still affects all of them.", info.live, if info.live == 1 { "engine read" } else { "engine reads" }),
                            Lang::Ko => format!("그래도 엔진 내부에서 총 {}회 판정 ({roll_pct_str} 주사위)되며, 왼쪽 배율 슬라이더 조정이 이 판정들에 그대로 적용됩니다.", info.live),
                            Lang::Ja => format!("それでもエンジン内で計{}回（乱数{roll_pct_str}）判定されており、左の倍率調整はこれら全てに効きます。", info.live),
                        })
                        .into_any_element(),
                ]
            } else {
                pairs
                    .into_iter()
                    .map(|p| self.render_pairing_card(p, id, cx))
                    .collect()
            });

        // Footnote inside `.dz-body`
        let blind = div()
            .flex_none()
            .pt(u(2.))
            .pb(u(12.))
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(u(2.))
            .text_size(u(11.))
            .text_color(c(tok::SUBTLE))
            .child(self.t(
                "FM27 主引擎未加密區段實測 · ",
                "FM27 主引擎未加密区段实测 · ",
                "Measured from FM27 unencrypted engine · ",
                "FM27 비암호화 매치 엔진 실측 · ",
                "FM27非暗号化エンジン実測 · ",
            ))
            .child(self.render_tip_term(
                "dz-blind-denuvo",
                "Denuvo 加密保護區段",
                glossary_short_label("Denuvo 加密保護區段", self.lang),
                false,
                cx,
            ))
            .child(self.t("未涵蓋", "未涵盖", " excluded", " 제외", "は対象外"));

        // Full Right Column: Fixed sticky header + ONE unified `.dz-body` scroll area!
        div()
            .w(u(444.))
            .flex_none()
            .h_full()
            .bg(c(tok::BG))
            .border_l_1()
            .border_color(c(tok::LINE))
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_hidden()
            // Sticky Header
            .child(
                div()
                    .flex_none()
                    .px(u(14.))
                    .py(u(10.))
                    .border_b_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(u(8.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(u(2.))
                            .child(
                                div()
                                    .text_size(u(15.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(tok::INK))
                                    .child(format!("{name} · {}", self.t("白話引擎解析", "白话引擎解析", "Plain Engine Breakdown", "엔진 상세 해설", "エンジン詳細解説"))),
                            )
                            .child(
                                div()
                                    .text_size(u(11.5))
                                    .text_color(c(tok::MUTED))
                                    .child(self.t(
                                        "原版 VS 改後即時對照，隨左側滑桿同步更新",
                                        "原版 VS 改后实时对照，随左侧滑杆同步更新",
                                        "Live Vanilla vs Mod comparison synced to sliders",
                                        "원판 VS 모드 실시간 비교 · 슬라이더 연동",
                                        "原版 VS 変更後をスライダーとリアルタイム連動",
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .px(u(8.))
                            .py(u(2.))
                            .rounded(u(999.))
                            .bg(c(tok::FILL))
                            .border_1()
                            .border_color(c(tok::LINE))
                            .text_size(u(11.))
                            .text_color(c(tok::MUTED))
                            .child(match self.lang {
                                Lang::ZhTw => format!("編號 #{id} · {cat}"),
                                Lang::ZhCn => format!("编号 #{id} · {cat}"),
                                Lang::En => format!("#{id} · {cat}"),
                                Lang::Ko => format!("번호 #{id} · {cat}"),
                                Lang::Ja => format!("番号 #{id} · {cat}"),
                            }),
                    ),
            )
            // Unified full-column scrollable `.dz-body` + interactive vertical scrollbar
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("dz-body-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.dossier_scroll)
                            .on_scroll_wheel(cx.listener(|this, _, _, cx| {
                                if this.hover_tip.is_some() {
                                    this.hover_tip = None;
                                    cx.notify();
                                }
                            }))
                            .pl(u(14.))
                            .pr(u(16.))
                            .py(u(10.))
                            .flex()
                            .flex_col()
                            .gap(u(10.))
                            .child(card1)
                            .child(card2)
                            .children(self.render_star_active_card(cx))
                            .child(pairs_section)
                            .child(blind),
                    )
                    .children(self.render_vscrollbar(
                        "dz-vbar",
                        &self.dossier_scroll,
                        crate::app::ActiveDrag::DossierScroll,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_span_row(
        &self,
        label: &str,
        is_mod: bool,
        left_pct: f32,
        width_pct: f32,
        bar_col: u32,
        right_txt: String,
        right_col: u32,
    ) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(u(8.))
            .h(u(18.))
            .child(
                div()
                    .w(u(34.))
                    .flex_none()
                    .text_size(u(11.5))
                    .when(is_mod, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(c(tok::PRIMARY)))
                    .when(!is_mod, |d| d.text_color(c(tok::MUTED)))
                    .child(label.to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .h(u(7.))
                    .rounded(u(999.))
                    .bg(c(tok::TRACK))
                    .relative()
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(gpui::relative(left_pct))
                            .w(gpui::relative(width_pct))
                            .rounded(u(999.))
                            .bg(c(bar_col)),
                    ),
            )
            .child(
                div()
                    .w(u(108.))
                    .flex_none()
                    .text_right()
                    .font_family(FONT_MONO)
                    .text_size(u(11.))
                    .font_weight(if is_mod { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(c(right_col))
                    .child(right_txt),
            )
            .into_any_element()
    }

    fn render_score5_table(&self, id: i32) -> AnyElement {
        let (anc_fm, _) = self.active_pivot(id);
        let samples = score5_samples(anc_fm);
        let traces: Vec<_> = samples
            .iter()
            .map(|&fm| trace_attr_in_state(&self.config, id, fm, self.match_state))
            .collect();
        div()
            .rounded(u(7.))
            .border_1()
            .border_color(c(tok::LINE))
            .overflow_hidden()
            .flex()
            .flex_col()
            // Header row
            .child(
                div()
                    .flex()
                    .bg(c(tok::SURFACE_SUBTLE))
                    .text_size(u(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(tok::SUBTLE))
                    .child(
                        div()
                            .w(u(40.))
                            .flex_none()
                            .px(u(6.))
                            .py(u(3.))
                            .child(self.t("顯示", "显示", "FM", "표시", "表示")),
                    )
                    .children(samples.iter().map(|&fm| {
                        let is_anc = fm == anc_fm;
                        let lbl = match (self.lang, is_anc) {
                            (Lang::ZhTw | Lang::ZhCn, true) => format!("{fm} 分*"),
                            (Lang::ZhTw | Lang::ZhCn, false) => format!("{fm} 分"),
                            (Lang::En | Lang::Ja, true) => format!("{fm}*"),
                            (Lang::En | Lang::Ja, false) => format!("{fm}"),
                            (Lang::Ko, true) => format!("{fm}점*"),
                            (Lang::Ko, false) => format!("{fm}점"),
                        };
                        div()
                            .flex_1()
                            .py(u(3.))
                            .flex()
                            .justify_center()
                            .when(is_anc, |d| d.bg(c(tok::PRIMARY_SOFT)).text_color(c(tok::PRIMARY)))
                            .child(lbl)
                    })),
            )
            // Vanilla row
            .child(
                div()
                    .flex()
                    .border_t_1()
                    .border_color(c(tok::LINE))
                    .text_size(u(11.5))
                    .child(
                        div()
                            .w(u(40.))
                            .flex_none()
                            .px(u(6.))
                            .py(u(3.))
                            .bg(c(tok::SURFACE_SUBTLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::MUTED))
                            .child(self.t("原版", "原版", "Base", "원판", "原版")),
                    )
                    .children(traces.iter().map(|t| {
                        div()
                            .flex_1()
                            .py(u(3.))
                            .flex()
                            .justify_center()
                            .font_family(FONT_MONO)
                            .text_color(c(tok::GHOST_INK))
                            .when(t.fm == anc_fm, |d| d.bg(c(tok::PRIMARY_SOFT)))
                            .child(t.v_out.to_string())
                    })),
            )
            // Modded row
            .child(
                div()
                    .flex()
                    .border_t_1()
                    .border_color(c(tok::LINE))
                    .text_size(u(11.5))
                    .child(
                        div()
                            .w(u(40.))
                            .flex_none()
                            .px(u(6.))
                            .py(u(3.))
                            .bg(c(tok::SURFACE_SUBTLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::PRIMARY))
                            .child(self.t("改後", "改后", "Mod", "모드", "変更")),
                    )
                    .children(traces.iter().map(|t| {
                        let d = t.m_out - t.v_out;
                        let d_col = if d > 0 {
                            tok::BOOST_INK
                        } else if d < 0 {
                            tok::NERF_INK
                        } else {
                            tok::SUBTLE
                        };
                        let d_str = if d > 0 {
                            format!("+{d}")
                        } else if d < 0 {
                            format!("−{}", d.abs())
                        } else {
                            String::new()
                        };
                        div()
                            .flex_1()
                            .py(u(3.))
                            .flex()
                            .items_baseline()
                            .justify_center()
                            .gap(u(2.))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .when(t.fm == anc_fm, |d_el| d_el.bg(c(tok::PRIMARY_SOFT)))
                            .child(t.m_out.to_string())
                            .when(!d_str.is_empty(), |d_el| {
                                d_el.child(
                                    div()
                                        .text_size(u(10.))
                                        .text_color(c(d_col))
                                        .child(d_str),
                                )
                            })
                    })),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_meter_cell(
        &self,
        id_salt: &'static str,
        swatch: u32,
        tip_key: &'static str,
        value: String,
        val_col: u32,
        sub: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_1()
            .min_w_0()
            .px(u(5.))
            .py(u(5.))
            .rounded(u(6.))
            .bg(c(tok::SURFACE_SUBTLE))
            .border_1()
            .border_color(c(tok::LINE))
            .flex()
            .flex_col()
            .gap(u(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(3.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(3.))
                            .text_size(u(10.5))
                            .child(div().w(u(7.)).h(u(7.)).rounded(u(2.)).bg(c(swatch)))
                            .child(self.render_tip_term(
                                id_salt,
                                tip_key,
                                glossary_short_label(tip_key, self.lang),
                                true,
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(u(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(val_col))
                            .child(value),
                    ),
            )
            .child(
                div()
                    .text_size(u(10.5))
                    .text_color(c(tok::MUTED))
                    .child(sub),
            )
            .into_any_element()
    }

    fn render_pairing_card(
        &self,
        p: &'static crate::engine::EnginePairing,
        cur_id: i32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut card = div()
            .flex_none()
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .rounded(u(10.))
            .p(u(10.))
            .flex()
            .flex_col()
            .gap(u(6.))
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(6.))
                    .child(
                        div()
                            .text_size(u(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(p.title.get(self.lang)),
                    )
                    .child(
                        div()
                            .px(u(7.))
                            .py(u(1.))
                            .rounded(u(999.))
                            .bg(c(tok::FILL))
                            .text_size(u(10.5))
                            .text_color(c(tok::MUTED))
                            .child(p.tag.get(self.lang)),
                    ),
            )
            // Plain desc with interactive scene hover spans
            .child(self.render_rich_line(&format!("p{}-d", p.id), p.desc.get(self.lang), tok::MUTED, 11.5, cx));

        // Optional weight breakdown bar
        if let Some(wb) = p.weight {
            let legend = wb
                .parts
                .iter()
                .map(|part| format!("{} {:.1}%", part.label.get(self.lang), part.pct).replace(".0%", "%"))
                .collect::<Vec<_>>()
                .join(" · ");
            let sep = self.t("：", "：", ": ", ": ", "：");
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(3.))
                    .child(
                        div()
                            .w_full()
                            .h(u(7.))
                            .rounded(u(999.))
                            .overflow_hidden()
                            .flex()
                            .gap(u(2.))
                            .children(wb.parts.iter().map(|part| {
                                let mine = part.ids.contains(&cur_id);
                                div()
                                    .h_full()
                                    .w(gpui::relative(part.pct / 100.0))
                                    .bg(c(if mine { tok::PRIMARY } else { tok::LINE_STRONG }))
                            })),
                    )
                    .child(
                        div()
                            .text_size(u(11.))
                            .text_color(c(tok::MUTED))
                            .child(format!("{}{sep}{legend}", wb.label.get(self.lang))),
                    ),
            );
        }

        // Formula list box
        card = card
            .child(
                div()
                    .rounded(u(7.))
                    .bg(c(tok::CODE_BG))
                    .px(u(8.))
                    .py(u(6.))
                    .flex()
                    .flex_col()
                    .gap(u(3.))
                    .children(p.formulas.get(self.lang).iter().enumerate().map(|(fi, line)| {
                        self.render_rich_line(
                            &format!("p{}-f{fi}", p.id),
                            line,
                            tok::INK,
                            11.5,
                            cx,
                        )
                    })),
            )
            // Clickable attribute jump chips
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(u(4.))
                    .children(p.attrs.iter().map(|&aid| {
                        let is_me = aid == cur_id;
                        let lbl = attr_name(aid, self.lang);
                        div()
                            .id(SharedString::from(format!("p{}-chip-{aid}", p.id)))
                            .px(u(8.))
                            .py(u(2.))
                            .rounded(u(999.))
                            .border_1()
                            .text_size(u(11.))
                            .when(is_me, |d| {
                                d.bg(c(tok::PRIMARY_SOFT))
                                    .border_color(c(tok::PRIMARY))
                                    .text_color(c(tok::PRIMARY))
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(!is_me, |d| {
                                d.bg(c(tok::SURFACE))
                                    .border_color(c(tok::LINE_STRONG))
                                    .text_color(c(tok::INK))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_attr(aid);
                                        cx.notify();
                                    }))
                            })
                            .child(lbl)
                    })),
            );

        card.into_any_element()
    }
}

/// Computes `(left_frac, width_frac)` for the dossier span bar without panicking
/// when `lo == hi == max_v` (ceiling-clamped constant) or `lo > hi` (negative slope).
pub(crate) fn span_bar_pcts(lo: i32, hi: i32, max_v: i32) -> (f32, f32) {
    let (lo_ord, hi_ord) = (lo.min(hi), lo.max(hi));
    let denom = max_v.max(1) as f32;
    let left = (lo_ord as f32 / denom).clamp(0.0, 0.98);
    let rem = (1.0 - left).max(0.0);
    let min_w = 0.02_f32.min(rem);
    let width = ((hi_ord - lo_ord) as f32 / denom).clamp(min_w, rem);
    (left, width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{axis_max, span_compare};
    use crate::model::LeverConfig;

    #[test]
    fn score5_samples_include_the_actual_anchor_once() {
        let cfg = LeverConfig::realism();
        assert_eq!(score5_samples(cfg.channel_pivot(38).0), [1, 10, 12, 18, 20]);
        assert_eq!(score5_samples(cfg.channel_pivot(53).0), [1, 10, 13, 18, 20]);
        for fm in 1..=20 {
            let samples = score5_samples(fm);
            assert!(samples.contains(&fm));
            assert!(samples.windows(2).all(|pair| pair[0] < pair[1]));
        }
    }

    #[test]
    fn span_bar_pcts_never_panics_on_ceiling_constant_or_negative_slope() {
        // FM 27.2.0 cap: `remap 38 0 127 1 127` -> raw 127 capped to 100 -> endpoints (50, 50), axis_max 50
        let cfg = LeverConfig::parse_strict("remap 38 0 127 1 127\n").unwrap();
        let sp = span_compare(&cfg, 38);
        let max_v = axis_max(38);
        assert_eq!(max_v, 50);
        assert_eq!((sp.m_lo, sp.m_hi), (50, 50));
        let (ml, mw) = span_bar_pcts(sp.m_lo, sp.m_hi, max_v);
        assert!(ml >= 0.0 && mw >= 0.0 && ml + mw <= 1.0001);

        // Floor constant (0, 0)
        let (fl, fw) = span_bar_pcts(0, 0, 50);
        assert_eq!(fl, 0.0);
        assert!((fw - 0.02).abs() < 1e-6);

        // Negative slope (lo > hi)
        let neg = LeverConfig::parse_strict("remap 38 -1 120 1 127\n").unwrap();
        let sp_neg = span_compare(&neg, 38);
        let (nl, nw) = span_bar_pcts(sp_neg.m_lo, sp_neg.m_hi, max_v);
        assert!(nl >= 0.0 && nw >= 0.0 && nl + nw <= 1.0001);

        // Foot slots (#39/#40) bypass the FM 27.2.0 <= 100 upper clamp (axis_max = 26)
        for foot_id in [39, 40] {
            let f_cfg = LeverConfig::parse_strict(&format!("remap {foot_id} 0 127 1 127\n")).unwrap();
            let f_sp = span_compare(&f_cfg, foot_id);
            let f_max = axis_max(foot_id);
            assert_eq!(f_max, 26);
            assert_eq!((f_sp.m_lo, f_sp.m_hi), (26, 26));
            let (fl2, fw2) = span_bar_pcts(f_sp.m_lo, f_sp.m_hi, f_max);
            assert!(fl2 >= 0.0 && fw2 >= 0.0 && fl2 + fw2 <= 1.0001);
        }

        // Extreme negative / zero max_v defensive bounds
        let (zl, zw) = span_bar_pcts(-50, 120, 0);
        assert!(zl >= 0.0 && zw >= 0.0 && zl + zw <= 1.0001);
    }
}

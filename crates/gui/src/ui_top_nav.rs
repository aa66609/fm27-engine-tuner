use crate::app::{OpenModal, TunerApp};
use crate::i18n::{Lang, pick};
use crate::stage25d::{IconKind, icon_canvas};
use crate::star_text::{self, StarText};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_tip::text_tip;
use crate::ws::Workspace;
use gpui::{AnyElement, Context, CursorStyle, FontWeight, IntoElement, SharedString, div, prelude::*};

/// Exact 5-language TopNavBar tab labels per visual spec §3.3.
pub(crate) fn nav_tab_label(target: Workspace, lang: Lang) -> &'static str {
    match target {
        Workspace::Attr => star_text::text(StarText::WsAttr, lang),
        Workspace::Star => star_text::text(StarText::WsStar, lang),
        Workspace::Hero => star_text::text(StarText::WsHero, lang),
        Workspace::Sandbox => pick(lang, "沙盒", "沙盒", "Sandbox", "샌드박스", "サンドボックス"),
        Workspace::AnimLib => pick(lang, "動作庫", "动作库", "Move Library", "동작 라이브러리", "動作ライブラリ"),
    }
}

/// Formats an integer with ASCII comma thousands separators (e.g. `5949` -> `"5,949"`).
pub(crate) fn format_thousands(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, &b) in bytes.iter().enumerate() {
        let rem = bytes.len() - idx;
        if idx > 0 && rem % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

fn filter_nonzero_badge(raw: Option<String>) -> Option<String> {
    raw.filter(|s| !s.is_empty() && s != "0")
}

fn hero_observe_tip(lang: Lang) -> String {
    let mode = fm27_tuner_core::vocab::hero_mode_name(fm27_tuner_core::HeroMode::Observe, lang);
    match lang {
        Lang::ZhTw | Lang::ZhCn => format!("英雄模式{mode}"),
        Lang::En => format!("Hero Mode: {mode}"),
        Lang::Ko => format!("{mode} 모드"),
        Lang::Ja => format!("{mode}モード"),
    }
}

struct NavTabView {
    target: Workspace,
    label: &'static str,
    dots: [Option<u32>; 2],
    badge: Option<String>,
    tip: String,
}

impl TunerApp {
    /// Renders the global 44px 5-tab top navigation bar per visual spec §3.
    pub(crate) fn render_top_nav_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let logical_w = self.window_size.0 / self.last_scale_out.effective_scale.max(0.5);
        let nav_tabs = div()
            .flex_none()
            .h(u(32.))
            .flex()
            .items_center()
            .gap(u(2.))
            .children(Workspace::ALL.into_iter().map(|target| {
                let view = self.nav_tab_view(target);
                self.render_nav_tab(view, cx)
            }));
        div()
            .flex_none()
            .h(u(44.))
            .w_full()
            .px(u(12.))
            .bg(c(tok::SURFACE))
            .border_b_1()
            .border_color(c(tok::LINE))
            .flex()
            .items_center()
            .child(self.render_nav_left(logical_w))
            .child(nav_tabs)
            .child(self.render_nav_right(logical_w, cx))
            .into_any_element()
    }

    fn render_nav_left(&self, logical_w: f32) -> AnyElement {
        let show_version = logical_w >= 1120.0;
        let show_brand_text = logical_w >= 960.0;
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_start()
            .child(
                div()
                    .flex_none()
                    .w(u(22.))
                    .h(u(22.))
                    .rounded(u(6.))
                    .bg(c(tok::PRIMARY))
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(FONT_MONO)
                    .text_size(u(10.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(tok::PRIMARY_INK))
                    .child("27"),
            )
            .when(show_brand_text, |d| {
                d.child(
                    div()
                        .ml(u(8.))
                        .text_size(u(13.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(tok::INK))
                        .whitespace_nowrap()
                        .child(self.t(
                            "FM27 引擎調校台",
                            "FM27 引擎调校台",
                            "FM27 Engine Tuner",
                            "FM27 엔진 튜너",
                            "FM27 エンジン調整",
                        )),
                )
            })
            .when(show_version, |d| {
                d.child(
                    div()
                        .ml(u(6.))
                        .flex_none()
                        .h(u(16.))
                        .px(u(5.))
                        .rounded(u(4.))
                        .bg(c(tok::FILL))
                        .flex()
                        .items_center()
                        .font_family(FONT_MONO)
                        .text_size(u(10.))
                        .text_color(c(tok::MUTED))
                        .whitespace_nowrap()
                        .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                )
            })
            .into_any_element()
    }

    fn render_nav_right(&self, logical_w: f32, cx: &mut Context<Self>) -> AnyElement {
        let nav_button = |id: &'static str| {
            div().id(id).flex_none().h(u(24.)).px(u(8.)).rounded(u(6.))
                .bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG))
                .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                .text_size(u(11.5)).font_weight(FontWeight::MEDIUM).text_color(c(tok::MUTED))
                .whitespace_nowrap().flex().items_center().cursor(CursorStyle::PointingHand)
        };
        let show_kbd = logical_w >= 1100.0;
        let dark = self.theme.is_dark();
        let theme_lbl = if dark {
            self.t("淺色", "浅色", "Light", "라이트", "ライト")
        } else {
            self.t("深色", "深色", "Dark", "다크", "ダーク")
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_end()
            .gap(u(6.))
            .child(
                nav_button("theme-btn")
                    .gap(u(4.))
                    .on_click(cx.listener(|this, _, _, cx| this.action_toggle_theme(cx)))
                    .child(icon_canvas(if dark { IconKind::IconSun } else { IconKind::IconMoon }, 12., tok::MUTED))
                    .child(theme_lbl),
            )
            .child(
                nav_button("lang-btn")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.commit_active_edit_buffer();
                        this.modal = if this.modal == Some(OpenModal::LanguagePicker) {
                            None
                        } else {
                            Some(OpenModal::LanguagePicker)
                        };
                        cx.notify();
                    }))
                    .child(format!("{} ▾", self.lang.short_code())),
            )
            .when(show_kbd, |d| {
                d.child(
                    div()
                        .flex_none()
                        .h(u(18.))
                        .px(u(6.))
                        .rounded(u(4.))
                        .bg(c(tok::FILL))
                        .flex()
                        .items_center()
                        .font_family(FONT_MONO)
                        .text_size(u(10.5))
                        .text_color(c(tok::MUTED))
                        .whitespace_nowrap()
                        .child("Ctrl 1–5"),
                )
            })
            .into_any_element()
    }

    fn nav_tab_view(&self, target: Workspace) -> NavTabView {
        let label = nav_tab_label(target, self.lang);
        let shortcut = format!("Ctrl+{}", target.ctrl_digit());
        match target {
            Workspace::Attr => {
                let n = self.config.modified_channel_count(&self.baseline_config);
                let dot = if n > 0 { tok::BOOST } else { tok::GHOST };
                let badge = (n > 0).then(|| n.to_string());
                let detail = if n > 0 {
                    match self.lang {
                        Lang::ZhTw => format!("已修改 {n} 項屬性"),
                        Lang::ZhCn => format!("已修改 {n} 项属性"),
                        Lang::En => format!("{n} modified"),
                        Lang::Ko => format!("{n}개 수정됨"),
                        Lang::Ja => format!("{n}項目を変更中"),
                    }
                } else {
                    self.t("與基準一致", "与基准一致", "Matches baseline", "기준 설정과 동일", "基準設定と一致").to_owned()
                };
                NavTabView { target, label, dots: [Some(dot), None], badge, tip: format!("{label} · {shortcut} · {detail}") }
            }
            Workspace::Star => {
                let on = self.config.star_flair.is_enabled();
                let dot = if on { tok::PRIMARY } else { tok::GHOST };
                let detail = if on {
                    self.t("明星加成已啟用", "明星加成已启用", "Star Boost active", "스타 부스트 활성", "スターブースト有効")
                } else {
                    self.t("明星加成關閉", "明星加成关闭", "Star Boost off", "스타 부스트 꺼짐", "スターブースト無効")
                };
                NavTabView { target, label, dots: [Some(dot), None], badge: None, tip: format!("{label} · {shortcut} · {detail}") }
            }
            Workspace::Hero => {
                let (dot, raw_count) = self.hero_ws_badge();
                let badge = filter_nonzero_badge(raw_count);
                let detail = match (dot, badge.as_deref()) {
                    (tok::ERR, _) => self.t("英雄設定檔無效", "英雄配置文件无效", "Hero config invalid", "히어로 설정 오류", "ヒーロー設定エラー").to_owned(),
                    (tok::PRIMARY, Some(c)) => match self.lang {
                        Lang::ZhTw => format!("英雄模式開啟（{c} 人）"),
                        Lang::ZhCn => format!("英雄模式开启（{c} 人）"),
                        Lang::En => format!("Hero Mode on ({c})"),
                        Lang::Ko => format!("히어로 모드 켜짐 ({c}명)"),
                        Lang::Ja => format!("ヒーロー有効（{c}人）"),
                    },
                    (tok::ROLL, _) => hero_observe_tip(self.lang),
                    _ => self.t("英雄模式關閉", "英雄模式关闭", "Hero Mode off", "히어로 모드 꺼짐", "ヒーロー無効").to_owned(),
                };
                NavTabView { target, label, dots: [Some(dot), None], badge, tip: format!("{label} · {shortcut} · {detail}") }
            }
            Workspace::Sandbox => {
                let (dot1, dot2, detail) = self.sandbox_nav_status();
                NavTabView { target, label, dots: [Some(dot1), dot2], badge: None, tip: format!("{label} · {shortcut} · {detail}") }
            }
            Workspace::AnimLib => {
                let (dot1, dot2, badge, detail) = self.anim_nav_status();
                NavTabView { target, label, dots: [Some(dot1), dot2], badge, tip: format!("{label} · {shortcut} · {detail}") }
            }
        }
    }

    fn sandbox_nav_status(&self) -> (u32, Option<u32>, String) {
        let what_if_n = self.ws.sandbox.what_if_override_count();
        let computing = self.ws.sandbox.is_computing();
        let has_patch = self.ws.sianim_patch.has_any_changes();
        let dot1 = if what_if_n > 0 {
            tok::BOOST
        } else if computing {
            tok::GHOST
        } else {
            tok::PRIMARY
        };
        let dot2 = has_patch.then_some(tok::ROLL);
        let mut detail = if what_if_n > 0 {
            match self.lang {
                Lang::ZhTw => format!("What-If 覆寫中（{what_if_n} 項）"),
                Lang::ZhCn => format!("What-If 覆盖中（{what_if_n} 项）"),
                Lang::En => format!("What-If overrides ({what_if_n})"),
                Lang::Ko => format!("What-If 덮어쓰기 ({what_if_n}개)"),
                Lang::Ja => format!("What-If 上書き中（{what_if_n}件）"),
            }
        } else if computing {
            self.t("重算中", "重算中", "Recomputing", "재계산 중", "再計算中").to_owned()
        } else {
            self.t("即時同步主調校台", "实时同步主调校台", "Live sync with workbench", "작업대와 실시간 동기화", "メイン設定とライブ同期").to_owned()
        };
        if has_patch {
            detail.push_str(" · ");
            detail.push_str(self.t(
                "有待部署的動作檔補丁",
                "有待应用的动作文件补丁",
                "Pending sianim patch",
                "적용 대기 중인 sianim 패치",
                "未反映の動作ファイルパッチあり",
            ));
        }
        (dot1, dot2, detail)
    }

    fn anim_nav_status(&self) -> (u32, Option<u32>, Option<String>, String) {
        let loaded = self.ws.anim.is_loaded();
        let scanning = self.ws.anim.is_scanning();
        let count = self.ws.anim.total_clip_count();
        let disk_patched = self.ws.anim.is_disk_patched();
        let dot1 = if loaded { tok::PRIMARY } else { tok::GHOST };
        let dot2 = disk_patched.then_some(tok::ROLL);
        let badge = (loaded && count > 0).then(|| format_thousands(count));
        let mut detail = if loaded {
            let n = format_thousands(count);
            match self.lang {
                Lang::ZhTw => format!("已載入 {n} 個動作"),
                Lang::ZhCn => format!("已加载 {n} 个动作"),
                Lang::En => format!("{n} clips loaded"),
                Lang::Ko => format!("{n}개 동작 로드됨"),
                Lang::Ja => format!("{n}件の動作を読込済"),
            }
        } else if scanning {
            self.t("掃描 sianim 中", "扫描 sianim 中", "Scanning sianim", "sianim 스캔 중", "sianim スキャン中").to_owned()
        } else {
            self.t("未載入 sianim 動作檔", "未加载 sianim 动作文件", "sianim not loaded", "sianim 미로드", "sianim 未読込").to_owned()
        };
        if disk_patched {
            detail.push_str(" · ");
            detail.push_str(self.t(
                "磁碟上的 pack.cat 已修補",
                "磁盘上的 pack.cat 已修补",
                "pack.cat patched on disk",
                "디스크의 pack.cat 패치됨",
                "ディスク上の pack.cat はパッチ済",
            ));
        }
        (dot1, dot2, badge, detail)
    }

    fn render_nav_tab(&self, view: NavTabView, cx: &mut Context<Self>) -> AnyElement {
        let on = self.ws.active == view.target;
        let target = view.target;
        let has_dots = view.dots[0].is_some() || view.dots[1].is_some();
        let scale = self.last_scale_out.effective_scale;
        let tip = view.tip;
        let font = self.lang.font();

        div()
            .id(SharedString::from(format!("nav-tab-{target:?}")))
            .relative().flex_none().h(u(32.)).min_w(u(64.)).px(u(10.)).rounded(u(7.))
            .flex().items_center().justify_center().gap(u(6.))
            .text_size(u(12.5)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap()
            .cursor(CursorStyle::PointingHand)
            .tooltip(text_tip(tip, font, scale))
            .when(on, |d| {
                d.bg(c(tok::PRIMARY_SOFT)).text_color(c(tok::PRIMARY))
                    .child(div().absolute().left(u(8.)).right(u(8.)).bottom(u(-6.)).h(u(2.)).bg(c(tok::PRIMARY)))
            })
            .when(!on, |d| d.text_color(c(tok::MUTED)).hover(|s| s.bg(c(tok::SURFACE_SUBTLE)).text_color(c(tok::INK))))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.switch_workspace(target);
                cx.notify();
            }))
            .when(has_dots, |d| {
                d.child(
                    div().flex_none().flex().items_center().gap(u(3.)).children(
                        view.dots.into_iter().flatten().map(|col| div().flex_none().w(u(6.)).h(u(6.)).rounded(u(999.)).bg(c(col))),
                    ),
                )
            })
            .child(view.label)
            .children(view.badge.map(|n| {
                div()
                    .flex_none().font_family(FONT_MONO).text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(if on { tok::PRIMARY } else { tok::MUTED })).child(n)
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_labels_match_spec_across_five_languages() {
        let expected = [
            (Lang::ZhTw, ["屬性", "明星", "英雄", "沙盒", "動作庫"]),
            (Lang::ZhCn, ["属性", "明星", "英雄", "沙盒", "动作库"]),
            (Lang::En, ["Attributes", "Stars", "Heroes", "Sandbox", "Move Library"]),
            (Lang::Ko, ["능력치", "스타", "히어로", "샌드박스", "동작 라이브러리"]),
            (Lang::Ja, ["能力値", "スター", "ヒーロー", "サンドボックス", "動作ライブラリ"]),
        ];
        for (lang, row) in expected {
            for (ws, label) in Workspace::ALL.into_iter().zip(row) {
                assert_eq!(nav_tab_label(ws, lang), label, "{lang:?} {ws:?}");
            }
        }
    }

    #[test]
    fn thousands_formatting_and_zero_badge_hiding() {
        assert_eq!(format_thousands(0), "0");
        assert_eq!(format_thousands(42), "42");
        assert_eq!(format_thousands(999), "999");
        assert_eq!(format_thousands(1000), "1,000");
        assert_eq!(format_thousands(5949), "5,949");
        assert_eq!(format_thousands(1234567), "1,234,567");
        assert_eq!(filter_nonzero_badge(Some("0".into())), None);
        assert_eq!(filter_nonzero_badge(Some(String::new())), None);
        assert_eq!(filter_nonzero_badge(Some("!".into())), Some("!".into()));
        assert_eq!(filter_nonzero_badge(Some("12".into())), Some("12".into()));
        for lang in Lang::ALL {
            let mode = fm27_tuner_core::vocab::hero_mode_name(fm27_tuner_core::HeroMode::Observe, lang);
            assert!(hero_observe_tip(lang).contains(mode), "{lang:?}");
        }
    }
}

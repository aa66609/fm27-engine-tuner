use crate::anim_text::{self, AnimText};
use crate::app::{ToastKind, TunerApp};
use crate::sandbox_deck_state::set_deck_theater_mode;
use crate::sandbox_desk::{SandboxDesk, SandboxPlayerState};
use crate::stage25d::{IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_anim_studio::{anim_island, anim_switch, island_header};
use crate::ui_anim_studio_dock::anim_contacts;
use crate::ws::Workspace;
use fm27_sandbox::patch::{HiddenPatchSpec, PassSkillTarget, SkillsLongMode, hidden_patch_spec};
use fm27_sandbox::sianim::{AnimBankId, AnimCategoryId, AnimClipData, AnimClipMeta, AnimGender, AnimTier};
use fm27_sandbox::sim::{PlayerGender, PodVariant};
use fm27_tuner_core::Lang;
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, SharedString, Stateful, Window, div, prelude::*};
use std::time::Instant;

pub(crate) fn archived(meta: &AnimClipMeta) -> bool {
    meta.is_hidden || meta.is_unlockable_hidden
}

pub(crate) fn display_clip_id(meta: &AnimClipMeta) -> String {
    if meta.bank == AnimBankId::Pack { format!("#{}", meta.id) } else { format!("L#{}", meta.id + 1) }
}

fn patch_for(meta: &AnimClipMeta) -> Option<&'static HiddenPatchSpec> {
    (meta.bank == AnimBankId::Pack).then(|| hidden_patch_spec(meta.id as u32)).flatten()
}

fn scenario_for_clip(meta: &AnimClipMeta) -> &'static str {
    if archived(meta) {
        return match meta.id { 5253 => "1v2_front_rear", 4716 => "1v1_wing_cut", _ => "1v1_front" };
    }
    if meta.action_ids.iter().any(|a| matches!(a, 4..=6)) {
        return if meta.category == AnimCategoryId::Dribbling { "1v1_wing_cut" } else { "1v1_front" };
    }
    if meta.action_ids.contains(&2) { return "rabona_cross"; }
    if meta.action_ids.contains(&3) { return "overhead_shot"; }
    if meta.action_ids.contains(&1) && meta.duration_sec <= 3.2 {
        let path = meta.path.to_ascii_lowercase();
        if path.contains("outstep") || path.contains("outside") || path.contains("trivela") { return "trivela_pass"; }
    }
    match meta.category {
        AnimCategoryId::Defending => "1v2_front_rear",
        AnimCategoryId::Dribbling => "1v1_wing_cut",
        _ => "1v1_front",
    }
}

fn align_ordinary_player(player: &mut SandboxPlayerState, meta: &AnimClipMeta) {
    let gender = if meta.gender.is_female() { PlayerGender::Female } else { PlayerGender::Male };
    let want_gk = meta.category == AnimCategoryId::Goalkeeper || meta.sub_category == "gk_locomotion";
    player.set_gender(gender);
    player.set_goalkeeper(want_gk);
}

#[derive(Debug, PartialEq, Eq)]
enum Handoff { PreviewOnly, AskVanilla, Send(PodVariant) }

fn sandbox_destination(meta: &AnimClipMeta, side: PodVariant, confirmed: bool) -> Handoff {
    if archived(meta) {
        if patch_for(meta).is_none() { return Handoff::PreviewOnly; }
        if side == PodVariant::Vanilla && !confirmed { return Handoff::AskVanilla; }
    }
    Handoff::Send(side)
}

fn handoff_banner(meta: &AnimClipMeta, side: PodVariant, lang: Lang) -> (String, String, PodVariant) {
    let mut label = meta.label(lang).to_owned();
    if meta.bank != AnimBankId::Pack {
        label = label.replacen(&format!(" #{} (", meta.id + 1), " (", 1);
    }
    if archived(meta) && side == PodVariant::Vanilla {
        label = format!("{} (0:NONE) · {label}", stext(StageText::WarnVanillaTitle, lang));
    }
    (display_clip_id(meta), label, side)
}

fn prepare_handoff(sandbox: &mut SandboxDesk, meta: &AnimClipMeta, side: PodVariant, lang: Lang) -> Option<u32> {
    set_deck_theater_mode(&mut sandbox.deck, false, Instant::now());
    sandbox.deck.overlays.drawer = None;
    sandbox.deck.overlays.reel_auto_playing = false;
    sandbox.deck.single_side = side;
    sandbox.deck.clip_handoff_banner = Some(handoff_banner(meta, side, lang));
    if archived(meta) && side == PodVariant::Tuned && meta.bank == AnimBankId::Pack {
        return Some(meta.id as u32);
    }
    let player = if side == PodVariant::Tuned { sandbox.effective_right_player_mut() } else { &mut sandbox.player };
    align_ordinary_player(player, meta);
    sandbox.scenario.apply_preset(scenario_for_clip(meta), lang);
    sandbox.run.initialized = true;
    None
}

pub(crate) fn anim_id_badge(meta: &AnimClipMeta) -> Div {
    div().flex_none().px(u(9.)).h(u(25.)).rounded(u(99.)).flex().items_center()
        .font_family(FONT_MONO).font_weight(FontWeight::BOLD).text_size(u(12.))
        .bg(c(if archived(meta) { tok::ROLL } else { tok::INK })).text_color(c(tok::BG))
        .child(display_clip_id(meta))
}

fn tag() -> Div {
    div().flex_none().px(u(6.)).h(u(20.)).rounded(u(99.)).flex().items_center().gap(u(3.))
        .bg(c(tok::FILL)).text_size(u(10.5)).text_color(c(tok::MUTED)).whitespace_nowrap()
}

impl TunerApp {
    pub(crate) fn send_anim_clip_to_sandbox(&mut self, target_side: PodVariant, cx: &mut Context<Self>) -> bool {
        self.anim_handoff(target_side, false, cx)
    }

    fn anim_handoff(&mut self, target: PodVariant, confirm: bool, cx: &mut Context<Self>) -> bool {
        let Some(meta) = self.ws.anim.selected_meta().cloned() else { return false; };
        if confirm && self.ws.anim.studio.warn_vanilla_hidden != Some(meta.id) { return false; }
        let side = match sandbox_destination(&meta, target, confirm) {
            Handoff::PreviewOnly => {
                self.set_toast(ToastKind::Warning, stext(StageText::HiddenUnsupportedToast, self.lang).to_owned(), None, cx);
                cx.notify();
                return false;
            }
            Handoff::AskVanilla => {
                self.ws.anim.studio.warn_vanilla_hidden = Some(meta.id);
                self.ws.anim.studio.dossier_collapsed = false;
                cx.notify();
                return false;
            }
            Handoff::Send(side) => side,
        };
        self.ws.anim.studio.warn_vanilla_hidden = None;
        if let Some(clip_id) = prepare_handoff(&mut self.ws.sandbox, &meta, side, self.lang) {
            self.jump_to_hidden_clip(clip_id, cx);
            return true;
        }
        self.switch_workspace(Workspace::Sandbox);
        self.sianim_prompt.pending_sandbox_trigger = false;
        self.sandbox_refresh_all(cx);
        if meta.bank != AnimBankId::Pack {
            self.set_toast(ToastKind::Success, stext(StageText::LocoHandoffToast, self.lang), None, cx);
        } else if !archived(&meta) {
            self.sandbox_find_clip_duel(meta.id as u32, meta.label(self.lang).to_owned(), side, cx);
        }
        cx.notify();
        true
    }

    pub(crate) fn anim_archive_tag(&self, hidden: bool) -> Div {
        let tier = if hidden { AnimTier::Hidden } else { AnimTier::Standard };
        tag().font_weight(FontWeight::BOLD)
            .when(hidden, |d| d.bg(c(tok::ROLL_SOFT)).text_color(c(tok::ROLL))
                .child(icon_canvas(IconKind::IconLock, 11., tok::ROLL)))
            .child(tier.label(self.lang))
    }

    pub(crate) fn render_anim_dossier_island(
        &self, clip: Option<&AnimClipData>, window: &Window, cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(meta) = self.ws.anim.selected_meta() else { return div().into_any_element(); };
        if self.ws.anim.studio.dossier_collapsed {
            return anim_island("ml-dossier-pill", window, true).right(u(14.))
                .on_click(cx.listener(|this, _, _, cx| { this.ws.anim.studio.dossier_collapsed = false; cx.notify(); }))
                .when(archived(meta), |d| d.child(div().flex_none().size(u(8.)).rounded(u(99.)).bg(c(tok::ROLL))))
                .child(div().flex_none().font_family(FONT_MONO).font_weight(FontWeight::BOLD).child(display_clip_id(meta)))
                .child(div().min_w_0().truncate().text_color(c(tok::MUTED)).child(meta.label(self.lang).to_owned()))
                .child(icon_canvas(IconKind::IconChevronDown, 14., tok::MUTED)).into_any_element();
        }
        let header = island_header("ml-dos-min", IconKind::IconFilm, stext(StageText::DossierHeader, self.lang).to_owned())
            .on_click(cx.listener(|this, _, _, cx| { this.ws.anim.studio.dossier_collapsed = true; cx.notify(); }));
        let details = div().p(u(12.)).flex().flex_col().gap(u(8.))
            .child(self.anim_metadata(meta)).child(self.anim_pose_switches(cx))
            .child(self.anim_camera_control("ml-iso-camera", cx))
            .child(self.anim_contact_chips(meta, clip, cx))
            .when_some(patch_for(meta), |d, spec| d.child(self.anim_unlock_box(spec, cx)))
            .child(self.anim_technical_details(meta, clip));
        let actions = if self.ws.anim.studio.warn_vanilla_hidden == Some(meta.id) {
            self.anim_vanilla_warning(meta, cx).into_any_element()
        } else {
            div().flex().flex_col().gap(u(6.))
                .child(self.anim_send_button("ml-send-b", StageText::SendToSandboxB, PodVariant::Tuned, cx))
                .child(self.anim_send_button("ml-send-a", StageText::SendToSandboxA, PodVariant::Vanilla, cx))
                .into_any_element()
        };
        anim_island("ml-dos-island", window, false).right(u(14.)).child(header)
            .child(div().id(("ml-dos-scroll", (meta.bank as usize) * 100_000 + meta.id)).min_h_0().overflow_y_scroll().child(details))
            .child(div().flex_none().px(u(12.)).pb(u(12.)).child(actions)).into_any_element()
    }

    fn anim_metadata(&self, meta: &AnimClipMeta) -> Div {
        let gender = match meta.gender {
            AnimGender::Male => anim_text::text(AnimText::GenderMale, self.lang),
            AnimGender::Female => anim_text::text(AnimText::GenderFemale, self.lang),
            AnimGender::Official => self.t("裁判", "裁判", "Official", "심판", "審判"),
        };
        let schema = if meta.action_names.is_empty() { "0:NONE".to_owned() } else { meta.action_names.join(", ") };
        div().flex().flex_col().gap(u(6.))
            .child(div().flex().items_center().gap(u(7.)).child(anim_id_badge(meta))
                .child(div().flex_1().min_w_0().text_size(u(15.)).line_height(u(19.)).font_weight(FontWeight::BOLD)
                    .child(meta.label(self.lang).to_owned())))
            .child(div().flex().flex_wrap().gap(u(5.)).child(self.anim_archive_tag(archived(meta)))
                .child(tag().child(meta.category.label(self.lang))).child(tag().child(gender))
                .child(tag().child(format!("{}f · {:.2}s", meta.frames, meta.duration_sec))))
            .child(div().flex().items_center().gap(u(8.)).px(u(8.)).py(u(5.)).rounded(u(6.))
                .bg(c(tok::CODE_BG)).border_1().border_color(c(tok::LINE)).font_family(FONT_MONO).text_size(u(11.))
                .child(div().flex_1().min_w_0().truncate().child(schema))
                .child(div().flex_none().text_color(c(tok::MUTED)).child(meta.key.clone())))
    }

    pub(crate) fn anim_pose_switches(&self, cx: &mut Context<Self>) -> Div {
        let play = &self.ws.anim.play;
        let toggles = [
            ("ml-iso-mir", IconKind::IconMirror, AnimText::MirrorLbl, play.mirror),
            ("ml-iso-rt", IconKind::IconRootTrail, AnimText::RootMotionLbl, play.root_motion),
        ];
        div().flex().gap(u(6.)).children(toggles.into_iter().map(|(id, icon, key, on)| {
            let mirror = key == AnimText::MirrorLbl;
            let name = anim_text::text(key, self.lang);
            div().id(id).flex_1().min_w_0().h(u(32.)).px(u(8.)).rounded(u(8.)).border_1()
                .border_color(c(if on { tok::PRIMARY } else { tok::LINE_STRONG })).bg(c(tok::SURFACE))
                .flex().items_center().gap(u(5.)).cursor(CursorStyle::PointingHand).text_size(u(11.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if mirror { this.ws.anim.play.toggle_mirror(); } else { this.ws.anim.play.toggle_root_motion(); }
                    cx.notify();
                }))
                .child(icon_canvas(icon, 14., tok::MUTED))
                .child(div().flex_1().truncate().child(if mirror { format!("{name} (M)") } else { name.to_owned() }))
                .child(anim_switch(on, tok::PRIMARY))
        }))
    }

    fn anim_contact_chips(&self, meta: &AnimClipMeta, clip: Option<&AnimClipData>, cx: &mut Context<Self>) -> Div {
        let contacts = anim_contacts(meta, clip, self.ws.anim.play.mirror);
        let total = meta.frames;
        let heading = if contacts.is_empty() { anim_text::text(AnimText::ContactEmpty, self.lang) }
            else { stext(StageText::ContactsJumpHint, self.lang) };
        let chips = contacts.into_iter().enumerate().map(|(i, (frame, name))| {
            let hit = (self.ws.anim.play.frame - frame as f32).abs() <= 3.;
            div().id(("ml-ct", i)).px(u(7.)).h(u(24.)).rounded(u(99.)).flex().items_center().gap(u(4.))
                .bg(c(if hit { tok::GOLD_SOFT } else { tok::SURFACE })).border_1()
                .border_color(c(if hit { tok::GOLD } else { tok::LINE_STRONG })).hover(|s| s.bg(c(tok::GOLD_SOFT)))
                .text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::GOLD_INK)).cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ws.anim.play.jump_to_frame_and_pause(frame as f32, total);
                    cx.notify();
                }))
                .child(div().text_color(c(tok::GOLD)).child("◆"))
                .child(div().max_w(u(122.)).truncate().child(format!("F{frame} {name}")))
        });
        div().flex().flex_col().gap(u(5.)).text_size(u(11.)).text_color(c(tok::MUTED))
            .child(heading).child(div().flex().flex_wrap().gap(u(5.)).children(chips))
    }

    fn anim_technical_details(&self, meta: &AnimClipMeta, clip: Option<&AnimClipData>) -> Div {
        let (speed, elev, incoming) = clip.map_or((meta.ball_speed_out, meta.ball_elev_out, 0.),
            |cl| (cl.ball.out_speed, cl.ball.out_elev_deg, cl.ball.in_speed));
        let hint = meta.ppm_hint_for(self.lang).trim();
        div().flex().flex_col().gap(u(5.)).text_size(u(10.5)).line_height(u(15.)).text_color(c(tok::MUTED))
            .when(speed != 0. || incoming != 0. || elev != 0., |d| d.child(div().font_family(FONT_MONO)
                .child(format!("{} {speed:.1}m/s · {elev:.1}° · {} {incoming:.1}m/s",
                    anim_text::text(AnimText::BallOutSpeed, self.lang), anim_text::text(AnimText::BallInSpeed, self.lang)))))
            .when(!hint.is_empty(), |d| d.child(hint.to_owned()))
    }

    fn commit_anim_unlock(&mut self, cx: &mut Context<Self>) {
        self.persist_sianim_patch_config();
        self.mark_workbench_dirty();
        cx.notify();
    }

    fn anim_unlock_box(&self, spec: &HiddenPatchSpec, cx: &mut Context<Self>) -> Div {
        let id = spec.id;
        let patch = &self.ws.sianim_patch;
        let enabled = patch.is_hidden_enabled(id);
        let option = match id {
            5130 => Some(([StageText::Unlock5130ModeB, StageText::Unlock5130ModeA], patch.skills_long_mode == SkillsLongMode::ModeA)),
            4716 => Some(([StageText::Unlock4716Target6, StageText::Unlock4716Target1], patch.pass_skill_target == PassSkillTarget::Kick)),
            _ => None,
        };
        let toggle = div().id("ml-iso-unl").flex().items_center().gap(u(7.)).cursor(CursorStyle::PointingHand)
            .child(div().size(u(16.)).rounded(u(4.)).border_1().border_color(c(tok::ROLL)).flex().items_center().justify_center()
                .when(enabled, |d| d.bg(c(tok::ROLL)).text_color(c(tok::BG)).child("✓")))
            .child(anim_text::text(AnimText::UnlockableTag, self.lang))
            .child(div().flex_1().truncate().font_family(FONT_MONO).child(spec.target_action_label(patch.pass_skill_target)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ws.sianim_patch.toggle_hidden(id);
                this.commit_anim_unlock(cx);
            }));
        div().flex().flex_col().gap(u(6.)).p(u(8.)).rounded(u(8.)).border_1()
            .bg(c(tok::ROLL_SOFT)).border_color(c(if enabled { tok::ROLL } else { tok::LINE }))
            .text_size(u(11.)).text_color(c(tok::ROLL_INK)).child(toggle)
            .when_some(option, |d, (keys, second)| {
                let labels = keys.map(|key| SharedString::from(stext(key, self.lang)));
                d.child(self.render_seg_control("ml-unlock-mode", &labels, usize::from(second), 25., move |this, i, _, cx| {
                    let patch = &mut this.ws.sianim_patch;
                    if id == 5130 { patch.skills_long_mode = if i == 1 { SkillsLongMode::ModeA } else { SkillsLongMode::ModeB }; }
                    else { patch.pass_skill_target = if i == 1 { PassSkillTarget::Kick } else { PassSkillTarget::KickSkillRare }; }
                    this.commit_anim_unlock(cx);
                }, cx))
            })
    }

    fn anim_send_button(&self, id: &'static str, text: StageText, side: PodVariant, cx: &mut Context<Self>) -> Stateful<Div> {
        let primary = side == PodVariant::Tuned;
        let ink = if primary { tok::PRIMARY_INK } else { tok::INK };
        div().id(id).w_full().h(u(if primary { 34. } else { 28. })).rounded(u(8.)).flex().items_center().justify_center().gap(u(6.))
            .text_size(u(12.)).text_color(c(ink)).font_weight(FontWeight::SEMIBOLD).cursor(CursorStyle::PointingHand)
            .when(primary, |d| d.bg(c(tok::PRIMARY)).hover(|s| s.bg(c(tok::PRIMARY_HOVER))))
            .when(!primary, |d| d.bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG)).hover(|s| s.bg(c(tok::FILL))))
            .on_click(cx.listener(move |this, _, _, cx| {
                if text == StageText::WarnKeepAForCompare { this.anim_handoff(side, true, cx); }
                else { this.send_anim_clip_to_sandbox(side, cx); }
            }))
            .child(icon_canvas(if primary { IconKind::IconSliders } else { IconKind::IconChevronLeft }, 14., ink))
            .child(stext(text, self.lang))
    }

    fn anim_vanilla_warning(&self, meta: &AnimClipMeta, cx: &mut Context<Self>) -> Stateful<Div> {
        div().id("warnA").p(u(9.)).rounded(u(9.)).border_1().border_color(c(tok::ROLL)).bg(c(tok::ROLL_SOFT))
            .flex().flex_col().gap(u(6.)).text_size(u(11.5)).line_height(u(16.)).text_color(c(tok::ROLL_INK))
            .child(div().flex().items_center().justify_between().font_weight(FontWeight::BOLD)
                .child(format!("{} {}", stext(StageText::WarnVanillaTitle, self.lang), display_clip_id(meta)))
                .child(div().id("ml-warn-close").px(u(6.)).text_size(u(16.)).cursor(CursorStyle::PointingHand)
                    .on_click(cx.listener(|this, _, _, cx| { this.ws.anim.studio.warn_vanilla_hidden = None; cx.notify(); })).child("×")))
            .child(stext(StageText::WarnVanillaDesc, self.lang))
            .child(self.anim_send_button("ml-warn-b", StageText::WarnSendBRecommended, PodVariant::Tuned, cx))
            .child(self.anim_send_button("ml-warn-a", StageText::WarnKeepAForCompare, PodVariant::Vanilla, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> AnimClipMeta {
        AnimClipMeta {
            key: "pack:1213".into(), id: 1213, bank: AnimBankId::Pack, path: String::new(), name: String::new(),
            label_zh_tw: String::new(), label_zh_cn: String::new(), label_en: String::new(), label_ko: String::new(), label_ja: String::new(),
            category: AnimCategoryId::Dribbling, sub_category: String::new(), gender: AnimGender::Male, rig_gender: AnimGender::Male,
            frames: 60, start_frame: 0, end_frame: 60, duration_sec: 1., action_ids: vec![], action_names: vec![],
            tier: AnimTier::Standard, tier_label: String::new(), is_hidden: false, is_unlockable_hidden: false, is_featured: false,
            contact_frames: vec![], contact_nodes: vec![], ball_speed_out: 0., ball_elev_out: 0., ppm_hint: String::new(),
            ppm_hint_zh_cn: String::new(), ppm_hint_en: String::new(), ppm_hint_ko: String::new(), ppm_hint_ja: String::new(), search_fold: String::new(),
        }
    }

    #[test]
    fn scenario_prioritizes_actions_over_names_and_limits_trivela_to_short_passes() {
        for (id, name, action_ids, expected) in [
            (5090, "rabona_fake", vec![1, 6], "1v1_front"),
            (5113, "the_outsider", vec![4], "1v1_front"),
            (3881, "cross", vec![2], "rabona_cross"),
            (3973, "acrobatic_finish", vec![3], "overhead_shot"),
            (1779, "bicycle", vec![3], "overhead_shot"),
        ] {
            let meta = AnimClipMeta {
                id, name: name.into(), path: format!("skills/{name}"), action_ids, category: AnimCategoryId::Skills,
                gender: if id == 1779 { AnimGender::Female } else { AnimGender::Male }, ..clip()
            };
            assert_eq!(scenario_for_clip(&meta), expected, "#{id}");
        }
        let dribble = AnimClipMeta { action_ids: vec![2, 5], ..clip() };
        assert_eq!(scenario_for_clip(&dribble), "1v1_wing_cut");
        for (id, path) in [(1756, "pass/Outside"), (4106, "pass/outstep")] {
            let mut meta = AnimClipMeta {
                id, path: path.into(), action_ids: vec![1], category: AnimCategoryId::PassesControl, duration_sec: 3.2, ..clip()
            };
            assert_eq!(scenario_for_clip(&meta), "trivela_pass", "#{id}");
            meta.duration_sec = 3.21;
            assert_eq!(scenario_for_clip(&meta), "1v1_front", "#{id}");
        }
    }

    fn send_hidden_to_tuned(desk: &mut SandboxDesk) {
        let meta = AnimClipMeta { id: 5098, key: "pack:5098".into(), is_unlockable_hidden: true, ..clip() };
        let preset = desk.player.preset_id.clone();
        let profile = desk.player.profile.clone();
        let hero = desk.player.hero_target.clone();
        let Handoff::Send(side) = sandbox_destination(&meta, PodVariant::Tuned, false) else { panic!() };
        let id = prepare_handoff(desk, &meta, side, Lang::En).expect("recommended Tuned side must take the hidden route");
        let mut patch = fm27_sandbox::patch::SianimPatchConfig::default();
        desk.prepare_hidden_clip_test(id, &mut patch, Lang::En);
        assert!(patch.is_hidden_enabled(5098));
        assert_eq!(desk.deck.comparison_mode, crate::sandbox_deck_state::ComparisonMode::DualPlayerPk);
        assert_eq!(desk.player.preset_id, preset);
        assert_eq!(desk.player.profile, profile);
        assert_eq!(desk.player.hero_target, hero);
        let tuned = &desk.right_player;
        assert_eq!(tuned.preset_id, "superstar");
        let p = &tuned.profile;
        assert_eq!((p.gender, p.is_goalkeeper, p.flair), (PlayerGender::Male, false, 20));
    }

    #[test]
    fn tuned_handoff_preserves_shared_keeper() {
        let mut desk = SandboxDesk::default();
        desk.player.apply_preset("gk_sweeper", Lang::En);
        send_hidden_to_tuned(&mut desk);
        assert!(desk.player.profile.is_goalkeeper);
        assert_eq!(desk.player.preset_id, "gk_sweeper");
    }

    #[test]
    fn tuned_handoff_preserves_female_hero_and_saved_average_preset() {
        let mut desk = SandboxDesk::default();
        let cfg = fm27_tuner_core::HeroConfig::parse_strict("hero_mode on\nhero_player 77 steady\n").unwrap();
        desk.player.apply_preset("avg", Lang::En);
        desk.player.profile.gender = PlayerGender::Female;
        desk.player.bind_hero(Some(&cfg), Some(77));
        send_hidden_to_tuned(&mut desk);
        assert_eq!(desk.player.hero_target.selected_uid, Some(77));
        desk.player.bind_hero(None, None);
        assert_eq!(desk.player.preset_id, "avg");
        assert_eq!(desk.player.profile.gender, PlayerGender::Female);
    }

    #[test]
    fn tuned_handoff_splits_high_flair_female_outfielder_on_gender_alone() {
        let mut desk = SandboxDesk::default();
        desk.player.set_gender(PlayerGender::Female);
        send_hidden_to_tuned(&mut desk);
    }

    #[test]
    fn tuned_handoff_upgrades_independent_keeper_without_touching_vanilla() {
        let mut desk = SandboxDesk::default();
        desk.set_comparison_mode(crate::sandbox_deck_state::ComparisonMode::DualPlayerPk, Lang::En);
        desk.right_player.apply_preset("gk_sweeper", Lang::En);
        send_hidden_to_tuned(&mut desk);
    }

    #[test]
    fn ordinary_handoff_syncs_both_keeper_directions_and_clears_only_changed_presets() {
        let mut player = SandboxPlayerState::default();
        let mut meta = clip();
        align_ordinary_player(&mut player, &meta);
        assert_eq!(player.preset_id, "superstar");
        meta.category = AnimCategoryId::Goalkeeper;
        align_ordinary_player(&mut player, &meta);
        assert!(player.profile.is_goalkeeper && player.preset_id.is_empty());
        player.preset_id = "keeper".into();
        meta.category = AnimCategoryId::Defending;
        align_ordinary_player(&mut player, &meta);
        assert!(!player.profile.is_goalkeeper && player.preset_id.is_empty());
        player.preset_id = "avg".into();
        meta.gender = AnimGender::Female;
        align_ordinary_player(&mut player, &meta);
        assert_eq!(player.profile.gender, PlayerGender::Female);
        assert!(player.preset_id.is_empty());
    }

    #[test]
    fn gk_locomotion_sets_and_preserves_keeper() {
        let mut player = SandboxPlayerState::default();
        let mut meta = clip();
        meta.category = AnimCategoryId::Locomotion;
        meta.sub_category = "gk_locomotion".into();
        align_ordinary_player(&mut player, &meta);
        assert!(player.profile.is_goalkeeper && player.preset_id.is_empty());
        player.preset_id = "keeper".into();
        align_ordinary_player(&mut player, &meta);
        assert_eq!(player.preset_id, "keeper");
    }

    #[test]
    fn clip_badges_keep_pack_ids_and_number_locomotion_from_one() {
        let mut meta = clip();
        assert_eq!(display_clip_id(&meta), "#1213");
        meta.id = 0;
        for bank in [AnimBankId::LocoMale, AnimBankId::LocoFemale, AnimBankId::LocoOfficial] {
            meta.bank = bank;
            assert_eq!(display_clip_id(&meta), "L#1");
        }
    }

    #[test]
    fn banner_uses_dossier_id_once_and_warns_only_for_archived_vanilla() {
        let mut meta = clip();
        meta.bank = AnimBankId::LocoMale;
        meta.id = 7;
        meta.label_en = "Sprint · Outfield #8 (6.0 m/s)".into();
        assert_eq!(handoff_banner(&meta, PodVariant::Vanilla, Lang::En),
            ("L#8".into(), "Sprint · Outfield (6.0 m/s)".into(), PodVariant::Vanilla));
        meta.bank = AnimBankId::Pack;
        meta.id = 5098;
        meta.is_unlockable_hidden = true;
        meta.label_en = "Hidden move".into();
        assert_eq!(handoff_banner(&meta, PodVariant::Tuned, Lang::En),
            ("#5098".into(), "Hidden move".into(), PodVariant::Tuned));
        let (id, name, side) = handoff_banner(&meta, PodVariant::Vanilla, Lang::En);
        assert_eq!((id.as_str(), side), ("#5098", PodVariant::Vanilla));
        assert!(name.ends_with("(0:NONE) · Hidden move"));
    }

    #[test]
    fn hidden_vanilla_requires_explicit_confirmation_and_pack_spec() {
        let mut meta = clip();
        meta.id = 5098;
        meta.is_unlockable_hidden = true;
        assert_eq!(sandbox_destination(&meta, PodVariant::Vanilla, false), Handoff::AskVanilla);
        assert_eq!(sandbox_destination(&meta, PodVariant::Vanilla, true), Handoff::Send(PodVariant::Vanilla));
        assert_eq!(sandbox_destination(&meta, PodVariant::Tuned, false), Handoff::Send(PodVariant::Tuned));
        meta.bank = AnimBankId::LocoMale;
        assert_eq!(sandbox_destination(&meta, PodVariant::Vanilla, true), Handoff::PreviewOnly);
    }

    #[test]
    fn live_catalog_distinguishes_preview_only_unlockable_and_ordinary_handoffs() {
        let Some(dir) = std::env::var_os("FM27_SIANIM_DIR") else { return };
        let catalog = fm27_sandbox::sianim::AnimCatalog::load_from_sianim_dir(std::path::Path::new(&dir));
        let archived = catalog.clips().iter().find(|m| m.is_hidden && !m.is_unlockable_hidden).unwrap();
        for side in [PodVariant::Vanilla, PodVariant::Tuned] {
            assert_eq!(sandbox_destination(archived, side, false), Handoff::PreviewOnly);
            assert_eq!(sandbox_destination(catalog.clip_meta("pack:5098").unwrap(), side, true), Handoff::Send(side));
            assert_eq!(sandbox_destination(catalog.clip_meta("pack:1213").unwrap(), side, false), Handoff::Send(side));
        }
    }
}

use crate::app::{ActiveDrag, TunerApp};
use crate::hero_text::{HeroText, pack_name, rare_boost_name, text};
use crate::hero_tune::{TuneField, TuneRow, TuneSource, TuneValue};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_hero_drawer::{bounds, mini, pill, seg_btn, seg_rail, switch};
use crate::ui_kit::{StepView, TraitTone, trait_tag};
use crate::ui_tip::text_tip;
use crate::ws::Workspace;
use fm27_tuner_core::vocab::{self, ClutchTrigger, PlayerTrait};
use fm27_tuner_core::{HeroArchetype, HeroSaltLockMode, Lang};
use gpui::{AnyElement, App, ClickEvent, Context, Div, IntoElement, SharedString, Window, div, prelude::*};
use std::time::Duration;

const ARCHETYPES: [HeroArchetype; 4] =
    [HeroArchetype::Default, HeroArchetype::Samba, HeroArchetype::Street, HeroArchetype::Acrobat];
const SALTS: [HeroSaltLockMode; 2] = [HeroSaltLockMode::Off, HeroSaltLockMode::OnBallMod3];

struct StepState {
    changed: bool,
    error: bool,
    enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeroStep {
    uid: u32,
    field: TuneField,
    upper: bool,
    up: bool,
}

fn stepped(value: TuneValue, step: HeroStep) -> Option<TuneValue> {
    let (lo, hi) = bounds(step.field)?;
    let next = |v: i32, lo: i32, hi: i32| match step.up {
        true => (v < hi).then_some(v + 1),
        false => (v > lo).then_some(v - 1),
    };
    match value {
        TuneValue::RawFlair(v) => next(v, lo, hi).map(TuneValue::RawFlair),
        TuneValue::Drib(v) => next(v, lo, hi).map(TuneValue::Drib),
        TuneValue::Ft(v) => next(v, lo, hi).map(TuneValue::Ft),
        TuneValue::Rare(v) => next(v, lo, hi).map(TuneValue::Rare),
        TuneValue::Flair(a, b) if step.upper => next(b, a, hi).map(|v| TuneValue::Flair(a, v)),
        TuneValue::Flair(a, b) => next(a, lo, b).map(|v| TuneValue::Flair(v, b)),
        _ => None,
    }
}

fn key(field: TuneField, part: impl std::fmt::Debug) -> SharedString {
    SharedString::from(format!("tune-{field:?}-{part:?}"))
}

fn on_set(value: Option<TuneValue>, field: TuneField, cx: &Context<TunerApp>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _, _, cx| {
        match value {
            Some(value) => this.ws.hero.set_tune(value),
            None => this.ws.hero.reset_tune(field),
        }
        cx.notify();
    })
}

fn value_text(value: TuneValue, lang: Lang) -> String {
    match value {
        TuneValue::RawFlair(v) | TuneValue::Drib(v) | TuneValue::Ft(v) => v.to_string(),
        TuneValue::Flair(lo, hi) => format!("{lo}–{hi}"),
        TuneValue::Rare(v) => format!("{v}%"),
        TuneValue::Salt(mode) => rare_boost_name(mode, lang).to_owned(),
        TuneValue::Archetype(style) => pack_name(style, lang).to_owned(),
        TuneValue::Carry(_) | TuneValue::AllowGk(_) | TuneValue::Zone(_) | TuneValue::Ppm(_) => String::new(),
    }
}

fn trait_tone(t: PlayerTrait) -> (u32, u32, u32) {
    match t {
        PlayerTrait::RunsWithBallOften => (tok::BOOST_SOFT, tok::BOOST, tok::BOOST_INK),
        _ => (tok::ROLL_SOFT, tok::ROLL, tok::ROLL_INK),
    }
}

fn inherited_tags(value: TuneValue, lang: Lang) -> Option<Div> {
    let tags: Vec<Div> = match value {
        TuneValue::Zone(mask) => ClutchTrigger::ALL
            .into_iter()
            .filter(|t| mask & t.bit() != 0)
            .map(|t| trait_tag(vocab::clutch_trigger_name(t, lang).to_owned(), TraitTone::Conditional))
            .collect(),
        TuneValue::Ppm(mask) => PlayerTrait::ALL
            .into_iter()
            .filter(|t| mask & t.bit() != 0)
            .map(|t| trait_tag(vocab::player_trait_name(t, lang).to_owned(), TraitTone::Inherited))
            .collect(),
        _ => return None,
    };
    let tags = match tags.is_empty() {
        true => vec![trait_tag(rare_boost_name(HeroSaltLockMode::Off, lang).to_owned(), TraitTone::Inherited)],
        false => tags,
    };
    Some(div().min_w_0().flex().flex_wrap().gap(u(3.)).children(tags))
}

impl TunerApp {
    pub(crate) fn tune_control(&self, field: TuneField, row: &TuneRow, enabled: bool, error: bool, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        match row.value {
            TuneValue::Archetype(current) => seg_rail()
                .children(ARCHETYPES.map(|style| {
                    let on = current == style;
                    seg_btn(key(field, style), pack_name(style, lang), on, enabled)
                        .when(enabled && !on, |d| d.on_click(on_set(Some(TuneValue::Archetype(style)), field, cx)))
                }))
                .into_any_element(),
            TuneValue::Carry(on) | TuneValue::AllowGk(on) => {
                let next = if field == TuneField::Carry { TuneValue::Carry(!on) } else { TuneValue::AllowGk(!on) };
                switch(key(field, "switch"), on, enabled)
                    .when(enabled, |d| d.on_click(on_set(Some(next), field, cx)))
                    .into_any_element()
            }
            _ if row.source != TuneSource::Custom => self.tune_inherited(field, row, enabled, cx),
            value => div()
                .w_full()
                .flex()
                .items_start()
                .gap(u(6.))
                .child(self.tune_custom(field, value, StepState { changed: row.changed, error, enabled }, cx))
                .child(
                    mini(key(field, "reset"), "↺", enabled)
                        .w(u(22.))
                        .px_0()
                        .tooltip(text_tip(text(HeroText::BackToPreset, lang).to_owned(), lang.font(), self.last_scale_out.effective_scale))
                        .when(enabled, |d| d.on_click(on_set(None, field, cx))),
                )
                .into_any_element(),
        }
    }

    fn tune_inherited(&self, field: TuneField, row: &TuneRow, enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let shown = inherited_tags(row.value, lang).map(|tags| tags.when(field == TuneField::Ppm, |d| d.flex_1())).unwrap_or_else(|| {
            div()
                .font_family(FONT_MONO)
                .text_size(u(11.5))
                .text_color(c(if row.changed { tok::BOOST_INK } else { tok::SUBTLE }))
                .child(value_text(row.value, lang))
        });
        div()
            .when(field == TuneField::Ppm, |d| d.w_full())
            .flex()
            .items_center()
            .gap(u(6.))
            .child(shown)
            .child(
                div()
                    .flex_none()
                    .text_size(u(10.5))
                    .text_color(c(tok::SUBTLE))
                    .whitespace_nowrap()
                    .child(row.source.label(lang)),
            )
            .child(
                mini(key(field, "tune"), text(HeroText::Tune, lang), enabled)
                    .when(enabled, |d| d.on_click(on_set(Some(row.value), field, cx))),
            )
            .into_any_element()
    }

    fn tune_custom(&self, field: TuneField, value: TuneValue, state: StepState, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let enabled = state.enabled;
        match value {
            TuneValue::RawFlair(v) | TuneValue::Drib(v) | TuneValue::Ft(v) | TuneValue::Rare(v) => {
                self.tune_step(value, field, false, v, &state, cx)
            }
            TuneValue::Flair(lo, hi) => div()
                .flex()
                .items_center()
                .gap(u(4.))
                .child(self.tune_step(value, field, false, lo, &state, cx))
                .child(div().font_family(FONT_MONO).text_size(u(11.5)).text_color(c(tok::SUBTLE)).child(".."))
                .child(self.tune_step(value, field, true, hi, &state, cx))
                .into_any_element(),
            TuneValue::Salt(current) => seg_rail()
                .children(SALTS.map(|mode| {
                    let on = current == mode;
                    seg_btn(key(field, mode), rare_boost_name(mode, lang), on, enabled)
                        .when(enabled && !on, |d| d.on_click(on_set(Some(TuneValue::Salt(mode)), field, cx)))
                }))
                .into_any_element(),
            TuneValue::Zone(mask) => div()
                .flex()
                .gap(u(3.))
                .children(ClutchTrigger::ALL.map(|t| {
                    let on = mask & t.bit() != 0;
                    pill(key(field, t), vocab::clutch_trigger_name(t, lang), on.then_some((tok::BOOST_SOFT, tok::BOOST, tok::BOOST_INK)), enabled)
                        .when(enabled, |d| d.on_click(on_set(Some(TuneValue::Zone(mask ^ t.bit())), field, cx)))
                }))
                .into_any_element(),
            TuneValue::Ppm(mask) => div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(u(3.))
                .children(PlayerTrait::ALL.chunks(2).map(|pair| {
                    div().flex().gap(u(3.)).children(pair.iter().map(|&t| {
                        let on = mask & t.bit() != 0;
                        pill(key(field, t), vocab::player_trait_name(t, lang), on.then(|| trait_tone(t)), enabled)
                            .flex_1()
                            .when(enabled, |d| d.on_click(on_set(Some(TuneValue::Ppm(mask ^ t.bit())), field, cx)))
                    }))
                }))
                .into_any_element(),
            TuneValue::Archetype(_) | TuneValue::Carry(_) | TuneValue::AllowGk(_) => div().into_any_element(),
        }
    }

    fn tune_step(
        &self,
        value: TuneValue,
        field: TuneField,
        upper: bool,
        shown: i32,
        state: &StepState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let uid = self.ws.hero.tune().map_or(0, |t| t.uid());
        let step = move |up| HeroStep { uid, field, upper, up };
        let view = StepView {
            id: key(field, upper),
            text: shown.to_string(),
            placeholder: false,
            editing: false,
            typable: false,
            selected: false,
            changed: state.changed,
            error: state.error,
            can_down: state.enabled && stepped(value, step(false)).is_some(),
            can_up: state.enabled && stepped(value, step(true)).is_some(),
        };
        self.render_step_field(
            view,
            move |this, _, window, cx| this.start_hero_hold(step(false), window, cx),
            move |this, _, window, cx| this.start_hero_hold(step(true), window, cx),
            |_, _, _, _| {},
            cx,
        )
    }

    fn step_hero(&mut self, step: HeroStep) -> bool {
        let desk = &self.ws.hero;
        let live = self.ws.active == Workspace::Hero && !desk.blocked() && desk.tune().is_some_and(|t| t.uid() == step.uid);
        let next = desk
            .tune_view()
            .filter(|_| live)
            .map(|view| view.row(step.field))
            .filter(|row| row.source == TuneSource::Custom)
            .and_then(|row| stepped(row.value, step));
        next.map(|value| self.ws.hero.set_tune(value)).is_some()
    }

    fn start_hero_hold(&mut self, step: HeroStep, window: &Window, cx: &mut Context<Self>) {
        self.cancel_star_hold();
        if self.step_hero(step) {
            self.active_drag = Some(ActiveDrag::HeroHold(step));
            let generation = self.ws.hold_gen;
            cx.spawn_in(window, async move |this, cx| {
                let mut wait = Duration::from_millis(400);
                loop {
                    cx.background_executor().timer(wait).await;
                    wait = Duration::from_millis(60);
                    if !this.update_in(cx, |app, window, cx| app.repeat_hero_hold(generation, window, cx)).unwrap_or(false) {
                        break;
                    }
                }
            })
            .detach();
        }
        cx.notify();
    }

    fn repeat_hero_hold(&mut self, generation: u64, window: &Window, cx: &mut Context<Self>) -> bool {
        let held = match self.active_drag {
            Some(ActiveDrag::HeroHold(step)) if self.ws.hold_gen == generation && window.is_window_active() => self.step_hero(step),
            _ => false,
        };
        if !held && self.ws.hold_gen == generation {
            self.cancel_star_hold();
        }
        cx.notify();
        held
    }
}

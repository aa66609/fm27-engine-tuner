#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim_desk;
mod anim_text;
mod app;
mod compare_desk;
mod copy_app;
mod curve_canvas;
mod deploy_commit;
#[cfg(test)]
mod deploy_recovery_tests;
mod deploy_text;
mod engine;
mod engine_i18n;
mod export_gate;
mod hero_bundle;
mod hero_desk;
mod hero_feedback;
mod hero_file_view;
mod hero_io;
mod hero_roster;
mod hero_text;
mod hero_tune;
mod hero_tune_desk;
mod i18n;
mod levers_file;
mod model;
mod packager;
mod pe_exports;
mod preview_samples;
mod preview_vm;
mod profiles;
mod sandbox_deck_state;
mod sandbox_desk;
mod sandbox_text;
mod sandbox_worker;
mod settings;
mod sianim_prompt_text;
mod stage25d;
mod stage3d_host;
mod stage_text;
mod star_desk;
mod star_text;
mod star_text_fields;
mod status_text;
mod toast;
mod tokens;
mod ui_anim_dossier;
mod ui_anim_dossier_island;
mod ui_anim_filmstrip;
mod ui_anim_rail;
mod ui_anim_stage;
mod ui_anim_studio;
mod ui_anim_studio_dock;
mod ui_anim_theater;
mod ui_compare;
mod ui_compare_result;
mod ui_deploy_heroes;
mod ui_deploy_sianim;
mod ui_dossier;
mod ui_free_top_bar;
mod ui_hero;
mod ui_hero_dialogs;
mod ui_hero_drawer;
mod ui_hero_menu;
mod ui_hero_rows;
mod ui_hero_states;
mod ui_hero_toasts;
mod ui_hero_tune_ctl;
mod ui_kit;
mod ui_modals;
mod ui_radar_pad;
mod ui_sandbox_banner;
mod ui_sandbox_deck;
mod ui_sandbox_deck_bar;
mod ui_sandbox_diff;
mod ui_sandbox_dossier;
mod ui_sandbox_drawers;
mod ui_sandbox_gates;
mod ui_sandbox_popovers;
mod ui_sandbox_radar_chart;
mod ui_sandbox_rail;
mod ui_sandbox_stage;
mod ui_sandbox_theater;
mod ui_sandbox_theater_hud;
mod ui_scale;
mod ui_sianim_prompt;
mod ui_star;
mod ui_star_guide;
mod ui_star_table;
mod ui_tip;
mod ui_top_nav;
mod ui_ws_switch;
mod ws;
mod zip_atomic;

use app::TunerApp;
use gpui::{
    App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};

fn main() {
    let (app_settings, startup_lang) = settings::resolve_startup_lang();
    let initial_title = settings::window_title_for_lang(startup_lang);

    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1200.0), px(740.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some(initial_title.into()),
                    ..Default::default()
                }),
                focus: true,
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| TunerApp::new(app_settings, startup_lang, window, cx)),
        )
        .expect("Failed to open main window");

        cx.on_window_closed(|cx| {
            cx.quit();
        })
        .detach();

        cx.activate(true);
    });
}

#[cfg(test)]
mod bundle_tests;

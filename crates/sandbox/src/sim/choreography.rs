//! Dual-Pod 2.5D Choreography Planner (`Approach -> Action -> Post-Recovery`)
//! assembling synchronized [`DuelPayload`] actors and ball trajectories.

use std::collections::BTreeSet;

pub use super::choreography_pools::{ChoreographyPools, ClipKinematics, ClipRef, LocoClipEntry};
pub use super::choreography_types::{
    ActorSegment, ActorSlot, BallFlightPhase, BallTrajectoryPlan, DispossessionKind,
    DualPodChoreography, DuelActorPlan, DuelMode, DuelPayload, DuelPod, PayloadMeta,
    PodBuildInput, PodVariant, build_ball_trajectory_plan,
};
pub use super::pod_layout::{DefenderApproachPlan, PodLayout, compute_pod_layout};

use super::choreography_defenders::{DefSegCtx, build_defender_segments};
use super::duel::{
    DecisionBranch, DecisionTrace, DivergenceGateChain, FoulKind, TrialEvalResult,
};
use super::pcg32::{Pcg32, pick_lang, round_dec, wrap_angle_deg};
use super::player_eval::PlayerGender;
use super::presets::scenario_presets;

pub(crate) fn has_offstage_action1_clip(pools: &ChoreographyPools, res: &TrialEvalResult) -> bool {
    res.final_action_id == 1 && !res.is_hidden_clip && !res.chosen_clip_key.is_empty()
        && pools.is_offstage_contact(&res.chosen_clip_key, res.chosen_contact_frame)
}

pub(crate) fn apply_attacker_clip(
    eval: &mut TrialEvalResult,
    picked: ClipRef,
    sync_telemetry: bool,
) {
    if !eval.chosen_clip_key.is_empty() {
        eval.matched_clip_id = Some(picked.id);
        if sync_telemetry {
            eval.telemetry.matched_clip_id = Some(picked.id);
            eval.telemetry.chosen_mirror = false;
        }
    }
    eval.chosen_clip_key = picked.key;
    eval.chosen_clip_duration = picked.duration_sec;
    eval.chosen_contact_frame = picked.contact_frame;
    eval.chosen_mirror = false;
}

/// Builds one side's choreography pod (`Vanilla` or `Tuned`) using `visual_rng`.
pub fn build_pod_choreography(
    pools: &ChoreographyPools,
    inp: &PodBuildInput<'_>,
    eval: &mut TrialEvalResult,
    visual_rng: &mut Pcg32,
) -> DuelPod {
    build_pod_choreography_with_sync(pools, inp, eval, visual_rng, true)
}

pub(crate) fn build_pod_choreography_with_sync(
    pools: &ChoreographyPools,
    inp: &PodBuildInput<'_>,
    eval: &mut TrialEvalResult,
    visual_rng: &mut Pcg32,
    sync_telemetry: bool,
) -> DuelPod {
    let gender = inp.player_state.gender;
    if eval.chosen_clip_key.is_empty() || has_offstage_action1_clip(pools, eval) {
        let picked = pools.pick_attacker_clip(eval.chosen_branch, eval.dispossessing_foul, gender, visual_rng);
        eval.chosen_clip_label = picked.labels.get(inp.lang).to_string();
        apply_attacker_clip(eval, picked, sync_telemetry);
    }

    let contact_off = f64::from(eval.chosen_contact_frame.max(1)) / 60.0;
    let duel_sec = round_dec(eval.chosen_clip_duration.max(contact_off + 0.65).clamp(1.8, 8.5), 2);
    let eff_app = inp.pod_layout.eff_approach;
    let total_sec = round_dec(eff_app + duel_sec, 2);
    let contact_sec = round_dec(eff_app + contact_off, 2);

    let mut att_segs = Vec::new();
    if inp.pod_layout.has_approach {
        let spd = inp.pod_layout.att_seg0_spd;
        let loco = pools.pick_loco(gender, spd, false);
        att_segs.push(ActorSegment {
            clip_key: loco.key, start_sec: 0.0, duration_sec: eff_app, mirror: false, root_motion: false,
            start_pos: [0.0, round_dec(inp.pod_layout.att_start_z, 3)], start_yaw_deg: 0.0,
            velocity_xz: Some([0.0, round_dec(spd, 3)]), hide_ball: false, role_tag: "approach".into(),
            playback_rate: round_dec((spd / loco.speed.max(0.4)).clamp(0.65, 1.35), 3),
            clip_speed_mps: Some(round_dec(loco.speed, 3)), align_yaw: true, dynamic_track_attacker: false,
            stop_radius_m: None, loop_crossfade_sec: Some(0.1),
        });
    }
    att_segs.push(ActorSegment {
        clip_key: eval.chosen_clip_key.clone(), start_sec: eff_app, duration_sec: duel_sec,
        mirror: eval.chosen_mirror, root_motion: true, start_pos: [0.0, 0.0], start_yaw_deg: 0.0,
        velocity_xz: None, hide_ball: false, role_tag: format!("{:?}", eval.chosen_branch),
        playback_rate: 1.0, clip_speed_mps: None, align_yaw: true, dynamic_track_attacker: false,
        stop_radius_m: None, loop_crossfade_sec: None,
    });

    let mut actors = vec![DuelActorPlan {
        slot: ActorSlot::Attacker, label: inp.profile.name.clone(),
        badge: eval.chosen_branch.short_label(inp.lang).into(), segments: att_segs,
    }];

    let is_disp = eval.chosen_branch == DecisionBranch::Dispossessed;
    let disp_kind = is_disp.then(|| match eval.dispossessing_foul {
        Some(FoulKind::ShirtPull | FoulKind::Push) => DispossessionKind::FoulLoose,
        _ => DispossessionKind::Steal,
    });
    let slots = [ActorSlot::Def1, ActorSlot::Def2, ActorSlot::Def3];
    let att_kin = pools.kinematics_for(&eval.chosen_clip_key, eval.chosen_mirror);
    let (mut tackler_slot, mut tackle_contact_sec) = (None, None);

    for (i, plan) in inp.pod_layout.def_plans.iter().enumerate() {
        let def = &inp.defenders[i];
        if let Some(def_out) = eval.defender_outcomes.get_mut(i) {
            let (clip_k, is_5253) = pools.pick_defender_clip(def_out.outcome, def_out.foul_kind, gender, plan.spd, inp.allow_hidden_5253, visual_rng);
            def_out.clip_key = clip_k;
            if is_5253 {
                def_out.outcome_label = pick_lang(inp.lang, "隱藏剪刀雙腳飛鏟 (#5253)", "隐藏剪刀双脚飞铲 (#5253)", "Hidden Scissor Lunge (#5253)", "숨김 양발 시저스 태클 (#5253)", "隠しシザースタックル (#5253)").into();
            }
            let is_disper = eval.dispossessing_def_id.as_deref() == Some(def.slot.id.as_str());
            let dctx = DefSegCtx { plan, def, def_out, att_kin, eff_approach: eff_app, duel_sec, contact_offset: contact_off, gender, is_dispossesser: is_disper, disp_kind };
            let (segs, hit_world_sec) = build_defender_segments(pools, &dctx);
            if is_disper {
                tackler_slot = Some(slots[i]);
                tackle_contact_sec = Some(hit_world_sec);
            }
            actors.push(DuelActorPlan { slot: slots[i], label: def.slot.label.clone(), badge: def_out.outcome_label.clone(), segments: segs });
        }
    }

    let pod_contact_sec = if is_disp { tackle_contact_sec.unwrap_or(contact_sec) } else { contact_sec };
    let ball_plan = build_ball_trajectory_plan(inp.scenario, inp.pod_layout, eval, pod_contact_sec, total_sec, tackler_slot, disp_kind);
    eval.telemetry.defender_outcomes.clone_from(&eval.defender_outcomes);
    let trace = DecisionTrace {
        seed: inp.seed, phase: if inp.pod_layout.has_approach { "approach_to_duel".into() } else { "duel".into() },
        star_gate_applied: inp.player_state.star_gate_applied, matched_tier: inp.player_state.matched_tier_tag().into(),
        effective_plan: inp.player_state.effective_plan, eff_flair: inp.player_state.eff_flair,
        eff_drib: inp.player_state.eff_drib, eff_tech: inp.player_state.eff_tech,
        cone_opponents: inp.pressure.cone_opps_10m, rear_chasers: inp.pressure.rear_chasers,
        chosen_branch: eval.chosen_branch, requested_action_id: eval.requested_action_id,
        final_action_id: eval.final_action_id, demoted: eval.demoted, demotion_path: eval.demotion_path.clone(),
        best_cost: eval.best_cost, cost_threshold: eval.cost_threshold, is_hidden_clip: eval.is_hidden_clip,
        chosen_clip_key: eval.chosen_clip_key.clone(), chosen_clip_label: eval.chosen_clip_label.clone(),
        chosen_mirror: eval.chosen_mirror, rva_tag: eval.rva_tag.clone(),
        is_sandbox_supplement: eval.is_sandbox_supplement, top_candidates: eval.top_candidates.clone(),
        feature_breakdown: eval.feature_breakdown.clone(), defender_outcomes: eval.defender_outcomes.clone(),
    };
    let title = match inp.variant {
        PodVariant::Vanilla => pick_lang(inp.lang, "原版 Vanilla", "原版 Vanilla", "Vanilla FM27", "기본 FM27", "標準 FM27").into(),
        PodVariant::Tuned => pick_lang(inp.lang, "調參後 Tuned", "调参后 Tuned", "Tuned Config", "튜닝 적용", "調整後").into(),
    };
    let subtitle = format!("{}{} · {}", eval.chosen_branch.short_label(inp.lang), if eval.is_hidden_clip { " ★" } else { "" }, eval.chosen_clip_label);
    DuelPod {
        variant: inp.variant, title, subtitle, total_sec, contact_sec: pod_contact_sec, trace, actors,
        telemetry: eval.telemetry.clone(),
        use_aerial_cross_in: ball_plan.use_aerial_cross_in, ball_plan, is_dispossessed: is_disp,
        dispossession_kind: disp_kind, tackler_slot: is_disp.then(|| tackler_slot.unwrap_or(ActorSlot::Def1)),
        tackle_contact_sec: is_disp.then(|| tackle_contact_sec.unwrap_or(pod_contact_sec)),
    }
}

/// Appends calm `post_recovery` Segment 2 so neither pod freezes into a wax statue.
pub fn append_post_recovery_segments(pools: &ChoreographyPools, pod: &mut DuelPod, total_sec: f64, gender: PlayerGender) {
    let released = pod.is_dispossessed || pod.trace.chosen_branch.releases_ball();
    for actor in &mut pod.actors {
        let Some(last) = actor.segments.last_mut() else { continue; };
        if last.clip_key.starts_with("loco_") {
            last.duration_sec = round_dec((total_sec - last.start_sec).max(0.05), 3);
            continue;
        }
        let kin = pools.kinematics_for(&last.clip_key, last.mirror);
        let nat_dur = kin.map(|k| k.duration_sec).unwrap_or(last.duration_sec) / last.playback_rate.clamp(0.55, 1.45);
        let seg1_end = round_dec(last.start_sec + nat_dur, 3);
        let gap = round_dec(total_sec - seg1_end, 3);
        if gap > 0.15 {
            last.duration_sec = round_dec(nat_dur, 3);
            let sy = last.start_yaw_deg.to_radians();
            let el = kin.map(|k| k.end_local_xz).unwrap_or([0.0, 0.0]);
            let end_x = last.start_pos[0] + el[0] * sy.cos() + el[1] * sy.sin();
            let end_z = last.start_pos[1] - el[0] * sy.sin() + el[1] * sy.cos();
            let end_yaw = round_dec(wrap_angle_deg(last.start_yaw_deg + kin.map(|k| k.end_yaw_delta_deg).unwrap_or(0.0)), 1);
            let end_spd = kin.map(|k| k.end_speed).unwrap_or(0.0);
            let downed = matches!(last.role_tag.as_str(), "Dispossessed" | "BeatenSlip" | "TackleSliding" | "TackleLunge" | "Overhead");
            let mut rec_spd = if downed { if end_spd >= 1.1 { (end_spd * 0.38).clamp(0.65, 1.15) } else { 0.0 } }
                else if end_spd >= 0.65 { (end_spd * 0.55).clamp(0.85, 2.15) } else { 0.0 };
            let rec = pools.pick_loco(gender, rec_spd, true);
            let use_idle = rec_spd < 0.25 || rec.speed < 0.35;
            if use_idle { rec_spd = 0.0; }
            let er = end_yaw.to_radians();
            actor.segments.push(ActorSegment {
                clip_key: rec.key, start_sec: seg1_end, duration_sec: gap, mirror: false, root_motion: false,
                start_pos: [round_dec(end_x, 3), round_dec(end_z, 3)], start_yaw_deg: end_yaw,
                velocity_xz: Some(if use_idle { [0.0, 0.0] } else { [round_dec(er.sin() * rec_spd, 3), round_dec(er.cos() * rec_spd, 3)] }),
                hide_ball: if actor.slot == ActorSlot::Attacker { released } else { true },
                role_tag: "post_recovery".into(),
                playback_rate: if use_idle { 1.0 } else { round_dec((rec_spd / rec.speed.max(0.4)).clamp(0.65, 1.35), 3) },
                clip_speed_mps: Some(round_dec(rec.speed, 3)), align_yaw: true, dynamic_track_attacker: false,
                stop_radius_m: None, loop_crossfade_sec: Some(0.1),
            });
        } else {
            last.duration_sec = round_dec((total_sec - last.start_sec).max(0.05), 3);
        }
    }
    pod.total_sec = total_sec;
    pod.ball_plan.release_end_sec = total_sec;
}

/// Returns `true` when paired `(Vanilla, Tuned)` choreography pods visibly diverge.
pub fn is_pod_pair_divergent(vanilla: &DuelPod, tuned: &DuelPod) -> bool {
    is_pod_pair_divergent_for_genders(vanilla, tuned, true, false)
}

fn is_pod_pair_divergent_for_genders(
    vanilla: &DuelPod,
    tuned: &DuelPod,
    same_gender: bool,
    gate_chain_divergent: bool,
) -> bool {
    let (vt, tt) = (&vanilla.trace, &tuned.trace);
    if vt.chosen_branch != tt.chosen_branch
        || (same_gender && vt.chosen_mirror != tt.chosen_mirror)
        || vt.demoted != tt.demoted
        || vt.is_hidden_clip != tt.is_hidden_clip
        || vanilla.tackler_slot != tuned.tackler_slot
        || vanilla.dispossession_kind != tuned.dispossession_kind
        || (same_gender && vt.chosen_clip_key != tt.chosen_clip_key)
        || (!same_gender && gate_chain_divergent)
    {
        return true;
    }
    super::duel_defenders::defender_outcomes_diverge(&vt.defender_outcomes, &tt.defender_outcomes, same_gender)
}

/// Assembles a synchronized [`DuelPayload`] from paired `(Vanilla, Tuned)` pods and 5-gate chain.
pub fn assemble_duel_payload(
    pools: &ChoreographyPools,
    vanilla: DuelPod,
    tuned: DuelPod,
    gate_chain: DivergenceGateChain,
    meta: &PayloadMeta<'_>,
) -> DuelPayload {
    assemble_duel_payload_with_genders(pools, vanilla, tuned, gate_chain, meta, meta.gender)
}

/// Assembles a synchronized [`DuelPayload`] supporting independent Vanilla and Tuned player genders.
pub fn assemble_duel_payload_with_genders(
    pools: &ChoreographyPools,
    mut vanilla: DuelPod,
    mut tuned: DuelPod,
    gate_chain: DivergenceGateChain,
    meta: &PayloadMeta<'_>,
    tuned_gender: PlayerGender,
) -> DuelPayload {
    let total_sec = vanilla.total_sec.max(tuned.total_sec);
    append_post_recovery_segments(pools, &mut vanilla, total_sec, meta.gender);
    append_post_recovery_segments(pools, &mut tuned, total_sec, tuned_gender);

    let mut keys = BTreeSet::new();
    for pod in [&vanilla, &tuned] {
        for a in &pod.actors {
            for s in &a.segments {
                if !s.clip_key.is_empty() { keys.insert(s.clip_key.clone()); }
            }
        }
    }
    let same_gender = meta.gender == tuned_gender;
    let divergent = is_pod_pair_divergent_for_genders(
        &vanilla,
        &tuned,
        same_gender,
        gate_chain.first_divergent_gate.is_some(),
    );
    let scenario_label = scenario_presets(meta.lang)
        .into_iter()
        .find(|p| p.id == meta.scenario.preset_id)
        .map(|p| p.label_for(meta.lang).to_string())
        .unwrap_or_else(|| format!("1v{} {}", meta.scenario.defenders.len(), pick_lang(meta.lang, "自訂情境", "自定义场景", "Custom", "사용자 지정", "カスタム")));
    let divergence_summary = gate_chain.summary.clone();

    DuelPayload {
        seed: meta.seed, scenario_label, danger_zone: meta.scenario.danger_zone, total_sec, vanilla, tuned,
        gate_chain, clip_keys_needed: keys.into_iter().collect(), divergent,
        scanned_trials: meta.scanned_trials, divergence_summary, mode: meta.mode,
    }
}

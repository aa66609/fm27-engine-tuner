//! Curated attacker, defender, and locomotion clip pools for dual-pod choreography
//! with seamless synthetic fallback when FM27 `sianim` is absent on disk.

use std::collections::BTreeMap;

use crate::patch::hidden_patch_spec;
use crate::sianim::action_pools::is_base_lunge;
use crate::sianim::{AnimBankId, AnimCatalog, AnimClipMeta, AnimGender, CatalogLoadStatus};

pub use super::choreography_kinematics::{ClipKinematics, ClipRef, LocoClipEntry};

use super::choreography_kinematics::{
    clip_ref_from_meta, compute_pack_kinematics, scan_straight_loco_pool, synth_clip,
};
use super::duel::{DecisionBranch, DefenderOutcomeKind, FoulKind};
use super::pcg32::Pcg32;
use super::player_eval::PlayerGender;

/// Pre-indexed choreography clip pools built from [`AnimCatalog`] or synthetic fallback.
pub struct ChoreographyPools {
    loco_male: Vec<LocoClipEntry>,
    loco_female: Vec<LocoClipEntry>,
    loco_male_idle: LocoClipEntry,
    loco_female_idle: LocoClipEntry,
    rabona: Vec<ClipRef>,
    overhead_m: Vec<ClipRef>,
    overhead_f: Vec<ClipRef>,
    trivela_m: Vec<ClipRef>,
    trivela_f: Vec<ClipRef>,
    backheel_m: Vec<ClipRef>,
    hold_up: Vec<ClipRef>,
    evasive_m: Vec<ClipRef>,
    evasive_f: Vec<ClipRef>,
    pass_m: Vec<ClipRef>,
    pass_f: Vec<ClipRef>,
    dribble_m: Vec<ClipRef>,
    dribble_f: Vec<ClipRef>,
    get_tackled_33: Vec<ClipRef>,
    get_pushed_33: Vec<ClipRef>,
    get_dive_34: Vec<ClipRef>,
    get_pull_35: Vec<ClipRef>,
    beaten_slip: Vec<ClipRef>,
    beaten_dummy: Vec<ClipRef>,
    tackle_stand: Vec<ClipRef>,
    tackle_slide: Vec<ClipRef>,
    tackle_lunge: Vec<ClipRef>,
    hidden_lunge_5253: Option<ClipRef>,
    shirt_pull_31: Vec<ClipRef>,
    push_32: Vec<ClipRef>,
    kinematics: BTreeMap<(u32, bool), ClipKinematics>,
}

fn synthetic_pools() -> ChoreographyPools {
    let loco = vec![
        LocoClipEntry { key: "loco_male:0:0-120".into(), speed: 0.2, duration_sec: 2.0 },
        LocoClipEntry { key: "loco_male:1:0-120".into(), speed: 2.4, duration_sec: 2.0 },
        LocoClipEntry { key: "loco_male:2:0-120".into(), speed: 4.5, duration_sec: 2.0 },
        LocoClipEntry { key: "loco_male:3:0-120".into(), speed: 6.8, duration_sec: 2.0 },
    ];
    let idle = loco[0].clone();
    ChoreographyPools {
        loco_male: loco.clone(), loco_female: loco, loco_male_idle: idle.clone(), loco_female_idle: idle,
        rabona: vec![synth_clip(3881, 2.2, 45, ("插花腳傳中", "插花脚传中", "Rabona Cross", "라보나 크로스", "ラボーナクロス"))],
        overhead_m: vec![synth_clip(3973, 2.6, 48, ("倒掛金鉤射門", "倒挂金钩射门", "Overhead Kick", "오버헤드킥", "オーバーヘッド"))],
        overhead_f: vec![synth_clip(3973, 2.6, 48, ("倒掛金鉤射門", "倒挂金钩射门", "Overhead Kick", "오버헤드킥", "オーバーヘッド"))],
        trivela_m: vec![synth_clip(4106, 2.1, 36, ("外腳背直塞", "外脚背直塞", "Trivela Pass", "아웃프론트 패스", "アウトサイドパス"))],
        trivela_f: vec![synth_clip(4106, 2.1, 36, ("外腳背直塞", "外脚背直塞", "Trivela Pass", "아웃프론트 패스", "アウトサイドパス"))],
        backheel_m: vec![synth_clip(4024, 2.0, 32, ("腳後跟擺脫", "脚后跟摆脱", "Backheel Escape", "백힐 탈출", "ヒール回避"))],
        hold_up: vec![synth_clip(2839, 2.4, 42, ("背身護球", "背身护球", "Hold Up Ball", "볼 키핑", "ボールキープ"))],
        evasive_m: vec![synth_clip(2585, 2.1, 30, ("急停轉身擺脫", "急停转身摆脱", "Evasive Turn", "회피 턴", "回避ターン"))],
        evasive_f: vec![synth_clip(2585, 2.1, 30, ("急停轉身擺脫", "急停转身摆脱", "Evasive Turn", "회피 턴", "回避ターン"))],
        pass_m: vec![synth_clip(4010, 2.0, 32, ("逼搶短傳擺脫", "逼抢短传摆脱", "Escape Pass", "탈출 패스", "回避パス"))],
        pass_f: vec![synth_clip(4010, 2.0, 32, ("逼搶短傳擺脫", "逼抢短传摆脱", "Escape Pass", "탈출 패스", "回避パス"))],
        dribble_m: vec![synth_clip(2805, 2.2, 28, ("常規帶球推進", "常规带球推进", "Standard Dribble", "기본 드리블", "標準ドリブル"))],
        dribble_f: vec![synth_clip(2805, 2.2, 28, ("常規帶球推進", "常规带球推进", "Standard Dribble", "기본 드리블", "標準ドリブル"))],
        get_tackled_33: vec![synth_clip(2949, 2.2, 26, ("被站立搶斷", "被站立抢断", "Standing Tackled", "스탠딩 태클에 걸림", "スタンディング被奪取"))],
        get_pushed_33: vec![synth_clip(2937, 2.1, 24, ("被身體推擠失球", "被身体推挤失球", "Pushed Off Ball", "몸싸움 밀림", "当たり負け失球"))],
        get_dive_34: vec![synth_clip(2952, 2.5, 26, ("被飛身滑鏟放倒", "被飞身滑铲放倒", "Brought Down (Slide)", "슬라이딩 태클에 넘어짐", "スライディング転倒"))],
        get_pull_35: vec![synth_clip(2973, 2.3, 26, ("被拉扯球衣失速", "被拉扯球衣失速", "Pulled Back", "유니폼 잡힘", "シャツ掴み減速"))],
        beaten_slip: vec![synth_clip(2956, 2.6, 30, ("防守晃倒滑倒", "防守晃倒滑倒", "Defender Slip", "수비 미끄러짐", "DFスリップ"))],
        beaten_dummy: vec![synth_clip(5255, 2.1, 26, ("防守假動作撲空", "防守假动作扑空", "Beaten by Dummy", "수비 헛발질", "DF空振り"))],
        tackle_stand: vec![synth_clip(5213, 2.2, 26, ("正面站立搶斷", "正面站立抢断", "Standing Tackle", "스탠딩 태클", "スタンディング"))],
        tackle_slide: vec![synth_clip(5219, 2.5, 28, ("飛身滑鏟", "飞身滑铲", "Sliding Tackle", "슬라이딩 태클", "スライディング"))],
        tackle_lunge: vec![synth_clip(5221, 2.6, 30, ("雙腳飛鏟", "双脚飞铲", "Two-Footed Lunge", "양발 태클", "両足タックル"))],
        hidden_lunge_5253: Some(synth_clip(5253, 2.7, 61, ("隱藏剪刀雙腳飛鏟 (#5253)", "隐藏剪刀双脚飞铲 (#5253)", "Hidden Scissor Lunge (#5253)", "숨김 양발 시저스 태클 (#5253)", "隠しシザースタックル (#5253)"))),
        shirt_pull_31: vec![synth_clip(4983, 2.4, 28, ("後方拉衣", "后方拉衣", "Shirt Pull", "유니폼 잡아당김", "シャツ掴み"))],
        push_32: vec![synth_clip(4987, 2.2, 26, ("身體衝撞", "身体冲撞", "Shoulder Push", "몸싸움 밀치기", "ボディプッシュ"))],
        kinematics: BTreeMap::new(),
    }
}

fn filter_pack_clips(cat: &AnimCatalog, pred: impl Fn(&AnimClipMeta) -> bool) -> Vec<ClipRef> {
    let mut v: Vec<&AnimClipMeta> = cat.clips().iter().filter(|c| pred(c)).collect();
    v.sort_by(|a, b| a.duration_sec.total_cmp(&b.duration_sec));
    v.into_iter().map(clip_ref_from_meta).collect()
}

fn set_non_empty(dst: &mut Vec<ClipRef>, src: Vec<ClipRef>) {
    if !src.is_empty() { *dst = src; }
}

fn prune_offstage_contacts(pool: &mut Vec<ClipRef>, kinematics: &BTreeMap<(u32, bool), ClipKinematics>) {
    let kept: Vec<ClipRef> = pool.iter().filter(|c| {
        kinematics.get(&(c.id, false)).map_or(true, |k| {
            let p = k.sample_pos_xz(f64::from(c.contact_frame) / 60.0);
            p[0].hypot(p[1]) <= 4.8
        })
    }).cloned().collect();
    if !kept.is_empty() {
        *pool = kept;
    }
}

impl ChoreographyPools {
    /// Builds curated real clip pools from `catalog` or synthetic pools if absent.
    pub fn from_catalog(catalog: Option<&AnimCatalog>) -> Self {
        let Some(cat) = catalog.filter(|c| c.status() == CatalogLoadStatus::Loaded) else {
            return synthetic_pools();
        };
        let mut pools = synthetic_pools();
        let lm_all = scan_straight_loco_pool(cat, AnimBankId::LocoMale);
        let lf_all = scan_straight_loco_pool(cat, AnimBankId::LocoFemale);
        if !lm_all.is_empty() {
            pools.loco_male_idle = lm_all.iter().find(|x| x.speed <= 0.35).cloned().unwrap_or_else(|| lm_all[0].clone());
            let mv: Vec<_> = lm_all.iter().filter(|x| x.speed >= 0.55).cloned().collect();
            pools.loco_male = if mv.is_empty() { lm_all } else { mv };
        }
        if !lf_all.is_empty() {
            pools.loco_female_idle = lf_all.iter().find(|x| x.speed <= 0.35).cloned().unwrap_or_else(|| lf_all[0].clone());
            let mv: Vec<_> = lf_all.iter().filter(|x| x.speed >= 0.55).cloned().collect();
            pools.loco_female = if mv.is_empty() { lf_all } else { mv };
        }

        let is_pack = |c: &AnimClipMeta| c.bank == AnimBankId::Pack && hidden_patch_spec(c.id as u32).is_none();
        let m_only = |c: &AnimClipMeta| is_pack(c) && c.rig_gender == AnimGender::Male;
        let f_only = |c: &AnimClipMeta| is_pack(c) && c.rig_gender == AnimGender::Female;

        set_non_empty(&mut pools.rabona, filter_pack_clips(cat, |c| is_pack(c) && c.action_ids.contains(&2)));
        set_non_empty(&mut pools.overhead_m, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&3)));
        set_non_empty(&mut pools.overhead_f, filter_pack_clips(cat, |c| f_only(c) && c.action_ids.contains(&3)));
        set_non_empty(&mut pools.trivela_m, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&1) && (c.path.to_lowercase().contains("outstep") || c.path.to_lowercase().contains("outside")) && c.duration_sec <= 3.2));
        set_non_empty(&mut pools.trivela_f, filter_pack_clips(cat, |c| f_only(c) && c.action_ids.contains(&1) && (c.path.to_lowercase().contains("outstep") || c.path.to_lowercase().contains("outside")) && c.duration_sec <= 3.2));
        set_non_empty(&mut pools.backheel_m, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&1) && c.path.to_lowercase().contains("heel") && c.duration_sec <= 3.0));
        set_non_empty(&mut pools.hold_up, filter_pack_clips(cat, |c| is_pack(c) && c.action_ids.contains(&8)));
        set_non_empty(&mut pools.evasive_m, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&1) && (c.path.to_lowercase().contains("turn_135") || c.path.to_lowercase().contains("turn_180")) && c.duration_sec <= 3.4));
        set_non_empty(&mut pools.evasive_f, filter_pack_clips(cat, |c| f_only(c) && c.action_ids.contains(&1) && (c.path.to_lowercase().contains("turn_135") || c.path.to_lowercase().contains("turn_180")) && c.duration_sec <= 3.4));
        set_non_empty(&mut pools.pass_m, filter_pack_clips(cat, |c| { let p = c.path.to_lowercase(); m_only(c) && c.action_ids.contains(&1) && p.contains("/kick/pass/move/") && !p.contains("outstep") && !p.contains("outside") && !p.contains("heel") && (1.5..=2.9).contains(&c.duration_sec) }));
        set_non_empty(&mut pools.pass_f, filter_pack_clips(cat, |c| { let p = c.path.to_lowercase(); f_only(c) && c.action_ids.contains(&1) && p.contains("/kick/pass/") && !p.contains("outstep") && !p.contains("outside") && !p.contains("heel") && (1.5..=3.2).contains(&c.duration_sec) }));
        set_non_empty(&mut pools.dribble_m, filter_pack_clips(cat, |c| { let p = c.path.to_lowercase(); m_only(c) && c.action_ids.contains(&1) && p.contains("/dribbling/") && !p.contains("turn_180") && !p.contains("turn_135") && c.duration_sec <= 3.4 }));
        set_non_empty(&mut pools.dribble_f, filter_pack_clips(cat, |c| { let p = c.path.to_lowercase(); f_only(c) && c.action_ids.contains(&1) && p.contains("/dribbling/") && !p.contains("turn_180") && !p.contains("turn_135") && c.duration_sec <= 3.4 }));
        set_non_empty(&mut pools.get_tackled_33, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&33) && !c.name.to_lowercase().contains("being_pushed") && c.duration_sec <= 3.5));
        set_non_empty(&mut pools.get_pushed_33, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&33) && c.name.to_lowercase().contains("being_pushed")));
        set_non_empty(&mut pools.get_dive_34, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&34) && c.duration_sec <= 4.2));
        set_non_empty(&mut pools.get_pull_35, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&35) && c.duration_sec <= 3.5));
        set_non_empty(&mut pools.beaten_slip, filter_pack_clips(cat, |c| { let n = c.name.to_lowercase(); m_only(c) && c.action_ids.contains(&34) && (n.contains("stumble") || n.contains("tripped_dive") || n.contains("tripped_roll")) && c.duration_sec <= 4.2 }));
        set_non_empty(&mut pools.beaten_dummy, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&28) && c.path.to_lowercase().contains("lunge") && c.duration_sec <= 2.5));
        set_non_empty(&mut pools.tackle_stand, filter_pack_clips(cat, |c| { let p = c.path.to_lowercase(); m_only(c) && c.action_ids.contains(&28) && p.contains("/tackle/") && !p.contains("lunge") && c.duration_sec <= 3.1 }));
        set_non_empty(&mut pools.tackle_slide, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&29) && c.path.to_lowercase().contains("/tackle/") && !c.name.to_lowercase().contains("gk_") && c.duration_sec <= 3.6));
        set_non_empty(&mut pools.tackle_lunge, filter_pack_clips(cat, is_base_lunge));
        set_non_empty(&mut pools.shirt_pull_31, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&31)));
        set_non_empty(&mut pools.push_32, filter_pack_clips(cat, |c| m_only(c) && c.action_ids.contains(&32)));
        if let Some(m) = cat.clip_meta("pack:5253") { pools.hidden_lunge_5253 = Some(clip_ref_from_meta(m)); }

        let mut def_ids = std::collections::BTreeSet::new();
        for c in pools.beaten_slip.iter().chain(&pools.beaten_dummy).chain(&pools.tackle_stand)
            .chain(&pools.tackle_slide).chain(&pools.tackle_lunge).chain(&pools.shirt_pull_31).chain(&pools.push_32)
            .chain(pools.hidden_lunge_5253.iter())
        {
            def_ids.insert(c.id);
        }
        for id in def_ids {
            if let Some(kin) = compute_pack_kinematics(cat, id, false) {
                pools.kinematics.insert((id, false), kin);
            }
        }
        let mut att_ids = std::collections::BTreeSet::new();
        for c in pools.rabona.iter().chain(&pools.overhead_m).chain(&pools.overhead_f)
            .chain(&pools.trivela_m).chain(&pools.trivela_f).chain(&pools.backheel_m)
            .chain(&pools.hold_up).chain(&pools.evasive_m).chain(&pools.evasive_f)
            .chain(&pools.pass_m).chain(&pools.pass_f).chain(&pools.dribble_m).chain(&pools.dribble_f)
            .chain(&pools.get_tackled_33).chain(&pools.get_pushed_33).chain(&pools.get_dive_34).chain(&pools.get_pull_35)
        {
            att_ids.insert(c.id);
        }
        for c in cat.clips() {
            if c.bank == AnimBankId::Pack && (c.action_ids.iter().any(|a| matches!(a, 2..=6))
                || matches!(c.id, 5098 | 5099 | 5170 | 5171 | 5130 | 4716)
                || (c.action_ids.contains(&1) && c.duration_sec <= 4.5
                    && (c.path.contains("/dribbling/") || c.path.contains("/kick/pass/move/")
                        || c.path.contains("outstep") || c.path.contains("_heel_"))))
            {
                att_ids.insert(c.id as u32);
            }
        }
        for id in att_ids {
            for mirror in [false, true] {
                if let Some(kin) = compute_pack_kinematics(cat, id, mirror) {
                    pools.kinematics.insert((id, mirror), kin);
                }
            }
        }
        for pool in [
            &mut pools.rabona, &mut pools.overhead_m, &mut pools.overhead_f,
            &mut pools.trivela_m, &mut pools.trivela_f, &mut pools.backheel_m,
            &mut pools.hold_up, &mut pools.evasive_m, &mut pools.evasive_f,
            &mut pools.pass_m, &mut pools.pass_f, &mut pools.dribble_m, &mut pools.dribble_f,
        ] {
            prune_offstage_contacts(pool, &pools.kinematics);
        }
        pools
    }

    /// Selects the closest speed-matched straight locomotion clip.
    pub fn pick_loco(&self, gender: PlayerGender, target_speed: f64, allow_idle: bool) -> LocoClipEntry {
        if allow_idle && target_speed < 0.25 {
            return if gender == PlayerGender::Female { self.loco_female_idle.clone() } else { self.loco_male_idle.clone() };
        }
        let list = if gender == PlayerGender::Female && !self.loco_female.is_empty() { &self.loco_female } else { &self.loco_male };
        list.iter().min_by(|a, b| (a.speed - target_speed).abs().total_cmp(&(b.speed - target_speed).abs()))
            .cloned().unwrap_or_else(|| self.loco_male_idle.clone())
    }

    /// Returns `true` when the clip's contact frame falls past the stage visibility radius (`4.8 m`).
    pub fn is_offstage_contact(&self, clip_key: &str, contact_frame: u32) -> bool {
        self.kinematics_for(clip_key, false).is_some_and(|k| {
            let p = k.sample_pos_xz(f64::from(contact_frame) / 60.0);
            p[0].hypot(p[1]) > 4.8
        })
    }

    fn attacker_pool(&self, branch: DecisionBranch, foul: Option<FoulKind>, gender: PlayerGender) -> &[ClipRef] {
        let f = gender == PlayerGender::Female;
        match branch {
            DecisionBranch::Rabona => &self.rabona,
            DecisionBranch::Overhead => if f { &self.overhead_f } else { &self.overhead_m },
            DecisionBranch::Trivela => if f { &self.trivela_f } else { &self.trivela_m },
            DecisionBranch::BackheelEscape => &self.backheel_m,
            DecisionBranch::HoldUp => &self.hold_up,
            DecisionBranch::EvasiveTurn => if f { &self.evasive_f } else { &self.evasive_m },
            DecisionBranch::PassEscape => if f { &self.pass_f } else { &self.pass_m },
            DecisionBranch::Dispossessed => match foul {
                Some(FoulKind::ShirtPull) => &self.get_pull_35,
                Some(FoulKind::Push) => &self.get_pushed_33,
                Some(FoulKind::Slide | FoulKind::Lunge) => &self.get_dive_34,
                _ => &self.get_tackled_33,
            },
            _ => if f { &self.dribble_f } else { &self.dribble_m },
        }
    }

    /// Checks the attacker pool used for this branch and gender without a foul override.
    pub fn contains_branch_clip(&self, branch: DecisionBranch, gender: PlayerGender, clip_id: u32) -> bool {
        self.attacker_pool(branch, None, gender).iter().any(|clip| clip.id == clip_id)
    }

    /// Selects an attacker clip for non-skill or dispossessed branches.
    pub fn pick_attacker_clip(&self, branch: DecisionBranch, foul: Option<FoulKind>, gender: PlayerGender, rng: &mut Pcg32) -> ClipRef {
        let pool = self.attacker_pool(branch, foul, gender);
        pool[rng.bound(pool.len() as u32) as usize].clone()
    }

    fn pick_velocity_matched(&self, pool: &[ClipRef], rng: &mut Pcg32, target_spd: f64, max_disp: f64) -> ClipRef {
        let mut ranked: Vec<(&ClipRef, f64, f64)> = pool.iter().map(|c| {
            let (es, td) = self.kinematics.get(&(c.id, false)).map(|k| (k.entry_speed, k.total_disp)).unwrap_or((2.5, 3.0));
            (c, es, td)
        }).collect();
        let bounded: Vec<_> = ranked.iter().copied().filter(|x| x.2 <= max_disp).collect();
        if bounded.len() >= 2 { ranked = bounded; }
        ranked.sort_by(|a, b| (a.1 - target_spd).abs().total_cmp(&(b.1 - target_spd).abs()));
        let close: Vec<_> = ranked.iter().copied().filter(|x| (x.1 - target_spd).abs() <= 2.2).collect();
        let cands = if close.len() >= 2 { &close[..] } else { &ranked[..ranked.len().min(4)] };
        cands[rng.bound(cands.len() as u32) as usize].0.clone()
    }

    /// Picks a velocity-matched defender reaction clip using the decoupled visual RNG.
    pub fn pick_defender_clip(
        &self,
        outcome: DefenderOutcomeKind,
        foul: Option<FoulKind>,
        gender: PlayerGender,
        target_spd: f64,
        allow_hidden_5253: bool,
        rng: &mut Pcg32,
    ) -> (String, bool) {
        match outcome {
            DefenderOutcomeKind::BeatenSlip => (self.pick_velocity_matched(&self.beaten_slip, rng, target_spd, 5.2).key, false),
            DefenderOutcomeKind::BeatenDummy => (self.pick_velocity_matched(&self.beaten_dummy, rng, target_spd, 3.5).key, false),
            DefenderOutcomeKind::TackleLunge => {
                if allow_hidden_5253 {
                    if let Some(ref h) = self.hidden_lunge_5253 {
                        if rng.bound(3) == 0 {
                            return (h.key.clone(), true);
                        }
                        let mut pool = Vec::with_capacity(self.tackle_lunge.len() + 1);
                        pool.push(h.clone());
                        pool.extend(self.tackle_lunge.iter().cloned());
                        let picked = self.pick_velocity_matched(&pool, rng, target_spd, 6.5);
                        return (picked.key, picked.id == 5253);
                    }
                }
                (self.pick_velocity_matched(&self.tackle_lunge, rng, target_spd, 6.5).key, false)
            }
            DefenderOutcomeKind::ShirtPull => (self.pick_velocity_matched(&self.shirt_pull_31, rng, target_spd, 5.2).key, false),
            DefenderOutcomeKind::TackleSliding => (self.pick_velocity_matched(&self.tackle_slide, rng, target_spd, 5.2).key, false),
            DefenderOutcomeKind::TackleStanding => {
                let pool = if foul == Some(FoulKind::Push) { &self.push_32 } else { &self.tackle_stand };
                (self.pick_velocity_matched(pool, rng, target_spd, 4.8).key, false)
            }
            DefenderOutcomeKind::BlockedLane => (self.pick_loco(gender, target_spd.clamp(1.35, 2.2), false).key, false),
            DefenderOutcomeKind::ChasingClose => (self.pick_loco(gender, target_spd.clamp(1.8, 3.2), false).key, false),
        }
    }

    /// Looks up cached clip kinematics for `pack:<id>`.
    pub fn kinematics_for(&self, clip_key: &str, mirror: bool) -> Option<&ClipKinematics> {
        let id: u32 = clip_key.strip_prefix("pack:")?.parse().ok()?;
        self.kinematics.get(&(id, mirror)).or_else(|| self.kinematics.get(&(id, false)))
    }
}

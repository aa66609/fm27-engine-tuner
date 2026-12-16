use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use fm27_tuner_core::{
    HeroConfig, HeroMode, HeroPlayerEntry, HeroPresetKind, LeverConfig, PPM_BIT_PMTT,
    StarFlairConfig, StarFlairMode,
};

use super::layout::{
    MATCH_AWAY_TEAM_OFFSET, MATCH_CLOCK_OFFSET, MATCH_FINISHED_MASK, MATCH_FINISHED_OFFSET,
    MATCH_HOME_TEAM_OFFSET, MATCH_SEED_OFFSET, MATCH_TICK_OFFSET, MP_CA_OFFSET,
    MP_CURRENT_REP_OFFSET, MP_DRIB_ROLLED_OFFSET, MP_EFF_FLAIR_OFFSET, MP_FLAIR_ROLLED_OFFSET,
    MP_FLAIR_SIGNED_OFFSET, MP_FT_ROLLED_OFFSET, MP_GK_POS_OFFSET, MP_LAST_REFRESH_TICK_OFFSET,
    MP_PA_OFFSET, MP_PPM_OFFSET, MP_SALT_OFFSET, MP_STATUS_OFFSET, MP_UID_OFFSET,
    MatchTickSource, SHADOW_SIM_MATCH_SEED, TEAM_COUNT_OFFSET, TEAM_PLAYERS_OFFSET,
};
use super::mbi::MbiRegion;
use super::{
    EVICTION_BUMPS, HeroCandidate, HeroLookupResult, MATCH_CACHE, MAX_HERO_FAST, MAX_MATCH_SLOTS,
    MatchHeader, MbiCache, StarCandidate, evict_match, lookup_hero_with, lookup_star_with,
    snapshot_generation, store_hero_candidates, store_hero_no_heroes, store_star_candidates,
};
use crate::flair_boost::apply_live_flair_to_match_cached;
use crate::hero_runtime::isolated_store;
#[cfg(windows)]
use crate::hero_runtime;
#[cfg(windows)]
use crate::hook::apply_in_match_post_call_with_gen;
use crate::hot_reload::{HotConfig, HotHeroConfig};
use crate::logger::Logger;

static CACHE_TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn make_player(uid: u32, status: u8, flair: i8, ppm: u64, ca: u16, rep: u16, eff: i32) -> Vec<u8> {
    let mut p = vec![0u8; 0x2400];
    p[MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&uid.to_le_bytes());
    p[MP_GK_POS_OFFSET] = 1;
    p[MP_GK_POS_OFFSET + 9] = 20;
    p[MP_FLAIR_SIGNED_OFFSET] = flair as u8;
    p[MP_PPM_OFFSET..MP_PPM_OFFSET + 8].copy_from_slice(&ppm.to_le_bytes());
    p[MP_PA_OFFSET..MP_PA_OFFSET + 2].copy_from_slice(&200u16.to_le_bytes());
    p[MP_CURRENT_REP_OFFSET..MP_CURRENT_REP_OFFSET + 2].copy_from_slice(&rep.to_le_bytes());
    p[MP_CA_OFFSET..MP_CA_OFFSET + 2].copy_from_slice(&ca.to_le_bytes());
    p[MP_FLAIR_ROLLED_OFFSET..MP_FLAIR_ROLLED_OFFSET + 4].copy_from_slice(&40i32.to_le_bytes());
    p[MP_DRIB_ROLLED_OFFSET..MP_DRIB_ROLLED_OFFSET + 4].copy_from_slice(&4i32.to_le_bytes());
    p[MP_FT_ROLLED_OFFSET..MP_FT_ROLLED_OFFSET + 4].copy_from_slice(&3i32.to_le_bytes());
    p[MP_SALT_OFFSET..MP_SALT_OFFSET + 4].copy_from_slice(&10001i32.to_le_bytes());
    p[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].copy_from_slice(&eff.to_le_bytes());
    p[MP_LAST_REFRESH_TICK_OFFSET..MP_LAST_REFRESH_TICK_OFFSET + 4]
        .copy_from_slice(&480i32.to_le_bytes());
    p[MP_STATUS_OFFSET] = status;
    p
}

fn make_two_team_match(
    home_players: &mut [Vec<u8>],
    away_players: &mut [Vec<u8>],
    seed: u32,
) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut home = vec![0u8; 0x800];
    let mut away = vec![0u8; 0x800];
    home[TEAM_COUNT_OFFSET] = home_players.len() as u8;
    away[TEAM_COUNT_OFFSET] = away_players.len() as u8;
    for (i, p) in home_players.iter_mut().enumerate() {
        let off = TEAM_PLAYERS_OFFSET + i * std::mem::size_of::<usize>();
        home[off..off + std::mem::size_of::<usize>()]
            .copy_from_slice(&(p.as_mut_ptr() as usize).to_ne_bytes());
    }
    for (i, p) in away_players.iter_mut().enumerate() {
        let off = TEAM_PLAYERS_OFFSET + i * std::mem::size_of::<usize>();
        away[off..off + std::mem::size_of::<usize>()]
            .copy_from_slice(&(p.as_mut_ptr() as usize).to_ne_bytes());
    }
    let mut m = vec![0u8; 0x15600];
    m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&seed.to_le_bytes());
    m[MATCH_CLOCK_OFFSET..MATCH_CLOCK_OFFSET + 4].copy_from_slice(&200i32.to_le_bytes());
    m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&1i32.to_le_bytes());
    m[MATCH_HOME_TEAM_OFFSET..MATCH_HOME_TEAM_OFFSET + std::mem::size_of::<usize>()]
        .copy_from_slice(&(home.as_mut_ptr() as usize).to_ne_bytes());
    m[MATCH_AWAY_TEAM_OFFSET..MATCH_AWAY_TEAM_OFFSET + std::mem::size_of::<usize>()]
        .copy_from_slice(&(away.as_mut_ptr() as usize).to_ne_bytes());
    (home, away, m)
}

fn read_i32(buf: &[u8], off: usize) -> i32 {
    i32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
}

fn set_i32(buf: &mut [u8], off: usize, val: i32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

fn step_star_cached(m: &mut [u8], cfg: &StarFlairConfig, ver: u64, tick: i32) -> usize {
    set_i32(m, MATCH_TICK_OFFSET, tick);
    unsafe {
        apply_live_flair_to_match_cached(m.as_mut_ptr(), cfg, ver, MatchTickSource::Pressing, &[], None)
    }
}

fn cached(base: usize) -> bool {
    MATCH_CACHE.with(|cache| cache.borrow().find_slot(base).is_some())
}

#[test]
fn shadow_dispatch_counts_only_eligible_sources_and_never_writes_logs_or_evicts() {
    use MatchTickSource::{Commentary, Pressing};
    use StarFlairMode::{BeyondCap, CommentaryOnly, PressingOnly};
    use crate::flair_boost::live_flair_stats;
    use crate::hook::apply_in_match_post_call_with_policy;

    isolated_store(|| {
        let mut home = [make_player(901, 1, 98, PPM_BIT_PMTT, 188, 9200, 50)];
        let mut away = [make_player(902, 1, 98, PPM_BIT_PMTT, 188, 9200, 50)];
        let (_h, _a, mut m) = make_two_team_match(&mut home, &mut away, SHADOW_SIM_MATCH_SEED);
        let original = (home.clone(), away.clone());
        let path = std::env::temp_dir().join(format!("fm27_shadow_{}.log", std::process::id()));
        let _ = fs::remove_file(&path);
        let log = Logger::new();
        log.init(&path).unwrap();
        let heroes = Arc::new(HeroConfig {
            mode: HeroMode::On,
            players: vec![HeroPlayerEntry::new(901, HeroPresetKind::Overload)],
            ..HeroConfig::default()
        });
        let hero_before = crate::hero_runtime::hero_stats();
        let epoch = EVICTION_BUMPS.load(Ordering::Relaxed);
        for invalid in [false, true] {
            if invalid {
                m[MATCH_HOME_TEAM_OFFSET..MATCH_HOME_TEAM_OFFSET + 16].fill(0xff);
            }
            for finished in [0, MATCH_FINISHED_MASK] {
                m[MATCH_FINISHED_OFFSET] = finished;
                for (mode, source, installed, eligible) in [
                    (BeyondCap, Pressing, true, true),
                    (BeyondCap, Commentary, true, false),
                    (BeyondCap, Commentary, false, true),
                    (PressingOnly, Pressing, true, true),
                    (PressingOnly, Commentary, false, false),
                    (CommentaryOnly, Commentary, true, true),
                    (CommentaryOnly, Pressing, true, false),
                ] {
                    let mut levers = LeverConfig::parse_strict("").unwrap();
                    levers.star_flair = StarFlairConfig::with_mode(mode);
                    for generation in [0, 7] {
                        let mut expected = live_flair_stats();
                        if eligible {
                            match source {
                                Pressing => expected.pressing_calls += 1,
                                Commentary => expected.commentary_calls += 1,
                            }
                        }
                        unsafe {
                            apply_in_match_post_call_with_policy(
                                m.as_mut_ptr(), source, installed, Some(&levers), generation,
                                Some(&heroes), Some(&log),
                            );
                        }
                        assert_eq!(live_flair_stats(), expected);
                        assert_eq!(crate::hero_runtime::hero_stats(), hero_before);
                        assert!(home == original.0 && away == original.1);
                        assert!(!cached(m.as_ptr() as usize));
                        assert_eq!(EVICTION_BUMPS.load(Ordering::Relaxed), epoch);
                    }
                }
            }
        }
        drop(log);
        let text = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(!text.contains("Star Boost"));
    });
}

#[test]
fn real_shadow_real_same_base_resumes_star_boost_without_epoch_churn() {
    isolated_store(|| {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
        let mut home = [make_player(903, 1, 98, PPM_BIT_PMTT, 188, 9200, 50)];
        let mut away = [make_player(904, 1, 40, 0, 100, 4000, 20)];
        let (_h, _a, mut m) = make_two_team_match(&mut home, &mut away, 42);
        let base = m.as_ptr() as usize;
        assert_eq!(step_star_cached(&mut m, &cfg, 2, 1), 1);
        assert!(cached(base));
        set_i32(&mut home[0], MP_EFF_FLAIR_OFFSET, 50);
        let before = home.clone();
        m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&SHADOW_SIM_MATCH_SEED.to_le_bytes());
        let epoch = EVICTION_BUMPS.load(Ordering::Relaxed);
        for tick in 2..5 {
            assert_eq!(step_star_cached(&mut m, &cfg, 2, tick), 0);
            assert!(!cached(base));
            assert!(home == before);
        }
        assert_eq!(EVICTION_BUMPS.load(Ordering::Relaxed), epoch);
        m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&42u32.to_le_bytes());
        assert_eq!(step_star_cached(&mut m, &cfg, 2, 5), 1);
        assert_eq!(read_i32(&home[0], MP_EFF_FLAIR_OFFSET), 90);
        assert!(cached(base));
        m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        assert_eq!(step_star_cached(&mut m, &cfg, 2, 6), 0);
        assert_eq!(EVICTION_BUMPS.load(Ordering::Relaxed), epoch + 1);
    });
}

#[test]
fn shadow_publication_cannot_create_or_replace_a_real_slot() {
    isolated_store(|| {
        let mut home = [make_player(905, 1, 98, PPM_BIT_PMTT, 188, 9200, 50)];
        let mut away = [make_player(906, 1, 40, 0, 100, 4000, 20)];
        let (h, a, mut m) = make_two_team_match(&mut home, &mut away, 42);
        let real = MatchHeader {
            match_ptr: m.as_ptr() as usize, match_seed: 42, match_tick: 1,
            home_ptr: h.as_ptr() as usize, away_ptr: a.as_ptr() as usize,
            home_count: 1, away_count: 1,
        };
        let shadow = MatchHeader { match_seed: SHADOW_SIM_MATCH_SEED, ..real };
        let cfg = Arc::new(HeroConfig::default());
        let generation = snapshot_generation();
        let heroes = [HeroCandidate::default(); MAX_HERO_FAST];
        let stars = [StarCandidate::default(); MAX_MATCH_SLOTS];
        let publish = |which| match which {
            0 => store_hero_no_heroes(shadow, &cfg, generation),
            1 => store_hero_candidates(shadow, &cfg, generation, 0, heroes),
            _ => store_star_candidates(shadow, 1, generation, 0, stars),
        };
        for which in 0..3 {
            publish(which);
            assert!(!cached(real.match_ptr));
        }
        store_hero_no_heroes(real, &cfg, generation);
        store_star_candidates(real, 2, generation, 0, stars);
        for which in 0..3 {
            let seq = MATCH_CACHE.with(|cell| cell.borrow().seq);
            publish(which);
            assert_eq!(MATCH_CACHE.with(|cell| cell.borrow().seq), seq);
            assert!(matches!(
                unsafe { lookup_hero_with::<()>(m.as_mut_ptr(), &cfg, |_, _| panic!()) },
                HeroLookupResult::NoHeroes
            ));
            assert_eq!(unsafe { lookup_star_with(m.as_mut_ptr(), 2, |seed, _| seed) }, Some(42));
        }
    });
}

#[test]
fn validator_rejects_injected_shadow_and_unreadable_team_before_callbacks() {
    isolated_store(|| {
        let mut home = [make_player(907, 1, 98, PPM_BIT_PMTT, 188, 9200, 50)];
        let mut away = [make_player(908, 1, 40, 0, 100, 4000, 20)];
        let (h, a, mut m) = make_two_team_match(&mut home, &mut away, 42);
        let cfg = Arc::new(HeroConfig::default());
        let generation = snapshot_generation();
        let epoch = EVICTION_BUMPS.load(Ordering::Relaxed);
        let mut heroes = [HeroCandidate::default(); MAX_HERO_FAST];
        heroes[0].uid = 907;
        heroes[0].player_ptr = home[0].as_ptr() as usize;
        let mut stars = [StarCandidate::default(); MAX_MATCH_SLOTS];
        stars[0].uid = 907;
        stars[0].player_ptr = heroes[0].player_ptr;
        for (seed, away_ptr) in [
            (SHADOW_SIM_MATCH_SEED, a.as_ptr() as usize),
            (SHADOW_SIM_MATCH_SEED, usize::MAX),
            (42, usize::MAX),
            (42, usize::MAX - TEAM_COUNT_OFFSET),
            #[cfg(any(windows, target_os = "macos"))]
            (42, usize::MAX - 0x10000),
        ] {
            m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&seed.to_le_bytes());
            m[MATCH_AWAY_TEAM_OFFSET..MATCH_AWAY_TEAM_OFFSET + 8].copy_from_slice(&away_ptr.to_ne_bytes());
            let header = MatchHeader {
                match_ptr: m.as_ptr() as usize, match_seed: 42, match_tick: 1,
                home_ptr: h.as_ptr() as usize, away_ptr, home_count: 1, away_count: 1,
            };
            for hero in [true, false] {
                store_hero_candidates(header, &cfg, generation, 1, heroes);
                store_star_candidates(header, 1, generation, 1, stars);
                MATCH_CACHE.with(|cell| {
                    let mut cache = cell.borrow_mut();
                    let index = cache.find_slot(header.match_ptr).unwrap();
                    cache.slots[index].match_seed = seed;
                });
                if hero {
                    assert!(matches!(
                        unsafe { lookup_hero_with::<()>(m.as_mut_ptr(), &cfg, |_, _| panic!("sampled")) },
                        HeroLookupResult::Miss
                    ));
                } else {
                    assert!(unsafe {
                        lookup_star_with::<()>(m.as_mut_ptr(), 1, |_, _| panic!("evaluated"))
                    }.is_none());
                }
                assert!(!cached(header.match_ptr));
                assert_eq!(EVICTION_BUMPS.load(Ordering::Relaxed), epoch);
            }
        }
    });
}

#[test]
fn star_cache_handles_bench_sub_refresh_slot_swap_gen_bump_and_tick_regression() {
    let mut cfg = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
    let mut home_p = vec![
        make_player(910001, 1, 98, PPM_BIT_PMTT, 188, 9200, 50),
        make_player(910002, 0, 98, PPM_BIT_PMTT, 188, 9200, 50),
        make_player(910003, 1, 45, 0, 100, 4000, 25),
    ];
    let mut away_p = vec![make_player(910004, 1, 50, 0, 105, 4200, 26)];
    let (mut home, _away, mut m) = make_two_team_match(&mut home_p, &mut away_p, 0x7711_0001);

    assert_eq!(step_star_cached(&mut m, &cfg, 1, 1), 1);
    assert_eq!(read_i32(&home_p[0], MP_EFF_FLAIR_OFFSET), 90);
    assert_eq!(read_i32(&home_p[1], MP_EFF_FLAIR_OFFSET), 50);

    home_p[1][MP_STATUS_OFFSET] = 1;
    assert_eq!(step_star_cached(&mut m, &cfg, 1, 2), 1);
    assert_eq!(read_i32(&home_p[1], MP_EFF_FLAIR_OFFSET), 90);

    set_i32(&mut home_p[0], MP_EFF_FLAIR_OFFSET, 50);
    assert_eq!(step_star_cached(&mut m, &cfg, 1, 480), 1);
    assert_eq!(read_i32(&home_p[0], MP_EFF_FLAIR_OFFSET), 90);

    cfg.t3.live_eff_flair = 95;
    set_i32(&mut home_p[0], MP_EFF_FLAIR_OFFSET, 50);
    assert_eq!(step_star_cached(&mut m, &cfg, 2, 481), 1);
    assert_eq!(read_i32(&home_p[0], MP_EFF_FLAIR_OFFSET), 95);

    let mut replacement = make_player(910009, 1, 98, PPM_BIT_PMTT, 188, 9200, 50);
    home[TEAM_PLAYERS_OFFSET..TEAM_PLAYERS_OFFSET + std::mem::size_of::<usize>()]
        .copy_from_slice(&(replacement.as_mut_ptr() as usize).to_ne_bytes());
    assert_eq!(step_star_cached(&mut m, &cfg, 2, 482), 1);
    assert_eq!(read_i32(&replacement, MP_EFF_FLAIR_OFFSET), 95);

    set_i32(&mut replacement, MP_EFF_FLAIR_OFFSET, 50);
    assert_eq!(step_star_cached(&mut m, &cfg, 2, 1), 1);
    assert_eq!(read_i32(&replacement, MP_EFF_FLAIR_OFFSET), 95);

    set_i32(&mut replacement, MP_EFF_FLAIR_OFFSET, 50);
    m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
    assert_eq!(step_star_cached(&mut m, &cfg, 2, 1), 0);
    assert_eq!(read_i32(&replacement, MP_EFF_FLAIR_OFFSET), 50);
    evict_match(m.as_ptr() as usize);
}

#[test]
fn background_polled_configs_propagate_via_generation_and_force_reload() {
    let id = CACHE_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("fm27_bg_poll_{}_{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");

    let levers_path = dir.join("levers.cfg");
    let hero_path = dir.join("heroes.cfg");
    let log_path = dir.join("test.log");
    fs::write(&levers_path, "remap 22 2.0 -60.0 -30 127\n").expect("write levers");
    fs::write(&hero_path, "hero_mode on\nhero_player 7001 showman\n").expect("write heroes");

    let log = Logger::new();
    log.init(&log_path).expect("init logger");
    let (hot_levers, _) =
        HotConfig::load_initial_with_interval(levers_path.clone(), Duration::from_secs(60))
            .expect("load levers");
    let (hot_hero, _) = HotHeroConfig::load_initial_with_interval(
        hero_path.clone(),
        Duration::from_secs(60),
        Some(&log),
    );
    hot_levers.set_background_polled(true);
    hot_hero.set_background_polled(true);

    let g0 = hot_levers.with_active_fast(|ver, cfg| {
        assert_eq!(cfg.channel(22).remap.unwrap().a, 2.0);
        ver
    });
    let hg0 = hot_hero.with_active_fast(|ver, cfg| {
        assert_eq!(cfg.mode, HeroMode::On);
        assert_eq!(cfg.players.len(), 1);
        ver
    });

    crate::hot_reload::write_file_and_bump_mtime(&levers_path, "remap 22 2.5 -90.0 -55 127\n");
    assert_eq!(hot_levers.with_active_fast(|ver, _| ver), g0);
    hot_levers.poll_background();
    let g1 = hot_levers.with_active_fast(|ver, cfg| {
        assert_eq!(cfg.channel(22).remap.unwrap().a, 2.5);
        ver
    });
    assert!(g1 > g0);

    crate::hot_reload::write_file_and_bump_mtime(
        &hero_path,
        "hero_mode observe\nhero_player 7001 overload\nhero_player 7002 steady\n",
    );
    assert_eq!(hot_hero.with_active_fast(|ver, _| ver), hg0);
    assert!(hot_hero.force_reload_now().is_ok());
    let hg1 = hot_hero.with_active_fast(|ver, cfg| {
        assert_eq!(cfg.mode, HeroMode::Observe);
        assert_eq!(cfg.players.len(), 2);
        ver
    });
    assert!(hg1 > hg0);

    hot_hero.poll_background();
    assert_eq!(hot_hero.generation(), hg1);

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
fn assert_readonly_reuse_safe(star_only: bool) {
    use crate::win32;

    struct GuardRo(usize);
    impl Drop for GuardRo {
        fn drop(&mut self) {
            let mut old = 0u32;
            unsafe {
                win32::VirtualProtect(self.0 as *mut _, 0x1000, win32::PAGE_READWRITE, &mut old);
            }
        }
    }

    let mut backing = vec![0u8; 0x3400];
    let p = (backing.as_mut_ptr() as usize + 0xFFF) & !0xFFF;
    let p_slice = unsafe { std::slice::from_raw_parts_mut(p as *mut u8, 0x2400) };

    let uid_a = if star_only { 2002_1001u32 } else { 2002_0001u32 };
    let uid_b = if star_only { 2002_1002u32 } else { 2002_0002u32 };
    let a = if star_only {
        make_player(uid_a, 1, 98, PPM_BIT_PMTT, 188, 9200, 50)
    } else {
        make_player(uid_a, 1, 25, 0, 80, 5000, 20)
    };
    p_slice.copy_from_slice(&a);

    let mut away_p = vec![make_player(2002_0099, 1, 40, 0, 90, 4500, 22)];
    let mut dummy = vec![a];
    let seed = if star_only { 0x7711_0003 } else { 0x7711_0002 };
    let (mut home, _away, mut m) = make_two_team_match(&mut dummy, &mut away_p, seed);
    home[TEAM_PLAYERS_OFFSET..TEAM_PLAYERS_OFFSET + std::mem::size_of::<usize>()]
        .copy_from_slice(&p.to_ne_bytes());

    let mut cfg = HeroConfig {
        mode: if star_only { HeroMode::Off } else { HeroMode::On },
        ..HeroConfig::default()
    };
    if !star_only {
        cfg.players.push(HeroPlayerEntry::new(uid_a, HeroPresetKind::Showman));
        cfg.players.push(HeroPlayerEntry::new(uid_b, HeroPresetKind::Showman));
    }
    let cfg = Arc::new(cfg);
    let levers = LeverConfig::parse_strict("star_flair_mode beyond_cap\n").unwrap();

    let post = |m: &mut [u8], tick: i32| {
        set_i32(m, MATCH_TICK_OFFSET, tick);
        unsafe {
            apply_in_match_post_call_with_gen(
                m.as_mut_ptr(),
                MatchTickSource::Pressing,
                Some(&levers),
                1,
                Some(&cfg),
                None,
            );
        }
    };
    post(&mut m, 1);
    if star_only {
        let eff = i32::from_le_bytes(p_slice[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].try_into().unwrap());
        assert!(eff > 50);
    } else {
        assert_eq!(p_slice[MP_FLAIR_SIGNED_OFFSET] as i8, 98);
    }

    let b = if star_only {
        make_player(uid_b, 1, 98, PPM_BIT_PMTT, 188, 9200, 50)
    } else {
        make_player(uid_b, 1, 70, 0, 80, 5000, 20)
    };
    p_slice.copy_from_slice(&b);
    let mut old = 0u32;
    assert_ne!(
        unsafe { win32::VirtualProtect((p + 0x1000) as *mut _, 0x1000, win32::PAGE_READONLY, &mut old) },
        0
    );
    let ro = GuardRo(p + 0x1000);

    let mut mbi = MbiCache::new();
    assert!(mbi.is_writable(p + MP_UID_OFFSET, 4));
    assert!(mbi.is_readable(p + MP_PPM_OFFSET, 8));
    assert!(!mbi.is_writable(p + MP_PPM_OFFSET, 8));

    post(&mut m, 2);
    let untouched = p_slice[..] == b[..];
    drop(ro);

    m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
    let restored = unsafe { hero_runtime::restore_match_if_needed(m.as_mut_ptr(), None) };
    evict_match(m.as_ptr() as usize);
    assert!(untouched);
    assert_eq!(restored, 0);
}

#[cfg(windows)]
#[test]
fn mbi_cache_and_hero_fast_path_respect_readonly_page_on_buffer_reuse() {
    assert_readonly_reuse_safe(false);
    assert_readonly_reuse_safe(true);
}

#[test]
fn mbi_cache_record_replaces_overlapping_split_region() {
    let mut cache = MbiCache::new();

    // Record a 4-page RW super-region [0x10000, 0x14000).
    cache.record(MbiRegion {
        base: 0x10000,
        end: 0x14000,
        writable: true,
    });
    assert_eq!(cache.cached_len(), 1);
    assert_eq!(cache.find_cached(0x12500, true), Some(0x14000));

    // Split page range: recording an overlapping interior RO sub-region [0x11000, 0x12000)
    // (different base!) MUST evict the stale super-region so it never shadows the split.
    cache.record(MbiRegion {
        base: 0x11000,
        end: 0x12000,
        writable: false,
    });
    assert_eq!(cache.cached_len(), 1);
    assert_eq!(cache.find_cached(0x10500, false), None);
    assert_eq!(cache.find_cached(0x12500, false), None);
    assert_eq!(cache.find_cached(0x11500, true), None);
    assert_eq!(cache.find_cached(0x11500, false), Some(0x12000));

    // Recording two disjoint regions then a coalesced super-region collapses both into 1 entry.
    cache.record(MbiRegion {
        base: 0x20000,
        end: 0x21000,
        writable: false,
    });
    cache.record(MbiRegion {
        base: 0x21000,
        end: 0x22000,
        writable: true,
    });
    assert_eq!(cache.cached_len(), 3);
    cache.record(MbiRegion {
        base: 0x20000,
        end: 0x22000,
        writable: true,
    });
    assert_eq!(cache.cached_len(), 2);
    assert_eq!(cache.find_cached(0x20500, true), Some(0x22000));
    assert_eq!(cache.find_cached(0x21500, true), Some(0x22000));
    assert_eq!(cache.find_cached(0x11500, false), Some(0x12000));
}

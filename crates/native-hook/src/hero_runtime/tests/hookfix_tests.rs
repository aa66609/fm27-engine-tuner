use super::*;
use crate::hook::{apply_in_match_post_call, apply_in_match_post_call_with_policy};
use fm27_tuner_core::LeverConfig;
use std::sync::Arc;

const UID: u32 = 215510;
const P0: u64 = 2_252_383_944_968_324;
const P1: u64 = 2_322_752_823_380_100;
const ENGINE_BIT: u64 = 1 << 60;

struct Game {
    players: [Vec<u8>; 2],
    home: Vec<u8>,
    away: Vec<u8>,
    m: Vec<u8>,
}

impl Game {
    fn new(uid: u32, ppm: u64, raw: i8) -> Self {
        let mut players = [
            make_hero_player(uid, 1, 1, 20, raw, ppm, 80, 95, 30, 20, 57982),
            make_hero_player(890, 1, 1, 1, 30, 0, 80, 8, 4, 3, 500),
        ];
        let (mut home, mut away, m) = make_team_and_match(&mut players, 0, 0, 50037616, 1, 0);
        home[TEAM_COUNT_OFFSET] = 1;
        away[TEAM_COUNT_OFFSET] = 1;
        for (i, p) in players.iter_mut().rev().enumerate() {
            let off = TEAM_PLAYERS_OFFSET + i * 8;
            away[off..off + 8].copy_from_slice(&(p.as_mut_ptr() as usize).to_ne_bytes());
        }
        Self {
            players,
            home,
            away,
            m,
        }
    }

    fn post(
        &mut self,
        cfg: &Arc<HeroConfig>,
        source: MatchTickSource,
        levers: Option<&LeverConfig>,
        log: Option<&Logger>,
    ) {
        unsafe { apply_in_match_post_call(self.m.as_mut_ptr(), source, levers, Some(cfg), log) };
        assert!(
            self.players
                .iter()
                .all(|p| read_i32(p, MP_FLAIR_ROLLED_OFFSET) <= 105)
        );
    }

    fn fallback(
        &mut self,
        cfg: Option<&Arc<HeroConfig>>,
        levers: Option<&LeverConfig>,
        log: Option<&Logger>,
    ) {
        unsafe {
            apply_in_match_post_call_with_policy(
                self.m.as_mut_ptr(),
                MatchTickSource::Commentary,
                false,
                levers,
                0,
                cfg,
                log,
            );
        }
        assert!(
            self.players
                .iter()
                .all(|p| read_i32(p, MP_FLAIR_ROLLED_OFFSET) <= 105)
        );
    }

    fn visit(&mut self, cfg: &Arc<HeroConfig>) {
        self.post(cfg, MatchTickSource::Pressing, None, None);
    }

    fn off(&mut self) {
        self.visit(&Arc::new(HeroConfig::default()));
    }

    fn ppm(&self) -> u64 {
        read_u64(&self.players[0], MP_PPM_OFFSET)
    }

    fn set_ppm(&mut self, ppm: u64) {
        self.players[0][MP_PPM_OFFSET..MP_PPM_OFFSET + 8].copy_from_slice(&ppm.to_le_bytes());
    }

    fn make_star(&mut self) {
        let p = &mut self.players[0];
        p[MP_CA_OFFSET..MP_CA_OFFSET + 2].copy_from_slice(&188u16.to_le_bytes());
        p[MP_CURRENT_REP_OFFSET..MP_CURRENT_REP_OFFSET + 2].copy_from_slice(&9200u16.to_le_bytes());
        p[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].copy_from_slice(&50i32.to_le_bytes());
    }
}

#[test]
fn main_match_off_restores_only_surviving_vanilla_bits() {
    for cleared in [0, 1 << 7] {
        let mut game = Game::new(UID, P0, 100);
        game.visit(&Arc::new(overload_on_cfg(UID)));
        assert_eq!(game.ppm(), P1);
        game.set_ppm(P1 & !cleared);
        set_tick(&mut game.m, 6009);
        game.off();
        assert_eq!(game.ppm(), P0 & !cleared);
    }
    let mut game = Game::new(UID, P0, 40);
    let original = game.players.clone();
    game.visit(&Arc::new(overload_on_cfg(UID)));
    assert_eq!(game.ppm(), P1);
    unsafe {
        apply_in_match_post_call(
            game.m.as_mut_ptr(),
            MatchTickSource::Commentary,
            None,
            None,
            None,
        );
    }
    assert_eq!(game.ppm(), P1, "installed pressing owns restores");
    game.fallback(None, None, None);
    assert!(game.players == original);
}

#[test]
fn same_address_replay_drops_stale_baseline_before_on_off_or_forced_restore() {
    isolated_store(|| {
        let mut cfg = overload_on_cfg(UID);
        cfg.overload.rare_prob_pct = 100;
        let cfg = Arc::new(cfg);
        for mode in [Some(HeroMode::On), Some(HeroMode::Off), None] {
            let mut game = Game::new(UID, P0, 20);
            let key = first_player_key(&game.m, 50037616, &game.players);
            let match_key = (key.0, key.1);
            game.players[0][MP_SALT_OFFSET..MP_SALT_OFFSET + 4]
                .copy_from_slice(&57983i32.to_le_bytes());
            set_on_ball(&mut game.players[0], true);
            game.visit(&cfg);
            set_tick(&mut game.m, 5000);
            game.visit(&cfg); // Complete teams and the same Arc exercise the candidate cache.
            game.visit(&cfg);
            assert_eq!(tick_counter_of(match_key), Some(5000));
            let old = snapshot_at(key).unwrap();
            assert_eq!((old.orig_raw_flair, old.orig_salt), (20, 57983));
            assert!(old.salt_modified);

            // No finished callback. Reuse the buffers, UID, seed and both refresh stamps.
            set_tick(&mut game.m, 1);
            let raw = if mode == Some(HeroMode::On) { 42 } else { 98 };
            game.players[0].copy_from_slice(&make_hero_player(
                UID, 1, 1, 20, raw, P1, 80, 11, 5, 4, 12345,
            ));
            let fresh = game.players.clone();
            let before = hero_stats().hero_restores;
            match mode {
                Some(HeroMode::On) => {
                    game.visit(&cfg);
                    let new = snapshot_at(key).unwrap();
                    assert_eq!((new.orig_raw_flair, new.orig_salt), (42, 12345));
                    assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], 98);
                    assert_eq!(read_i32(&game.players[0], MP_SALT_OFFSET), 12345);
                    assert_eq!(hero_stats().hero_restores, before);
                    game.off();
                }
                Some(_) => game.off(),
                None => assert_eq!(unsafe { restore_match_if_needed(game.m.as_mut_ptr(), None) }, 0),
            }
            assert_eq!(
                hero_stats().hero_restores,
                before + u64::from(mode == Some(HeroMode::On))
            );
            assert!(game.players == fresh);
            assert_eq!(entries_of(match_key), NOTHING_LEFT);
        }
    });
}

#[test]
fn normal_seed_switch_drops_snapshots_before_the_old_seed_returns() {
    isolated_store(|| {
        let cfg = Arc::new(overload_on_cfg(UID));
        let unrelated = Arc::new(overload_on_cfg(UID + 1));
        for active in [true, false] {
            let mut game = Game::new(UID, P0, 20);
            let player = first_player_key(&game.m, 50037616, &game.players);
            let key = (player.0, player.1);
            game.visit(&cfg);
            let snap = snapshot_at(player).unwrap();
            assert_eq!((snap.orig_raw_flair, snap.last_raw_flair), (20, Some(98)));
            assert_eq!(snap.owned_ppm, P1 & !P0);
            assert!(has_active_snapshots());
            let restores = hero_stats().hero_restores;

            // No finish callback. B reuses the address but owns no Hero snapshots.
            game.m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&99u32.to_le_bytes());
            let boosted = game.players.clone();
            if active {
                game.visit(&unrelated);
                visits();
                game.visit(&unrelated);
                assert_eq!(visits(), (0, 0));
            } else {
                game.off();
            }
            assert!(!has_active_snapshots());
            assert_eq!(entries_of(key), NOTHING_LEFT);
            assert!(game.players == boosted);

            // The fresh A coincidentally matches both old writes, at the same pointers.
            game.m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&key.1.to_le_bytes());
            set_tick(&mut game.m, 2);
            game.players[0].copy_from_slice(&make_hero_player(
                UID, 1, 1, 20, 98, P1, 80, 11, 5, 4, 12345,
            ));
            let fresh = game.players.clone();
            game.off();
            assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], 98);
            assert_eq!(game.ppm(), P1);
            assert!(game.players == fresh);
            assert_eq!(hero_stats().hero_restores, restores);
        }
    });
}

#[test]
fn cross_thread_tick_rollback_rescans_cached_hero_candidates() {
    isolated_store(|| {
        for mode in [HeroMode::On, HeroMode::Observe] {
            let mut cfg = overload_on_cfg(UID);
            cfg.mode = mode;
            let cfg = Arc::new(cfg);
            assert!(!cfg.resolve_player(UID).unwrap().allow_gk);
            let mut game = Game::new(UID, P0, 20);
            let key = first_player_key(&game.m, 50037616, &game.players);
            let match_key = (key.0, key.1);
            let cached_gk = |game: &mut Game| unsafe {
                match_cache::lookup_hero_with(game.m.as_mut_ptr(), &cfg, |_, cands| cands[0].is_gk)
            };
            game.visit(&cfg);
            assert!(matches!(cached_gk(&mut game), match_cache::HeroLookupResult::Candidates(false)));
            game.visit(&cfg);
            assert_eq!(tick_counter_of(match_key), Some(1));
            assert_eq!(snapshot_at(key).is_some(), mode == HeroMode::On);

            // Only the global store sees tick 5000; this thread's TLS still sees tick 1.
            let generation = match_cache::snapshot_generation();
            set_tick(&mut game.m, 5000);
            std::thread::scope(|scope| {
                scope.spawn(|| game.visit(&cfg));
            });
            assert_eq!(tick_counter_of(match_key), Some(5000));
            assert_eq!(match_cache::snapshot_generation(), generation);

            game.players[0].copy_from_slice(&make_hero_player(
                UID, 1, 15, 1, 42, P0, 80, 11, 5, 4, 12345,
            ));
            if mode == HeroMode::Observe {
                // Observe counts active UIDs regardless of GK eligibility. Only a rescan
                // can see this new duplicate in the previously unlisted away slot.
                game.players[1][MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&UID.to_le_bytes());
            }
            let fresh = game.players.clone();
            let before = hero_stats();
            for tick in [2, 3] {
                set_tick(&mut game.m, tick);
                let handled = unsafe {
                    apply_in_match_heroes(game.m.as_mut_ptr(), Some(&cfg), MatchTickSource::Pressing, None)
                };
                assert!(handled.as_slice().is_empty());
                assert!(game.players == fresh);
                assert!(snapshot_at(key).is_none());
                assert_eq!(tick_counter_of(match_key), Some(tick));
                assert!(matches!(cached_gk(&mut game), match_cache::HeroLookupResult::Candidates(true)));
                let after = hero_stats();
                assert_eq!(after.hero_restores, before.hero_restores);
                assert_eq!(after.hero_boosts, before.hero_boosts);
                assert_eq!(after.observe_hits, before.observe_hits);
                if mode == HeroMode::Observe {
                    assert!(after.duplicate_uid_skips > before.duplicate_uid_skips);
                }
            }
        }
    });
}

#[test]
fn cross_thread_tick_rollback_without_snapshots_invalidates_other_thread_candidates() {
    isolated_store(|| {
        for mode in [HeroMode::Observe, HeroMode::On] {
            let mut cfg = overload_on_cfg(UID);
            cfg.mode = mode;
            let cfg = Arc::new(cfg);
            assert!(!cfg.resolve_player(UID).unwrap().allow_gk);
            let mut game = Game::new(UID, P0, 20);
            let key = first_player_key(&game.m, 50037616, &game.players);
            let match_key = (key.0, key.1);
            let cached_gk = |game: &mut Game| unsafe {
                match_cache::lookup_hero_with(game.m.as_mut_ptr(), &cfg, |_, cands| cands[0].is_gk)
            };
            if mode == HeroMode::On {
                // Duplicate active UIDs prevent either player from acquiring a snapshot.
                game.players[1][MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&UID.to_le_bytes());
            }
            game.visit(&cfg);
            assert!(matches!(cached_gk(&mut game), match_cache::HeroLookupResult::Candidates(false)));
            assert_eq!(tick_counter_of(match_key), Some(1));
            assert!(!match_has_snapshots(match_key));
            let generation = match_cache::snapshot_generation();

            let visit_replay = |game: &mut Game, tick| {
                set_tick(&mut game.m, tick);
                let before = hero_stats();
                let handled = unsafe {
                    apply_in_match_heroes(game.m.as_mut_ptr(), Some(&cfg), MatchTickSource::Pressing, None)
                };
                assert!(handled.as_slice().is_empty());
                assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], 42);
                assert!(!match_has_snapshots(match_key));
                assert_eq!(tick_counter_of(match_key), Some(tick));
                if mode == HeroMode::Observe {
                    let after = hero_stats();
                    assert!(after.duplicate_uid_skips > before.duplicate_uid_skips);
                    assert_eq!(after.observe_hits, before.observe_hits);
                }
                assert!(matches!(cached_gk(game), match_cache::HeroLookupResult::Candidates(true)));
            };

            std::thread::scope(|scope| {
                scope.spawn(|| {
                    set_tick(&mut game.m, 5000);
                    game.visit(&cfg);
                    assert_eq!(tick_counter_of(match_key), Some(5000));
                    assert!(!match_has_snapshots(match_key));
                    assert_eq!(match_cache::snapshot_generation(), generation);

                    // The worker sees the rollback first, with the same addresses and seed.
                    game.players[0].copy_from_slice(&make_hero_player(
                        UID, 1, 15, 1, 42, P0, 80, 11, 5, 4, 12345,
                    ));
                    if mode == HeroMode::Observe {
                        game.players[1][MP_UID_OFFSET..MP_UID_OFFSET + 4]
                            .copy_from_slice(&UID.to_le_bytes());
                    } else {
                        game.players[1][MP_STATUS_OFFSET] = 0;
                    }
                    visit_replay(&mut game, 2);
                });
            });
            // Tick 3 passes both the local (1) and shared (2) tick checks.
            let replay_generation = match_cache::snapshot_generation();
            visit_replay(&mut game, 3);
            assert_eq!(replay_generation, generation + 1);
        }
    });
}

#[test]
fn bench_only_rollback_invalidates_other_thread_before_gk_promotion() {
    isolated_store(|| {
        let cfg = Arc::new(overload_on_cfg(UID));
        assert!(!cfg.resolve_player(UID).unwrap().allow_gk);
        let mut game = Game::new(UID, P0, 20);
        let key = (game.m.as_ptr() as usize, 50037616);
        let cached_gk = |game: &mut Game| unsafe {
            match_cache::lookup_hero_with(game.m.as_mut_ptr(), &cfg, |_, cands| cands[0].is_gk)
        };
        game.players[0][MP_STATUS_OFFSET] = 0;
        game.visit(&cfg);
        assert_eq!(take_probe().tick_counter_after_count, None);
        assert!(matches!(cached_gk(&mut game), match_cache::HeroLookupResult::Candidates(false)));
        let generation = match_cache::snapshot_generation();
        let stats = hero_stats();

        let fresh = std::thread::scope(|scope| {
            scope.spawn(|| {
                set_tick(&mut game.m, 5000);
                game.visit(&cfg);
                assert_eq!(take_probe().tick_counter_after_count, None);
                assert_eq!(match_cache::snapshot_generation(), generation);

                // Only B sees the rollback. Neither run has owned a snapshot.
                set_tick(&mut game.m, 2);
                game.players[0][MP_STATUS_OFFSET] = 1;
                game.players[0][MP_GK_POS_OFFSET] = 15;
                let fresh = game.players.clone();
                game.visit(&cfg);
                assert!(game.players == fresh);
                assert_eq!(tick_counter_of(key), Some(2));
                assert!(!match_has_snapshots(key));
                fresh
            }).join().unwrap()
        });

        // Tick 3 passes both A's local tick 1 and B's shared tick 2.
        set_tick(&mut game.m, 3);
        game.visit(&cfg);
        assert!(game.players == fresh);
        assert_eq!(hero_stats(), stats);
        assert!(!match_has_snapshots(key));
        assert_eq!(match_cache::snapshot_generation(), generation + 1);
        assert!(matches!(cached_gk(&mut game), match_cache::HeroLookupResult::Candidates(true)));
    });
}

#[test]
fn pruning_bench_only_markers_invalidates_cached_candidates_once() {
    isolated_store(|| {
        let mut guard = store().lock().unwrap();
        let generation = match_cache::snapshot_generation();
        for i in 0..33 {
            guard.begin_tick((i, 1), 1, TeamPtrPair::default(), true, false);
        }
        guard.prune_if_oversized((32, 1));
        assert_eq!(guard.match_states.len(), 1);
        assert_eq!(guard.match_states[&(32, 1)].counted_tick, None);
        guard.prune_if_oversized((32, 1));
        assert_eq!(match_cache::snapshot_generation(), generation + 1);
    });
}

#[test]
fn tick_pruning_preserves_rollback_detection_for_snapshot_owners() {
    let mut s = HeroRuntimeStore::default();
    let key = (0x10000, 1);
    fill_match(&mut s, key, 1);
    s.stamp_visit(key, 1);
    s.begin_tick(key, 5000, TeamPtrPair::default(), true, true);
    for i in 0..40 {
        s.begin_tick((i, 2), 1, TeamPtrPair::default(), true, true);
    }
    s.prune_if_oversized((39, 2));
    assert!(!s.drop_if_reused(key, 5000, TeamPtrPair::default()));
    assert!(s.match_owns_snapshots(key));
    assert!(s.drop_if_reused(key, 1, TeamPtrPair::default()));
    assert!(!s.match_owns_snapshots(key));
}

#[test]
fn dispatched_shadow_drops_only_leaked_clone_snapshots() {
    isolated_store(|| {
        let cfg = Arc::new(overload_on_cfg(UID));
        let mut game = Game::new(UID, P0, 20);
        let real = first_player_key(&game.m, 50037616, &game.players);
        let shadow = (real.0, SHADOW_SIM_MATCH_SEED, real.2);
        let original = game.players.clone();
        game.visit(&cfg);
        let baseline = snapshot_at(real).unwrap();
        let boosted = game.players.clone();
        let stats = hero_stats();
        game.m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4]
            .copy_from_slice(&SHADOW_SIM_MATCH_SEED.to_le_bytes());
        for finished in [0, MATCH_FINISHED_MASK] {
            game.m[MATCH_FINISHED_OFFSET] = finished;
            plant_leaked_shadow_snapshot(shadow, UID);
            game.visit(&cfg);
            assert_eq!(entries_of((shadow.0, shadow.1)), NOTHING_LEFT);
            assert_eq!(snapshot_at(real), Some(baseline));
            assert_eq!(hero_stats(), stats);
            assert!(game.players == boosted);
        }
        game.m[MATCH_FINISHED_OFFSET] = 0;
        game.m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&real.1.to_le_bytes());
        game.off();
        assert!(game.players == original);
    });
}

fn set_team(m: &mut [u8], offset: usize, ptr: usize) {
    m[offset..offset + 8].copy_from_slice(&ptr.to_ne_bytes());
}

fn tracked_teams(key: MatchKey) -> TeamPtrPair {
    store().lock().unwrap().match_states[&key].teams
}

#[derive(Clone, Copy, Debug)]
enum ReuseVisit {
    On,
    Off,
    Observe,
    Empty(HeroMode),
    Missing,
    Forced,
    Finished,
    Duplicate,
    Goalkeeper,
}

fn check_reused_game(home_changed: bool, away_changed: bool, tick: i32, visit: ReuseVisit) {
    let mut game = Game::new(UID, P0, 20);
    let player = first_player_key(&game.m, 50037616, &game.players);
    let key = (player.0, player.1);
    let cfg = Arc::new(overload_on_cfg(UID));
    let mut home = game.home.clone();
    let mut away = game.away.clone();
    game.visit(&cfg);
    assert_eq!(game.ppm(), P1);
    assert_eq!(snapshot_at(player).unwrap().orig_raw_flair, 20);
    // Seed both logs to detect bookkeeping surviving an instance change.
    {
        let mut guard = store().lock().unwrap();
        guard.warned_duplicates.insert((key.0, key.1, UID + 1));
        guard.logged_observe.insert((key.0, key.1, UID + 1));
    }
    if home_changed {
        set_team(&mut game.m, MATCH_HOME_TEAM_OFFSET, home.as_mut_ptr() as usize);
    }
    if away_changed {
        set_team(&mut game.m, MATCH_AWAY_TEAM_OFFSET, away.as_mut_ptr() as usize);
    }
    set_tick(&mut game.m, tick);
    // Keep the player allocation, UID and both refresh stamps. Inherit the old PPM bits:
    // an incorrect restore would remove them even when raw Flair no longer matches.
    game.players[0].copy_from_slice(&make_hero_player(
        UID, 1, 1, 20, 42, P1, 80, 11, 5, 4, 12345,
    ));
    match visit {
        ReuseVisit::Finished => game.m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK,
        ReuseVisit::Duplicate => {
            game.players[1][MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&UID.to_le_bytes());
        }
        ReuseVisit::Goalkeeper => game.players[0][MP_GK_POS_OFFSET] = 15,
        _ => {}
    }
    let fresh = game.players.clone();
    let before = hero_stats();
    match visit {
        ReuseVisit::Off => game.off(),
        ReuseVisit::Empty(mode) => game.visit(&Arc::new(HeroConfig {
            mode,
            ..HeroConfig::default()
        })),
        ReuseVisit::Missing => game.fallback(None, None, None),
        ReuseVisit::Forced => {
            assert_eq!(unsafe { restore_match_if_needed(game.m.as_mut_ptr(), None) }, 0);
        }
        ReuseVisit::Observe => {
            let mut observe = overload_on_cfg(UID);
            observe.mode = HeroMode::Observe;
            let observe = Arc::new(observe);
            game.visit(&observe);
            game.visit(&observe);
        }
        ReuseVisit::Duplicate => {
            game.visit(&cfg);
            game.visit(&cfg);
        }
        ReuseVisit::On | ReuseVisit::Finished | ReuseVisit::Goalkeeper => game.visit(&cfg),
    }
    let expected = match visit {
        ReuseVisit::On => {
            let snap = snapshot_at(player).unwrap();
            assert_eq!(snap.orig_raw_flair, 42);
            assert_eq!(snap.owned_ppm, 0);
            assert_eq!(snap.orig_flair_rolled, 11);
            assert_eq!(snap.orig_drib_rolled, 5);
            assert_eq!(snap.orig_ft_rolled, 4);
            assert_eq!(snap.orig_salt, 12345);
            assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], 98);
            assert_eq!(hero_stats().hero_boosts, before.hero_boosts + 1);
            (1, true, 0, 0, true)
        }
        ReuseVisit::Observe => {
            assert_eq!(hero_stats().observe_hits, before.observe_hits + 1);
            (0, true, 0, 1, false)
        }
        ReuseVisit::Duplicate => {
            assert_eq!(hero_stats().duplicate_uid_skips, before.duplicate_uid_skips + 2);
            (0, true, 1, 0, false)
        }
        ReuseVisit::Goalkeeper => (0, true, 0, 0, false),
        _ => NOTHING_LEFT,
    };
    assert_eq!(entries_of(key), expected, "{visit:?}");
    assert_eq!(hero_stats().hero_restores, before.hero_restores);
    if expected.1 {
        assert_eq!(tick_counter_of(key), Some(tick));
        let teams = tracked_teams(key);
        let current_home = if home_changed { &home } else { &game.home };
        let current_away = if away_changed { &away } else { &game.away };
        assert_eq!(teams.home, Some(current_home.as_ptr() as usize));
        assert_eq!(teams.away, Some(current_away.as_ptr() as usize));
        if matches!(visit, ReuseVisit::On) {
            game.off();
            assert_eq!(hero_stats().hero_restores, before.hero_restores + 1);
        } else {
            store().lock().unwrap().drop_match_unrestored(key);
        }
    }
    assert!(game.players == fresh, "{visit:?}, tick={tick}, home={home_changed}, away={away_changed}");
    assert_eq!(entries_of(key), NOTHING_LEFT);
}

#[test]
fn team_reuse_never_restores_a_previous_instance_even_at_the_same_tick() {
    isolated_store(|| {
        for tick in [1, 2] {
            for (home, away) in [(true, false), (false, true), (true, true)] {
                for visit in [
                    ReuseVisit::On, ReuseVisit::Off, ReuseVisit::Observe,
                    ReuseVisit::Empty(HeroMode::On), ReuseVisit::Empty(HeroMode::Observe),
                    ReuseVisit::Missing, ReuseVisit::Forced, ReuseVisit::Finished,
                    ReuseVisit::Duplicate, ReuseVisit::Goalkeeper,
                ] {
                    check_reused_game(home, away, tick, visit);
                }
            }
        }
    });
}

#[test]
fn partial_teams_merge_at_same_tick_and_zero_count_still_identifies_a_team() {
    isolated_store(|| {
        let cfg = Arc::new(overload_on_cfg(UID));
        for initially_unknown in [false, true] {
            let mut game = Game::new(UID, P0, 20);
            let player = first_player_key(&game.m, 50037616, &game.players);
            let key = (player.0, player.1);
            let a1 = game.away.as_mut_ptr() as usize;
            if initially_unknown {
                set_team(&mut game.m, MATCH_AWAY_TEAM_OFFSET, 0);
            }
            game.visit(&cfg);
            let old = snapshot_at(player).unwrap();
            let stats = hero_stats();
            assert_eq!(tracked_teams(key).away, (!initially_unknown).then_some(a1));
            set_team(&mut game.m, MATCH_AWAY_TEAM_OFFSET, a1);
            game.visit(&cfg);
            assert_eq!(tracked_teams(key).away, Some(a1));
            #[cfg(any(windows, target_os = "macos"))]
            let unknowns: &[usize] = &[
                0,
                0xffff,
                usize::MAX,
                usize::MAX - TEAM_COUNT_OFFSET,
                usize::MAX - 0x10000,
            ];
            #[cfg(not(any(windows, target_os = "macos")))]
            let unknowns: &[usize] = &[0, 0xffff, usize::MAX, usize::MAX - TEAM_COUNT_OFFSET];
            for &unknown in unknowns {
                set_team(&mut game.m, MATCH_AWAY_TEAM_OFFSET, unknown);
                game.visit(&cfg);
                assert_eq!(tracked_teams(key).away, Some(a1));
                assert_eq!(snapshot_at(player), Some(old));
                set_team(&mut game.m, MATCH_AWAY_TEAM_OFFSET, a1);
                game.visit(&cfg);
                assert_eq!(snapshot_at(player), Some(old));
            }
            game.home[TEAM_COUNT_OFFSET] = 0;
            game.visit(&cfg);
            assert_eq!(snapshot_at(player), Some(old));
            game.home[TEAM_COUNT_OFFSET] = 1;
            if !initially_unknown {
                set_team(&mut game.m, MATCH_AWAY_TEAM_OFFSET, 0);
                game.visit(&cfg);
            }
            assert_eq!(hero_stats(), stats);
            let mut a2 = game.away.clone();
            a2[TEAM_COUNT_OFFSET] = 0;
            set_team(&mut game.m, MATCH_AWAY_TEAM_OFFSET, a2.as_mut_ptr() as usize);
            game.players[0][MP_FLAIR_SIGNED_OFFSET] = 42;
            let fresh = game.players.clone();
            game.off();
            assert!(game.players == fresh);
            assert_eq!(entries_of(key), NOTHING_LEFT);
            assert_eq!(hero_stats().hero_restores, stats.hero_restores);
        }
    });
}

#[test]
fn local_run_state_tracks_inactive_ticks_and_rollback_without_publishing() {
    isolated_store(|| {
        let mut local = HeroRuntimeStore::default();
        let key = (0x10000, 10);
        let generation = match_cache::snapshot_generation();
        let unknown = TeamPtrPair::default();
        let known = TeamPtrPair { home: Some(0x20000), away: Some(0x30000) };
        assert!(local.begin_tick(key, 1, known, false, false));
        assert!(local.match_states.is_empty());
        assert!(local.begin_tick(key, 1, unknown, true, false));
        assert_eq!(local.match_states[&key].counted_tick, None);
        assert!(local.begin_tick(key, 1, unknown, true, true));
        assert!(!local.begin_tick(key, 1, known, false, false));
        assert!(local.begin_tick(key, 2, unknown, false, false));
        assert_eq!(local.match_states[&key].counted_tick, Some(1));
        assert_eq!(local.match_states[&key].teams, known);
        assert_eq!(local.match_states[&key].last_tick, 2);
        fill_match(&mut local, key, 1);
        local.sync_flag();
        assert!(!has_active_snapshots());
        assert!(local.begin_tick(key, 1, unknown, false, false));
        assert!(local.match_states.is_empty());
        assert!(local.snapshots.is_empty());
        assert_eq!(match_cache::snapshot_generation(), generation);
        assert!(!has_active_snapshots());
    });
}

#[test]
fn watch_goals_reuse_of_one_base_keeps_other_same_seed_snapshot() {
    isolated_store(|| {
        let mut a = Game::new(UID, P0, 20);
        let mut b = Game::new(UID, P0, 33);
        let original_b = b.players.clone();
        let cfg = Arc::new(overload_on_cfg(UID));
        a.visit(&cfg);
        b.visit(&cfg);
        let key_b = first_player_key(&b.m, 50037616, &b.players);
        let stored_b = snapshot_at(key_b).unwrap();
        let mut other = a.home.clone();
        set_team(&mut a.m, MATCH_HOME_TEAM_OFFSET, other.as_mut_ptr() as usize);
        let fresh_a = a.players.clone();
        a.off();
        assert!(a.players == fresh_a);
        assert_eq!(snapshot_at(key_b), Some(stored_b));
        assert_eq!(entries_of((key_b.0, key_b.1)), (1, true, 0, 0, true));
        b.off();
        assert!(b.players == original_b);
    });
}

#[test]
fn fast_path_rejects_generation_change_after_sampling_before_touching_new_owner() {
    isolated_store(|| {
        let mut game = Game::new(UID, P0, 20);
        let key = first_player_key(&game.m, 50037616, &game.players);
        let cfg = Arc::new(overload_on_cfg(UID));
        game.visit(&cfg);
        let mut new_home = game.home.clone();
        let new_home_addr = new_home.as_mut_ptr() as usize;
        let before = match_cache::snapshot_generation();
        let bumps = match_cache::EVICTION_BUMPS.load(Ordering::Relaxed);
        let mut after = 0;
        let mut fresh = None;
        let result = unsafe {
            fast_path::sample_then_interleave(game.m.as_mut_ptr(), &cfg, || {
                std::thread::scope(|scope| {
                    scope.spawn(|| {
                        set_team(&mut game.m, MATCH_HOME_TEAM_OFFSET, new_home_addr);
                        game.players[0].copy_from_slice(&make_hero_player(
                            UID, 1, 1, 20, 42, P0, 80, 11, 5, 4, 12345,
                        ));
                        game.visit(&cfg);
                    });
                });
                after = match_cache::snapshot_generation();
                assert!(after > before);
                fresh = Some(game.players.clone());
            })
        };
        assert!(result.is_none());
        assert_eq!(match_cache::EVICTION_BUMPS.load(Ordering::Relaxed), bumps);
        assert_eq!(match_cache::snapshot_generation(), after);
        assert_eq!(tracked_teams((key.0, key.1)).home, Some(new_home_addr));
        assert_eq!(snapshot_at(key).unwrap().orig_raw_flair, 42);
        assert!(game.players == fresh.unwrap());
        game.off();
        assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], 42);
    });
}

fn cache_bench_candidate(game: &mut Game, cfg: &Arc<HeroConfig>) -> MatchKey {
    let key = (game.m.as_ptr() as usize, 50037616);
    game.players[0][MP_STATUS_OFFSET] = 0;
    game.visit(cfg);
    assert_eq!(entries_of(key), (0, true, 0, 0, false));
    assert_eq!(tick_counter_of(key), None);
    let generation = match_cache::snapshot_generation();
    let cached = unsafe {
        match_cache::lookup_hero_with(game.m.as_mut_ptr(), cfg, |ctx, cands| {
            assert_eq!(ctx.match_tick, 1);
            assert_eq!(ctx.snapshot_gen, generation);
            assert_eq!(cands.len(), 1);
            cands[0].is_gk
        })
    };
    assert!(matches!(cached, match_cache::HeroLookupResult::Candidates(false)));
    key
}

fn visit_and_check_eligibility_rescan(game: &mut Game, cfg: &Arc<HeroConfig>, key: MatchKey) {
    let fresh = game.players.clone();
    let before = hero_stats();
    game.visit(cfg);
    assert!(game.players == fresh);
    assert_eq!(hero_stats().hero_restores, before.hero_restores);
    assert_eq!(hero_stats().hero_boosts, before.hero_boosts);
    assert_eq!(hero_stats().observe_hits, before.observe_hits);
    // Observe counts active GKs, so its replay also introduces a duplicate UID.
    let duplicate = cfg.mode == HeroMode::Observe;
    assert_eq!(
        hero_stats().duplicate_uid_skips,
        before.duplicate_uid_skips + if duplicate { 2 } else { 0 }
    );
    assert_eq!(entries_of(key), (0, true, usize::from(duplicate), 0, false));
    let rescanned = unsafe {
        match_cache::lookup_hero_with(game.m.as_mut_ptr(), cfg, |_, cands| {
            (cands[0].is_gk, cands.len())
        })
    };
    assert!(matches!(
        rescanned,
        match_cache::HeroLookupResult::Candidates((true, n)) if n == 1 + usize::from(duplicate)
    ));
}

#[test]
fn drop_bookkeeping_invalidates_bench_candidates_before_cross_thread_tick_rollback() {
    isolated_store(|| {
        // An unrelated snapshot keeps Off dispatch active for the bench-only match.
        let mut owner = Game::new(UID, P0, 20);
        owner.visit(&Arc::new(overload_on_cfg(UID)));
        assert!(has_active_snapshots());
        for mode in [HeroMode::On, HeroMode::Observe] {
            let mut game = Game::new(UID, P0, 20);
            let mut cfg = overload_on_cfg(UID);
            cfg.mode = mode;
            let cfg = Arc::new(cfg);
            assert!(!cfg.resolve_player(UID).unwrap().allow_gk);
            let key = cache_bench_candidate(&mut game, &cfg);
            let generation = match_cache::snapshot_generation();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    set_tick(&mut game.m, 5000);
                    game.visit(&cfg);
                    assert_eq!(store().lock().unwrap().match_states[&key].last_tick, 5000);
                    assert!(!match_has_snapshots(key));
                    assert_eq!(match_cache::snapshot_generation(), generation);
                    game.off();
                    assert_eq!(entries_of(key), NOTHING_LEFT);
                    assert_eq!(match_cache::snapshot_generation(), generation + 1);
                    game.off(); // No marker left to invalidate.
                    assert_eq!(match_cache::snapshot_generation(), generation + 1);
                });
            });

            // Tick 2 passes this thread's tick-1 check and there is no shared marker.
            set_tick(&mut game.m, 2);
            game.players[0][MP_STATUS_OFFSET] = 1;
            game.players[0][MP_GK_POS_OFFSET] = 15;
            if mode == HeroMode::Observe {
                game.players[1][MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&UID.to_le_bytes());
            }
            visit_and_check_eligibility_rescan(&mut game, &cfg, key);
            assert_eq!(tick_counter_of(key), Some(2));
            game.off();
        }
        owner.off();
    });
}

// Stage a same-generation conflict without going through Off, which now invalidates TLS.
fn detach_bench_marker(key: MatchKey) -> TeamPtrPair {
    let marker = store().lock().unwrap().match_states.remove(&key).unwrap();
    assert_eq!(marker.counted_tick, None);
    assert_eq!(entries_of(key), NOTHING_LEFT);
    marker.teams
}

#[test]
fn fast_path_switched_seed_after_sampling_evicts_and_rescans_gk_eligibility() {
    isolated_store(|| {
        let mut game = Game::new(UID, P0, 20);
        let cfg = Arc::new(overload_on_cfg(UID));
        assert!(!cfg.resolve_player(UID).unwrap().allow_gk);
        let key = cache_bench_candidate(&mut game, &cfg);
        let generation = match_cache::snapshot_generation();
        let other = (key.0, 99);
        game.players[0][MP_STATUS_OFFSET] = 1;
        game.players[0][MP_GK_POS_OFFSET] = 15;
        let fresh = game.players.clone();
        let before = hero_stats();
        let bumps = match_cache::EVICTION_BUMPS.load(Ordering::Relaxed);
        let result = unsafe {
            fast_path::sample_then_interleave(game.m.as_mut_ptr(), &cfg, || {
                // Only the foreign seed has a marker, so drop_if_reused must be false.
                let teams = detach_bench_marker(key);
                store().lock().unwrap().begin_tick(other, 1, teams, true, false);
                assert_eq!(entries_of(other), (0, true, 0, 0, false));
                assert_eq!(match_cache::snapshot_generation(), generation);
            })
        };
        assert!(result.is_none());
        assert_eq!(match_cache::EVICTION_BUMPS.load(Ordering::Relaxed), bumps + 1);
        assert_eq!(match_cache::snapshot_generation(), generation + 1);
        assert_eq!(entries_of(other), NOTHING_LEFT);
        assert_eq!(entries_of(key), NOTHING_LEFT);
        assert!(game.players == fresh);

        assert_eq!(hero_stats(), before);
        visit_and_check_eligibility_rescan(&mut game, &cfg, key);
        assert_eq!(tick_counter_of(key), Some(1));
    });
}

#[test]
fn fast_path_same_generation_team_conflict_rescans_gk_and_duplicate_eligibility() {
    isolated_store(|| {
        for mode in [HeroMode::On, HeroMode::Observe] {
            let mut game = Game::new(UID, P0, 20);
            let mut cfg = overload_on_cfg(UID);
            cfg.mode = mode;
            let cfg = Arc::new(cfg);
            let key = cache_bench_candidate(&mut game, &cfg);
            let generation = match_cache::snapshot_generation();
            detach_bench_marker(key);
            let mut other = game.away.clone();
            let other_ptr = other.as_mut_ptr() as usize;
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    set_team(&mut game.m, MATCH_AWAY_TEAM_OFFSET, other_ptr);
                    game.players[0][MP_STATUS_OFFSET] = 1;
                    if mode == HeroMode::On {
                        game.players[1][MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&UID.to_le_bytes());
                    }
                    game.visit(&cfg); // B creates only duplicate/observe bookkeeping.
                });
            });
            assert_eq!(tracked_teams(key).away, Some(other_ptr));
            assert!(!match_has_snapshots(key));
            assert_eq!(match_cache::snapshot_generation(), generation);
            let original = game.away.as_mut_ptr() as usize;
            set_team(&mut game.m, MATCH_AWAY_TEAM_OFFSET, original);
            game.players[0][MP_GK_POS_OFFSET] = 15;
            let away_uid = if mode == HeroMode::On { 890 } else { UID };
            game.players[1][MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&away_uid.to_le_bytes());
            let cached = unsafe {
                match_cache::lookup_hero_with(game.m.as_mut_ptr(), &cfg, |ctx, cands| {
                    assert_eq!(ctx.snapshot_gen, generation);
                    assert_eq!(ctx.away_ptr, original);
                    assert_eq!(cands.len(), 1);
                    cands[0].is_gk
                })
            };
            assert!(matches!(cached, match_cache::HeroLookupResult::Candidates(false)));
            let bumps = match_cache::EVICTION_BUMPS.load(Ordering::Relaxed);
            visit_and_check_eligibility_rescan(&mut game, &cfg, key);
            assert_eq!(match_cache::EVICTION_BUMPS.load(Ordering::Relaxed), bumps + 1);
            assert_eq!(match_cache::snapshot_generation(), generation + 1);
            assert_eq!(tracked_teams(key).away, Some(original));
            store().lock().unwrap().drop_match_unrestored(key);
        }
    });
}

#[test]
fn clone_off_never_adds_inherited_bits() {
    let mut game = Game::new(UID, P1, 100);
    let mut cfg = overload_on_cfg(UID);
    cfg.players.push(HeroPlayerEntry::new(890, HeroPresetKind::Overload));
    game.visit(&Arc::new(cfg));
    assert_ne!(read_u64(&game.players[1], MP_PPM_OFFSET), 0);
    game.set_ppm(P0);
    set_last_refresh_tick(&mut game.players[0], 7092);
    set_tick(&mut game.m, 7093);
    game.off();
    assert_eq!(game.ppm(), P0);
    assert_eq!(read_u64(&game.players[1], MP_PPM_OFFSET), 0);
}

#[test]
fn removal_keeps_engine_additions() {
    let mut game = Game::new(UID, P0, 40);
    game.visit(&Arc::new(overload_on_cfg(UID)));
    assert_eq!(game.ppm(), P1);
    game.set_ppm(P1 | ENGINE_BIT);
    game.visit(&Arc::new(hero_on_cfg(&[UID + 1])));
    assert_eq!(game.ppm(), P0 | ENGINE_BIT);
}

#[test]
fn finish_clears_remaining_owned_bits_without_reviving_cleared_bits() {
    for cleared in [1 << 14, (1 << 14) | (1 << 23)] {
        let mut game = Game::new(UID, P0, 40);
        let cfg = Arc::new(overload_on_cfg(UID));
        game.visit(&cfg);
        assert_eq!(game.ppm(), P1);
        game.set_ppm(P1 & !cleared);
        game.m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        game.visit(&cfg);
        assert_eq!(game.ppm(), P0 & !cleared);
    }
}

#[test]
fn repeated_preset_switches_and_off_preserve_external_changes() {
    let mut game = Game::new(UID, P0, 20);
    let overload = Arc::new(overload_on_cfg(UID));
    let mut steady = overload_on_cfg(UID);
    steady.players[0] = HeroPlayerEntry::new(UID, HeroPresetKind::Steady);
    let steady = Arc::new(steady);
    game.visit(&overload);
    let cleared = (1 << 7) | HERO_PPM_PMTT;
    game.set_ppm((P1 | ENGINE_BIT) & !cleared);
    let base = (P0 | ENGINE_BIT) & !cleared;
    for cfg in [&overload, &steady, &overload] {
        let expected = base | cfg.resolve_player(UID).unwrap().spec.ppm_mask;
        for _ in 0..2 {
            game.visit(cfg);
            assert_eq!(game.ppm(), expected);
        }
    }
    for _ in 0..2 {
        game.off();
        assert_eq!(game.ppm(), base);
    }
}

#[test]
fn raw_restores_only_the_last_hero_write() {
    let cfg = Arc::new(overload_on_cfg(UID));
    for (initial, current, expected) in [(20, 98, 20), (20, 40, 40), (98, 40, 40)] {
        let mut game = Game::new(UID, P0, initial);
        game.visit(&cfg);
        game.visit(&cfg);
        assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], 98);
        game.players[0][MP_FLAIR_SIGNED_OFFSET] = current;
        game.off();
        assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], expected);
    }
    let mut lower = overload_on_cfg(UID);
    lower.players[0].raw_flair_override = Some(80);
    let lower = Arc::new(lower);
    for (before, current, expected) in [(98, 80, 20), (98, 98, 98), (80, 80, 80)] {
        let mut game = Game::new(UID, P0, 20);
        game.visit(&cfg);
        game.players[0][MP_FLAIR_SIGNED_OFFSET] = before;
        game.visit(&lower);
        assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], 80);
        game.players[0][MP_FLAIR_SIGNED_OFFSET] = current;
        game.off();
        assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], expected);
    }
}

#[test]
fn removing_raw_boost_only_restores_the_last_hero_write() {
    let boost = Arc::new(overload_on_cfg(UID));
    for (initial, floor, current, expected, before_off) in [
        (20, 0, 40, 40, 40),
        (20, 0, 98, 20, 20),
        (20, 0, 40, 40, 98),
        (20, 20, 40, 40, 40),
        (-5, 0, 40, 40, 40),
    ] {
        let mut game = Game::new(UID, P0, initial);
        game.visit(&boost);
        assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], 98);
        game.players[0][MP_FLAIR_SIGNED_OFFSET] = current;
        let mut no_boost = overload_on_cfg(UID);
        no_boost.players[0].raw_flair_override = Some(floor);
        game.visit(&Arc::new(no_boost));
        assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], expected);
        game.players[0][MP_FLAIR_SIGNED_OFFSET] = before_off;
        game.off();
        assert_eq!(game.players[0][MP_FLAIR_SIGNED_OFFSET], before_off);
    }
}

pub(crate) fn isolated_store(run: impl FnOnce()) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    const SUBPROC_ENV: &str = "FM27_ISOLATED_SUBPROC";
    if std::env::var_os(SUBPROC_ENV).is_some_and(|v| v == name) {
        run();
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .env(SUBPROC_ENV, name)
        .args(["--exact", name])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success()
            && stdout.lines().any(|line| line == "running 1 test")
            && stdout.lines().any(|line| line.starts_with("test result: ok. 1 passed;")),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn visits() -> (u32, u32) {
    let p = take_probe();
    (p.locks, p.scans)
}

#[test]
fn same_tick_misses_take_one_lock_and_scan() {
    isolated_store(|| {
        let mut game = Game::new(8901, P0, 40);
        for mode in [HeroMode::On, HeroMode::Observe] {
            let mut cfg = overload_on_cfg(UID);
            cfg.mode = mode;
            let cfg = Arc::new(cfg);
            game.post(&cfg, MatchTickSource::Commentary, None, None);
            assert_eq!(visits(), (0, 0));
            game.fallback(Some(&cfg), None, None);
            assert_eq!(visits(), (1, 1));
            for _ in 0..6 {
                game.fallback(Some(&cfg), None, None);
                game.visit(&cfg);
            }
            assert_eq!(visits(), (0, 0));
            assert_eq!(entries_of((game.m.as_ptr() as usize, 50037616)), NOTHING_LEFT);
        }
    });
}

#[test]
fn every_miss_key_change_rescans_once() {
    isolated_store(|| {
        let mut cfg = Arc::new(overload_on_cfg(UID));
        let mut game = Game::new(8902, P0, 40);
        let mut counts = Vec::new();
        let mut pair = |g: &mut Game, c: &Arc<HeroConfig>| {
            g.visit(c);
            counts.push(visits());
            g.visit(c);
            counts.push(visits());
        };
        pair(&mut game, &cfg);
        set_tick(&mut game.m, 2);
        game.visit(&cfg);
        assert_eq!(visits(), (0, 0));
        set_tick(&mut game.m, 1);
        pair(&mut game, &cfg);
        game.m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&99u32.to_le_bytes());
        pair(&mut game, &cfg);
        let mut home = game.home.clone();
        game.m[MATCH_HOME_TEAM_OFFSET..MATCH_HOME_TEAM_OFFSET + 8]
            .copy_from_slice(&(home.as_mut_ptr() as usize).to_ne_bytes());
        pair(&mut game, &cfg);
        let mut away = game.away.clone();
        game.m[MATCH_AWAY_TEAM_OFFSET..MATCH_AWAY_TEAM_OFFSET + 8]
            .copy_from_slice(&(away.as_mut_ptr() as usize).to_ne_bytes());
        pair(&mut game, &cfg);
        home[TEAM_COUNT_OFFSET] = 2;
        pair(&mut game, &cfg);
        away[TEAM_COUNT_OFFSET] = 2;
        pair(&mut game, &cfg);
        let old = Arc::downgrade(&cfg);
        cfg = Arc::new(overload_on_cfg(UID));
        let retained = old.upgrade().is_some();
        pair(&mut game, &cfg);
        let mut other = Game::new(UID, P0, 40);
        unsafe {
            apply_hero_mode_to_match(other.m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None);
        }
        assert_eq!(other.ppm(), P1);
        assert!(read_i32(&other.players[0], MP_FLAIR_ROLLED_OFFSET) <= 105);
        assert_eq!(visits(), (1, 1));
        pair(&mut game, &cfg);
        other.off();
        visits();
        let mut other_match = game.m.clone();
        std::mem::swap(&mut other_match, &mut game.m);
        pair(&mut game, &cfg);
        assert_eq!(counts, [(1, 1), (0, 0)].repeat(10));
        assert!(retained);
        assert!(old.upgrade().is_none());
    });
}

#[test]
fn incomplete_scans_and_unseen_snapshots_are_not_cached() {
    isolated_store(|| {
        let cfg = Arc::new(overload_on_cfg(UID));
        let mut game = Game::new(8903, P0, 40);
        let twice = |game: &mut Game| {
            game.visit(&cfg);
            game.visit(&cfg);
            visits()
        };
        game.home[TEAM_COUNT_OFFSET] = 0;
        assert_eq!(twice(&mut game), (2, 2));
        game.home[TEAM_COUNT_OFFSET] = 1;
        game.away[TEAM_COUNT_OFFSET] = 0;
        assert_eq!(twice(&mut game), (2, 2));
        game.away[TEAM_COUNT_OFFSET] = 1;
        game.m[MATCH_AWAY_TEAM_OFFSET..MATCH_AWAY_TEAM_OFFSET + 8].fill(0);
        assert_eq!(twice(&mut game), (2, 2));
        game.m[MATCH_AWAY_TEAM_OFFSET..MATCH_AWAY_TEAM_OFFSET + 8]
            .copy_from_slice(&(game.away.as_mut_ptr() as usize).to_ne_bytes());
        let original = game.home.clone();
        game.home[TEAM_PLAYERS_OFFSET..TEAM_PLAYERS_OFFSET + 8].fill(0);
        assert_eq!(twice(&mut game), (2, 2));
        game.home.copy_from_slice(&original);
        game.players[0][MP_UID_OFFSET..MP_UID_OFFSET + 4].fill(0xff);
        assert_eq!(twice(&mut game), (2, 2));
        game.players[0][MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&UID.to_le_bytes());
        game.visit(&cfg);
        assert_eq!(game.ppm(), P1);
        visits();
        game.home.copy_from_slice(&game.away);
        assert_eq!(twice(&mut game), (2, 2));
        game.home.copy_from_slice(&original);
        game.off();
        assert_eq!(game.ppm(), P0);
        visits();
        game.home.copy_from_slice(&game.away);
        assert_eq!(twice(&mut game), (1, 1));
        game.away[TEAM_COUNT_OFFSET] = 0;
        assert_eq!(twice(&mut game), (2, 2));
        game.away[TEAM_COUNT_OFFSET] = 1;
        assert_eq!(twice(&mut game), (1, 1));
        game.m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        assert_eq!(twice(&mut game), (2, 2));
    });
}

#[test]
fn listed_sub_and_starter_are_scanned_on_every_same_tick_call() {
    isolated_store(|| {
        let mut game = Game::new(UID, P0, 98);
        let unrelated = Arc::new(overload_on_cfg(UID + 1));
        game.visit(&unrelated);
        game.visit(&unrelated);
        let cfg = Arc::new(overload_on_cfg(UID));
        let star = LeverConfig::parse_strict("star_flair_mode beyond_cap\n").unwrap();
        game.make_star();
        game.players[0][MP_STATUS_OFFSET] = 0;
        game.visit(&cfg);
        assert_eq!(game.ppm(), P0);
        let boosts = hero_boosts();
        game.players[0][MP_STATUS_OFFSET] = 1;
        game.post(&cfg, MatchTickSource::Commentary, Some(&star), None);
        assert_eq!(game.ppm(), P0);
        assert_eq!(read_i32(&game.players[0], MP_EFF_FLAIR_OFFSET), 50);
        game.fallback(Some(&cfg), Some(&star), None);
        assert_eq!(game.ppm(), P1);
        assert_eq!(read_i32(&game.players[0], MP_EFF_FLAIR_OFFSET), 50);
        for _ in 0..2 {
            game.set_ppm(P0);
            game.post(&cfg, MatchTickSource::Pressing, Some(&star), None);
            assert_eq!(game.ppm(), P1);
            assert_eq!(read_i32(&game.players[0], MP_EFF_FLAIR_OFFSET), 50);
        }
        assert_eq!(visits(), (5, 5));
        assert_eq!(hero_boosts(), boosts + 1);
        game.off();
        assert_eq!(game.ppm(), P0);
    });
}

#[test]
fn star_boosts_when_hero_scan_is_skipped() {
    isolated_store(|| {
        let mut game = Game::new(8904, P0, 98);
        let cfg = Arc::new(overload_on_cfg(UID));
        let star = LeverConfig::parse_strict("star_flair_mode beyond_cap\n").unwrap();
        game.make_star();
        game.post(&cfg, MatchTickSource::Commentary, Some(&star), None);
        assert_eq!(visits(), (0, 0));
        assert_eq!(read_i32(&game.players[0], MP_EFF_FLAIR_OFFSET), 50);
        game.fallback(Some(&cfg), Some(&star), None);
        assert_eq!(read_i32(&game.players[0], MP_EFF_FLAIR_OFFSET), 90);
        game.make_star();
        game.post(&cfg, MatchTickSource::Pressing, Some(&star), None);
        assert_eq!(read_i32(&game.players[0], MP_EFF_FLAIR_OFFSET), 90);
        assert_eq!(visits(), (1, 1));
    });
}

#[test]
fn same_tick_pressing_writes_log_independently_of_tick_totals() {
    isolated_store(|| {
        let log = Logger::new();
        let path =
            std::env::temp_dir().join(format!("fm27_hero_sources_{}.log", std::process::id()));
        log.init(&path).unwrap();
        let mut game = Game::new(UID, P1, 100);
        let mut cfg = overload_on_cfg(UID);
        cfg.players
            .push(HeroPlayerEntry::new(UID + 1, HeroPresetKind::Overload));
        let cfg = Arc::new(cfg);
        game.players[1].copy_from_slice(&make_hero_player(
            UID + 1,
            1,
            1,
            20,
            100,
            P1,
            80,
            95,
            30,
            20,
            500,
        ));
        let before = hero_stats();
        let original = game.players.clone();
        game.post(&cfg, MatchTickSource::Commentary, None, Some(&log));
        assert_eq!(visits(), (0, 0));
        game.fallback(Some(&cfg), None, Some(&log));
        assert!(game.players == original);
        let mut checkpoints = Vec::new();
        for i in 1..=200 {
            game.players[0][MP_DRIB_ROLLED_OFFSET] = 1;
            game.players[1][MP_DRIB_ROLLED_OFFSET] = 1;
            game.post(&cfg, MatchTickSource::Pressing, None, Some(&log));
            assert!(game.players == original);
            if i == 1 || i == 199 {
                checkpoints.push(std::fs::read_to_string(&path).unwrap().lines().count());
            }
            if i == 1 {
                game.post(&cfg, MatchTickSource::Pressing, None, Some(&log));
                game.players[0][MP_DRIB_ROLLED_OFFSET] = 1;
                game.post(&cfg, MatchTickSource::Commentary, None, Some(&log));
                assert_eq!(read_i32(&game.players[0], MP_DRIB_ROLLED_OFFSET), 1);
                game.fallback(Some(&cfg), None, Some(&log));
                assert!(game.players == original);
            }
        }
        assert_eq!(hero_stats(), before);
        assert_eq!(
            unsafe { crate::fm27_hook_hero_boosts() },
            before.hero_boosts
        );
        drop(log);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert_eq!(checkpoints, [1, 2]);
        for (line, source) in
            lines
                .iter()
                .zip(["pressing", "commentary", "pressing"])
        {
            assert!(line.contains(&format!("Hero Mode [{source}] UID {UID}")));
            assert!(line.contains(&format!("total_hero_boosts={}", before.hero_boosts)));
        }
        set_tick(&mut game.m, 2);
        game.players[0][MP_DRIB_ROLLED_OFFSET] = 1;
        game.visit(&cfg);
        assert_eq!(
            unsafe { crate::fm27_hook_hero_boosts() },
            before.hero_boosts + 1
        );
        game.off();
    });
}

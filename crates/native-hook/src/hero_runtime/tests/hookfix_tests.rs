use super::*;
use crate::hook::apply_in_match_post_call;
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
    assert!(game.players == original);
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

fn isolated_store(run: impl FnOnce()) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if std::env::args_os().any(|arg| arg == name) {
        run();
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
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
            for _ in 0..6 {
                game.visit(&cfg);
            }
            assert_eq!(visits(), (1, 1));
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
        game.players[0][MP_STATUS_OFFSET] = 1;
        for source in [
            MatchTickSource::Commentary,
            MatchTickSource::Pressing,
            MatchTickSource::Pressing,
        ] {
            game.set_ppm(P0);
            game.post(&cfg, source, Some(&star), None);
            assert_eq!(game.ppm(), P1);
            assert_eq!(read_i32(&game.players[0], MP_EFF_FLAIR_OFFSET), 50);
        }
        assert_eq!(visits(), (5, 5));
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
        game.post(&cfg, MatchTickSource::Commentary, None, None);
        assert_eq!(read_i32(&game.players[0], MP_EFF_FLAIR_OFFSET), 50);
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

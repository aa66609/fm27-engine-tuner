use super::*;

const T3_ROLL_TICK_OFFSET: usize = 0x2378;

fn set_t3_roll_tick(p: &mut [u8], tick: i32) {
    p[T3_ROLL_TICK_OFFSET..T3_ROLL_TICK_OFFSET + 4].copy_from_slice(&tick.to_le_bytes());
}

fn write_pk_shootout_refresh(p: &mut [u8], pk_tick: i32) {
    p[MP_FLAIR_ROLLED_OFFSET..MP_FLAIR_ROLLED_OFFSET + 4].copy_from_slice(&41i32.to_le_bytes());
    p[MP_DRIB_ROLLED_OFFSET..MP_DRIB_ROLLED_OFFSET + 4].copy_from_slice(&19i32.to_le_bytes());
    p[MP_FT_ROLLED_OFFSET..MP_FT_ROLLED_OFFSET + 4].copy_from_slice(&12i32.to_le_bytes());
    p[MP_SALT_OFFSET..MP_SALT_OFFSET + 4].copy_from_slice(&77777i32.to_le_bytes());
    set_t3_roll_tick(p, pk_tick);
}

fn make_pk_player(uid: u32) -> Vec<u8> {
    let mut p = make_hero_player(uid, 1, 1, 20, 20, HERO_PPM_PMOO, 70, 8, 3, 2, 10000);
    set_t3_roll_tick(&mut p, 480);
    set_last_refresh_tick(&mut p, 480);
    p
}

#[test]
fn pk_shootout_t3_roll_recaptures_fresh_vanilla_rolls_when_t2_tick_is_unchanged() {
    let (uid, seed) = (2001000181, 0x0B50_0181);
    let mut players = vec![make_pk_player(uid)];
    let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
    let p_key = first_player_key(&m, seed, &players);
    let mut cfg = overload_on_cfg(uid);

    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };
    assert!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET) >= 95);

    write_pk_shootout_refresh(&mut players[0], 28800);
    set_tick(&mut m, 2);
    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };

    let snap = snapshot_at(p_key).expect("snapshot retained after PK recapture");
    assert_eq!(MP_LAST_T3_ROLL_TICK_OFFSET, T3_ROLL_TICK_OFFSET);
    assert_eq!(
        (snap.orig_flair_rolled, snap.orig_drib_rolled, snap.orig_ft_rolled, snap.orig_salt),
        (41, 19, 12, 77777)
    );
    assert_eq!(snap.last_t3_roll_tick, 28800);
    assert_eq!(snap.last_refresh_tick, 480);

    cfg.mode = HeroMode::Off;
    set_tick(&mut m, 3);
    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };
    assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 41);
    assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 19);
    assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 12);
    assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 77777);
    assert_eq!(read_i32(&players[0], T3_ROLL_TICK_OFFSET), 28800);
    assert_eq!(read_i32(&players[0], MP_LAST_REFRESH_TICK_OFFSET), 480);
}

#[test]
fn pk_shootout_followed_immediately_by_hero_off_preserves_fresh_pk_rolls() {
    let (uid, seed) = (2001000182, 0x0B50_0182);
    let mut players = vec![make_pk_player(uid)];
    set_on_ball(&mut players[0], true);
    let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
    let mut cfg = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    let mut entry = HeroPlayerEntry::new(uid, HeroPresetKind::Overload);
    entry.rare_prob_override = Some(100);
    cfg.players.push(entry);

    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };
    assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 10001);

    write_pk_shootout_refresh(&mut players[0], 28800);
    cfg.mode = HeroMode::Off;
    set_tick(&mut m, 2);
    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };

    assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 41);
    assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 19);
    assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 12);
    assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 77777);
    assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 20);
    assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
    assert_eq!(read_i32(&players[0], T3_ROLL_TICK_OFFSET), 28800);
    assert_eq!(read_i32(&players[0], MP_LAST_REFRESH_TICK_OFFSET), 480);
}

#[test]
fn pk_shootout_during_pending_window_recaptures_and_restores_fresh_pk_rolls() {
    let (uid, seed) = (2001000183, 0x0B50_0183);
    let mut players = vec![make_pk_player(uid)];
    let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
    let p_key = first_player_key(&m, seed, &players);
    let mut cfg = overload_on_cfg(uid);

    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };

    mark_refresh_pending_raw(&mut players[0]);
    set_tick(&mut m, 2);
    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };
    let pending_snap = snapshot_at(p_key).expect("snapshot retained during pending");
    assert_eq!(
        (pending_snap.orig_flair_rolled, pending_snap.orig_drib_rolled, pending_snap.orig_salt),
        (8, 3, 10000)
    );
    assert_eq!(pending_snap.last_refresh_tick, 480);

    write_pk_shootout_refresh(&mut players[0], 28800);
    set_tick(&mut m, 3);
    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };
    let pk_snap = snapshot_at(p_key).expect("snapshot updated on PK roll");
    assert_eq!(
        (pk_snap.orig_flair_rolled, pk_snap.orig_drib_rolled, pk_snap.orig_ft_rolled, pk_snap.orig_salt),
        (41, 19, 12, 77777)
    );
    assert_eq!(pk_snap.last_t3_roll_tick, 28800);
    assert_eq!(pk_snap.last_refresh_tick, 480);

    cfg.mode = HeroMode::Off;
    set_tick(&mut m, 4);
    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };
    assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 41);
    assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 19);
    assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 12);
    assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 77777);
    assert_eq!(read_i32(&players[0], T3_ROLL_TICK_OFFSET), 28800);
    assert_eq!(read_i32(&players[0], MP_LAST_REFRESH_TICK_OFFSET), MP_REFRESH_PENDING_TICK);
}

#[test]
fn pk_shootout_during_pending_window_then_immediate_off_preserves_fresh_pk_rolls() {
    let (uid, seed) = (2001000184, 0x0B50_0184);
    let mut players = vec![make_pk_player(uid)];
    set_on_ball(&mut players[0], true);
    let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
    let mut cfg = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    let mut entry = HeroPlayerEntry::new(uid, HeroPresetKind::Overload);
    entry.rare_prob_override = Some(100);
    cfg.players.push(entry);

    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };
    mark_refresh_pending_raw(&mut players[0]);
    write_pk_shootout_refresh(&mut players[0], 28800);

    cfg.mode = HeroMode::Off;
    set_tick(&mut m, 2);
    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };
    assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 41);
    assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 19);
    assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 12);
    assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 77777);
    assert_eq!(read_i32(&players[0], T3_ROLL_TICK_OFFSET), 28800);
    assert_eq!(read_i32(&players[0], MP_LAST_REFRESH_TICK_OFFSET), MP_REFRESH_PENDING_TICK);
}

#[test]
fn pending_window_does_not_shift_flair_band_hash_epoch_on_hot_reload() {
    let mut expected_pick = None;
    let mut found_divergent_uid = None;
    for uid in 2001000200u32..2001000260 {
        let h_real = splitmix64(((0x0B50_0185u64) << 32) ^ ((480u64) << 16) ^ (uid as u64) ^ 0xF1A1_0001);
        let h_pend = splitmix64(
            ((0x0B50_0185u64) << 32)
                ^ (((MP_REFRESH_PENDING_TICK as u32) as u64) << 16)
                ^ (uid as u64)
                ^ 0xF1A1_0001,
        );
        let p_real = 85 + (h_real % 16) as i32;
        let p_pend = 85 + (h_pend % 16) as i32;
        if p_real != p_pend {
            found_divergent_uid = Some(uid);
            expected_pick = Some(p_real);
            break;
        }
    }
    let uid = found_divergent_uid.expect("divergent uid exists");
    let expected = expected_pick.unwrap();
    let seed = 0x0B50_0185;
    let mut players = vec![make_pk_player(uid)];
    let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
    let mut cfg = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    cfg.players.push(HeroPlayerEntry::new(uid, HeroPresetKind::Steady));
    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };

    mark_refresh_pending_raw(&mut players[0]);
    cfg.players[0].preset = HeroPresetKind::Showman;
    set_tick(&mut m, 2);
    let _ = unsafe { apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None) };

    assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), expected);
}

#[test]
fn restore_never_writes_t3_roll_tick_offset() {
    for (i, t3_tick) in [480, 28800, -1000].into_iter().enumerate() {
        let uid = 2001000190 + i as u32;
        let seed = 0x0B50_0190 + i as u32;
        let mut players = vec![make_pk_player(uid)];
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let mut cfg = overload_on_cfg(uid);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        set_t3_roll_tick(&mut players[0], t3_tick);
        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_LAST_T3_ROLL_TICK_OFFSET), t3_tick);
        assert_eq!(read_i32(&players[0], MP_LAST_REFRESH_TICK_OFFSET), 480);
    }
}

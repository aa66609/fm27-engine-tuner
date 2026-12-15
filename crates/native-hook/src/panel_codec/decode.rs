use std::collections::BTreeMap;

use fm27_tuner_core::{
    ALLOWED_HERO_PPM_MASK, HeroArchetype, HeroConfig, HeroFileOp, HeroMode, HeroPlayerEntry,
    HeroPresetKind, HeroPresetSpec, HeroSaltLockMode,
};

use crate::panel_json::{JsonVal, parse_json};

pub fn decode_apply_op(json_str: &str) -> Result<(HeroFileOp, HeroMode), String> {
    let root = parse_json(json_str)?;
    let obj = root
        .as_obj()
        .ok_or_else(|| "request must be a JSON object".to_string())?;
    let create_mode = match obj.get("create_mode") {
        None | Some(JsonVal::Null) => HeroMode::Observe,
        Some(v) => v
            .as_str()
            .and_then(HeroMode::parse_token)
            .ok_or_else(|| "invalid create_mode".to_string())?,
    };
    let op_name = req_str(obj, "op")?;
    let op = match op_name {
        "set_mode" => {
            let mode = HeroMode::parse_token(req_str(obj, "mode")?)
                .ok_or_else(|| "invalid mode".to_string())?;
            HeroFileOp::SetMode(mode)
        }
        "remove" => HeroFileOp::Remove {
            uid: req_u32(obj, "uid")?,
        },
        "set_preset" => {
            let uid = req_u32(obj, "uid")?;
            let preset = HeroPresetKind::parse_token(req_str(obj, "preset")?)
                .ok_or_else(|| "invalid preset".to_string())?;
            let note = opt_string(obj, "note")?;
            HeroFileOp::SetPreset { uid, preset, note }
        }
        _ => return Err(format!("unknown op '{op_name}'")),
    };
    Ok((op, create_mode))
}

pub fn decode_hero_config(json_str: &str) -> Result<HeroConfig, String> {
    let root = parse_json(json_str)?;
    let obj = root
        .as_obj()
        .ok_or_else(|| "config must be a JSON object".to_string())?;
    let mode = HeroMode::parse_token(req_str(obj, "mode")?)
        .ok_or_else(|| "invalid mode".to_string())?;
    let steady = decode_preset_opt(obj.get("steady"), HeroPresetSpec::DEFAULT_STEADY)?;
    let showman = decode_preset_opt(obj.get("showman"), HeroPresetSpec::DEFAULT_SHOWMAN)?;
    let overload = decode_preset_opt(obj.get("overload"), HeroPresetSpec::DEFAULT_OVERLOAD)?;
    let arr = obj
        .get("players")
        .and_then(JsonVal::as_arr)
        .ok_or_else(|| "players must be a JSON array".to_string())?;
    let mut players = Vec::with_capacity(arr.len());
    for item in arr {
        players.push(decode_player(item)?);
    }
    Ok(HeroConfig {
        mode,
        steady,
        showman,
        overload,
        players,
    })
}

fn decode_preset_opt(
    val: Option<&JsonVal>,
    default: HeroPresetSpec,
) -> Result<HeroPresetSpec, String> {
    let Some(v) = val else {
        return Ok(default);
    };
    if v.is_null() {
        return Ok(default);
    }
    let obj = v
        .as_obj()
        .ok_or_else(|| "preset spec must be an object".to_string())?;
    Ok(HeroPresetSpec {
        raw_flair_floor: req_u8(obj, "raw_flair_floor")?,
        flair_rolled_min: req_i32(obj, "flair_rolled_min")?,
        flair_rolled_max: req_i32(obj, "flair_rolled_max")?,
        drib_rolled_floor: req_i32(obj, "drib_rolled_floor")?,
        ft_rolled_floor: req_i32(obj, "ft_rolled_floor")?,
        salt_lock: HeroSaltLockMode::parse_token(req_str(obj, "salt_lock")?)
            .ok_or_else(|| "invalid salt_lock".to_string())?,
        rare_prob_pct: req_u8(obj, "rare_prob_pct")?,
        zone_mask: req_u8(obj, "zone_mask")?,
        ppm_mask: validate_ppm_mask(req_u64(obj, "ppm_mask")?)?,
    })
}

fn decode_player(val: &JsonVal) -> Result<HeroPlayerEntry, String> {
    let obj = val
        .as_obj()
        .ok_or_else(|| "player entry must be an object".to_string())?;
    let uid = req_u32(obj, "uid")?;
    let preset = HeroPresetKind::parse_token(req_str(obj, "preset")?)
        .ok_or_else(|| "invalid player preset".to_string())?;
    let archetype = match obj.get("archetype") {
        None | Some(JsonVal::Null) => HeroArchetype::Default,
        Some(v) => v
            .as_str()
            .and_then(HeroArchetype::parse_token)
            .ok_or_else(|| "invalid archetype".to_string())?,
    };
    let allow_gk = opt_bool(obj, "allow_gk")?.unwrap_or(false);
    let carry = opt_bool(obj, "carry")?.unwrap_or(false);
    let flair_band_override = decode_band_opt(obj.get("flair_band_override"))?;
    let salt_lock_override = match obj.get("salt_lock_override") {
        None | Some(JsonVal::Null) => None,
        Some(v) => Some(
            v.as_str()
                .and_then(HeroSaltLockMode::parse_token)
                .ok_or_else(|| "invalid salt_lock_override".to_string())?,
        ),
    };
    let note = opt_string(obj, "note")?;
    Ok(HeroPlayerEntry {
        uid,
        preset,
        archetype,
        allow_gk,
        carry,
        raw_flair_override: opt_u8(obj, "raw_flair_override")?,
        flair_band_override,
        drib_floor_override: opt_i32(obj, "drib_floor_override")?,
        ft_floor_override: opt_i32(obj, "ft_floor_override")?,
        salt_lock_override,
        rare_prob_override: opt_u8(obj, "rare_prob_override")?,
        zone_mask_override: opt_u8(obj, "zone_mask_override")?,
        ppm_override: opt_u64(obj, "ppm_override")?.map(validate_ppm_mask).transpose()?,
        note,
    })
}

fn validate_ppm_mask(mask: u64) -> Result<u64, String> {
    if (mask & !ALLOWED_HERO_PPM_MASK) != 0 {
        return Err("ppm mask contains unsupported trait bits".to_string());
    }
    Ok(mask)
}

fn decode_band_opt(val: Option<&JsonVal>) -> Result<Option<(i32, i32)>, String> {
    let Some(v) = val else {
        return Ok(None);
    };
    if v.is_null() {
        return Ok(None);
    }
    let pair = v
        .as_arr()
        .ok_or_else(|| "flair_band_override must be [min, max]".to_string())?;
    if pair.len() != 2 {
        return Err("flair_band_override must have 2 elements".to_string());
    }
    let lo = i32::try_from(pair[0].as_i64().ok_or("invalid flair_min")?)
        .map_err(|_| "flair_min out of i32 range")?;
    let hi = i32::try_from(pair[1].as_i64().ok_or("invalid flair_max")?)
        .map_err(|_| "flair_max out of i32 range")?;
    Ok(Some((lo, hi)))
}

fn req_str<'a>(obj: &'a BTreeMap<String, JsonVal>, k: &str) -> Result<&'a str, String> {
    obj.get(k)
        .and_then(JsonVal::as_str)
        .ok_or_else(|| format!("missing or non-string field '{k}'"))
}

fn opt_string(obj: &BTreeMap<String, JsonVal>, k: &str) -> Result<Option<String>, String> {
    match obj.get(k) {
        None | Some(JsonVal::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(str::to_string)
            .map(Some)
            .ok_or_else(|| format!("field '{k}' must be string or null")),
    }
}

fn req_u64(obj: &BTreeMap<String, JsonVal>, k: &str) -> Result<u64, String> {
    obj.get(k)
        .and_then(JsonVal::as_u64)
        .ok_or_else(|| format!("missing or non-u64 field '{k}'"))
}

fn req_u32(obj: &BTreeMap<String, JsonVal>, k: &str) -> Result<u32, String> {
    u32::try_from(req_u64(obj, k)?).map_err(|_| format!("field '{k}' out of u32 range"))
}

fn req_u8(obj: &BTreeMap<String, JsonVal>, k: &str) -> Result<u8, String> {
    u8::try_from(req_u64(obj, k)?).map_err(|_| format!("field '{k}' out of u8 range"))
}

fn req_i32(obj: &BTreeMap<String, JsonVal>, k: &str) -> Result<i32, String> {
    let n = obj
        .get(k)
        .and_then(JsonVal::as_i64)
        .ok_or_else(|| format!("missing or non-i32 field '{k}'"))?;
    i32::try_from(n).map_err(|_| format!("field '{k}' out of i32 range"))
}

fn opt_bool(obj: &BTreeMap<String, JsonVal>, k: &str) -> Result<Option<bool>, String> {
    match obj.get(k) {
        None | Some(JsonVal::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("field '{k}' must be bool")),
    }
}

fn opt_u8(obj: &BTreeMap<String, JsonVal>, k: &str) -> Result<Option<u8>, String> {
    match obj.get(k) {
        None | Some(JsonVal::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| format!("field '{k}' must be u8")),
    }
}

fn opt_i32(obj: &BTreeMap<String, JsonVal>, k: &str) -> Result<Option<i32>, String> {
    match obj.get(k) {
        None | Some(JsonVal::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| format!("field '{k}' must be i32")),
    }
}

fn opt_u64(obj: &BTreeMap<String, JsonVal>, k: &str) -> Result<Option<u64>, String> {
    match obj.get(k) {
        None | Some(JsonVal::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("field '{k}' must be u64")),
    }
}

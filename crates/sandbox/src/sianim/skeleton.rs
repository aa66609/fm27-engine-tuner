//! FM27 `player_{m,f}.json` 86-bone skeleton loader and `kick*.json` schema definitions.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// World-space bind transform for one skeleton bone in `sianim` Z-up space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoneTransform {
    pub position: [f64; 3],
    pub rotation: [f64; 4],
}

/// One bone entry in `skeletons/{male,female}/player_{m,f}.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneDef {
    pub name: String,
    pub parent_index: i32,
    pub bind_transform: BoneTransform,
}

/// Attachment specification for a named ball contact node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BallContactNode {
    pub attach_bone_id: u32,
    pub position_offset: [f64; 3],
    #[serde(default)]
    pub skeleton_part: Option<i32>,
    #[serde(default)]
    pub skeleton_side: Option<i32>,
}

/// Parsed 86-bone `player_m.json` / `player_f.json` skeleton data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkeletonData {
    pub bones: Vec<BoneDef>,
    pub bind_keys: Vec<Vec<f64>>,
    #[serde(default)]
    pub ball_contact_nodes: BTreeMap<String, BallContactNode>,
    #[serde(default)]
    pub height: Option<f64>,
}

/// One weighted feature entry inside a `sianim` Motion-Matching schema JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureWeight {
    pub name: String,
    pub weight: f64,
}

const fn default_inf_threshold() -> f64 {
    f64::INFINITY
}

/// Motion-Matching cost threshold and 16-D feature weights (`schemas/kick*.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaDef {
    #[serde(default = "default_inf_threshold")]
    pub fallback_cost_threshold: f64,
    pub features: Vec<FeatureWeight>,
}

const FEATURE_NAMES: [&str; 16] = [
    "Ball Height",
    "Ball Incoming Speed",
    "Ball Incoming Direction",
    "Ball Outgoing Speed",
    "Ball Outgoing Direction",
    "Ball Outgoing Elevation",
    "Ball Outgoing Side Spin",
    "Root Position Distance",
    "Root Position Direction",
    "Root Orientation",
    "Root Incoming Speed",
    "Root Incoming Direction",
    "Root Incoming Angular Speed",
    "Root Outgoing Speed",
    "Root Outgoing Direction",
    "Root Outgoing Angular Speed",
];

const VANILLA_KICK_WEIGHTS: [f64; 16] = [
    4.004509925842285,
    0.6977452635765076,
    0.1102403774857521,
    7.455780506134033,
    0.4416007697582245,
    0.015014784410595894,
    0.005947127006947994,
    0.1326112300157547,
    0.984968364238739,
    0.2174542248249054,
    0.1393296718597412,
    0.5815474390983582,
    0.24747037887573243,
    0.13405251502990724,
    0.5578271746635437,
    0.27390071749687197,
];

const VANILLA_RABONA_WEIGHTS: [f64; 16] = [
    8.409603118896485,
    0.13140004873275758,
    0.02395959571003914,
    0.9344003200531006,
    0.014554083347320557,
    0.23360008001327516,
    0.014600005000829697,
    1.4600005149841309,
    3.0618767738342287,
    0.05840002000331879,
    0.23360008001327516,
    0.46977275609970095,
    0.20133987069129945,
    0.23360008001327516,
    0.4332464337348938,
    0.08604580163955689,
];

const VANILLA_OVERHEAD_WEIGHTS: [f64; 16] = [
    0.8554627299308777,
    0.0,
    0.0,
    0.10037007927894592,
    0.03386896103620529,
    0.003356226719915867,
    0.033002208918333057,
    0.014165333472192288,
    6.827765941619873,
    0.13200883567333222,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
];

const VANILLA_BASIC_WEIGHTS: [f64; 16] = [
    0.03167971968650818,
    0.2505749464035034,
    0.0525207631289959,
    3.891878604888916,
    2.345592260360718,
    0.003710787510499358,
    0.17078296840190888,
    0.3393210470676422,
    2.685210466384888,
    0.6831318736076355,
    0.2505885660648346,
    1.2155892848968506,
    0.2768166661262512,
    0.3672220706939697,
    1.7570664882659913,
    1.6783133745193482,
];

const VANILLA_FLAIR_WEIGHTS: [f64; 16] = [
    0.09076937288045883,
    0.1564653515815735,
    0.1523655205965042,
    0.4354863464832306,
    1.545046329498291,
    0.006110936868935824,
    0.11964081227779389,
    0.15993349254131318,
    6.514301776885986,
    0.47856324911117556,
    0.3131537437438965,
    1.6450623273849488,
    1.192123532295227,
    0.04111265018582344,
    1.6446337699890137,
    1.5052299499511719,
];

const VANILLA_RARE_WEIGHTS: [f64; 16] = [
    0.09719925373792649,
    0.144098162651062,
    0.09328889101743698,
    0.3901378810405731,
    0.9147803783416748,
    0.10314817726612091,
    0.07650022208690644,
    0.1687437891960144,
    9.806526184082032,
    0.30600088834762576,
    0.15863217413425446,
    1.2259635925292969,
    0.4388277530670166,
    0.05952644720673561,
    1.4047539234161378,
    0.6118723750114441,
];

fn build_schema(weights: &[f64; 16], fallback_cost_threshold: f64) -> SchemaDef {
    SchemaDef {
        fallback_cost_threshold,
        features: FEATURE_NAMES
            .iter()
            .zip(weights.iter())
            .map(|(&name, &weight)| FeatureWeight {
                name: name.to_string(),
                weight,
            })
            .collect(),
    }
}

/// Returns the verified FM27 `27.2.0` built-in vanilla schema for actions `1..=6`.
pub fn builtin_vanilla_schema(action_id: u32) -> Option<SchemaDef> {
    match action_id {
        1 => Some(build_schema(&VANILLA_KICK_WEIGHTS, f64::INFINITY)),
        2 => Some(build_schema(&VANILLA_RABONA_WEIGHTS, f64::INFINITY)),
        3 => Some(build_schema(&VANILLA_OVERHEAD_WEIGHTS, f64::INFINITY)),
        4 => Some(build_schema(&VANILLA_BASIC_WEIGHTS, 150.0)),
        5 => Some(build_schema(&VANILLA_FLAIR_WEIGHTS, 150.0)),
        6 => Some(build_schema(&VANILLA_RARE_WEIGHTS, 150.0)),
        _ => None,
    }
}

/// Loads a `player_m.json` or `player_f.json` skeleton file from disk.
pub fn load_skeleton_file(path: &Path) -> Result<SkeletonData> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read skeleton file {}", path.display()))?;
    serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse skeleton JSON {}", path.display()))
}

/// Loads one `schemas/kick*.json` file from disk.
pub fn load_schema_file(path: &Path) -> Result<SchemaDef> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read schema file {}", path.display()))?;
    serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse schema JSON {}", path.display()))
}

/// Loads vanilla schemas for actions `1..=6`.
/// Actions `1..=3` read `kick{,_rabona,_overhead}.json` with built-in fallbacks;
/// actions `4..=6` always return verified `27.2.0` built-in vanilla baselines so patched live files never contaminate vanilla evaluation.
pub fn load_vanilla_schemas(sianim_dir: Option<&Path>) -> BTreeMap<u32, SchemaDef> {
    let mut out = BTreeMap::new();
    for (aid, fname) in [
        (1u32, "kick.json"),
        (2u32, "kick_rabona.json"),
        (3u32, "kick_overhead.json"),
    ] {
        let loaded = sianim_dir
            .map(|dir| dir.join("schemas").join(fname))
            .and_then(|p| load_schema_file(&p).ok());
        if let Some(schema) = loaded.or_else(|| builtin_vanilla_schema(aid)) {
            out.insert(aid, schema);
        }
    }
    for aid in [4u32, 5, 6] {
        if let Some(schema) = builtin_vanilla_schema(aid) {
            out.insert(aid, schema);
        }
    }
    out
}

/// Merges `ball_contact_nodes` across male and female skeletons so both resolve all 21 nodes.
pub fn merge_contact_nodes(male: &mut SkeletonData, female: &mut SkeletonData) {
    let mut merged_male = female.ball_contact_nodes.clone();
    for (k, v) in &male.ball_contact_nodes {
        merged_male.insert(k.clone(), v.clone());
    }
    let mut merged_female = male.ball_contact_nodes.clone();
    for (k, v) in &female.ball_contact_nodes {
        merged_female.insert(k.clone(), v.clone());
    }
    male.ball_contact_nodes = merged_male;
    female.ball_contact_nodes = merged_female;
}

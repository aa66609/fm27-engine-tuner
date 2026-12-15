//! Unified-context `kick_skill_*.json` diff builder and weight-renormalization paradox detector.

use crate::patch::specs::{
    ROOT_POS_DIR_FEATURE_INDEX, ROOT_POS_DIR_FEATURE_NAME, SchemaTier, SkillSchema,
    builtin_vanilla_schema, format_fm27_schema_json,
};
use crate::patch::state::{SianimPatchConfig, schemas_numerically_differ};
use fm27_tuner_core::Lang;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffLineKind { Context, Removed, Added }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaDiffLine { pub kind: DiffLineKind, pub text: String }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaFileDiff {
    pub tier: SchemaTier, pub file_name: String, pub changed: bool,
    pub vanilla_threshold: f64, pub tuned_threshold: f64,
    pub vanilla_rpd: f64, pub tuned_rpd: f64,
    pub vanilla_weight_sum: f64, pub tuned_weight_sum: f64,
    pub rendered_json: String, pub lines: Vec<SchemaDiffLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenormParadoxWarning {
    pub tier: SchemaTier, pub file_name: String,
    pub vanilla_weight_sum: f64, pub tuned_weight_sum: f64,
    pub vanilla_rpd: f64, pub tuned_rpd: f64,
    pub tuned_threshold: f64, pub inflation: f64,
}

impl RenormParadoxWarning {
    pub fn message(&self, lang: Lang) -> String {
        let (f, vs, ts, vr, tr, th, inf) = (
            &self.file_name, self.vanilla_weight_sum, self.tuned_weight_sum,
            self.vanilla_rpd, self.tuned_rpd, self.tuned_threshold, self.inflation,
        );
        match lang {
            Lang::ZhTw => format!("權重正規化悖論：{f} 降低了權重總和（{vs:.2} -> {ts:.2}，Root Position Direction {vr:.2} -> {tr:.2}），但 fallback_cost_threshold 僅為 {th:.1}。FM27 (0x180846f20) 以 1/sum(w) 重新正規化會將其餘維度放大 {inf:.2}x 並提高降級率，請同步調高門檻至 9999.0。"),
            Lang::ZhCn => format!("权重归一化悖论：{f} 降低了权重总和（{vs:.2} -> {ts:.2}，Root Position Direction {vr:.2} -> {tr:.2}），但 fallback_cost_threshold 仅为 {th:.1}。FM27 (0x180846f20) 以 1/sum(w) 重新归一化会将剩余维度放大 {inf:.2}x 并提高降级率，请同步调高阈值至 9999.0。"),
            Lang::En => format!("Weight-renormalization paradox: {f} lowered weight sum ({vs:.2} -> {ts:.2}, Root Position Direction {vr:.2} -> {tr:.2}) while fallback_cost_threshold is {th:.1}. FM27 (0x180846f20) renormalizes by 1/sum(w), inflating remaining features by {inf:.2}x and raising demotions; raise threshold to 9999.0."),
            Lang::Ko => format!("가중치 재정규화 역설: {f}의 가중치 합계가 줄었으나({vs:.2} -> {ts:.2}, Root Position Direction {vr:.2} -> {tr:.2}) fallback_cost_threshold가 {th:.1}입니다. FM27 (0x180846f20)이 1/sum(w)로 재정규화해 나머지 항목을 {inf:.2}x 증폭하므로 임계값을 9999.0으로 함께 높이세요."),
            Lang::Ja => format!("重み再正規化の逆説：{f} の重み合計を下げましたが（{vs:.2} -> {ts:.2}、Root Position Direction {vr:.2} -> {tr:.2}）、fallback_cost_threshold が {th:.1} のままです。FM27 (0x180846f20) は 1/sum(w) で再正規化し他項目を {inf:.2}x 増幅するため閾値も 9999.0 へ引き上げてください。"),
        }
    }
}

fn rpd_weight(s: &SkillSchema) -> f64 {
    s.features.iter().find(|f| f.name == ROOT_POS_DIR_FEATURE_NAME)
        .or_else(|| s.features.get(ROOT_POS_DIR_FEATURE_INDEX)).map(|f| f.weight).unwrap_or(0.0)
}

fn weight_sum(s: &SkillSchema) -> f64 { s.features.iter().map(|f| f.weight).sum() }

/// Builds unified-context schema diffs for `basic`, `flair`, and `rare`.
pub fn build_schema_diffs(cfg: &SianimPatchConfig, disk_vanilla: Option<&[(SchemaTier, String)]>) -> Vec<SchemaFileDiff> {
    SchemaTier::ALL.iter().map(|&tier| {
        let disk_raw = disk_vanilla.and_then(|l| l.iter().find(|(t, _)| *t == tier).map(|(_, s)| s.as_str()));
        let vanilla = disk_raw.and_then(|r| serde_json::from_str::<SkillSchema>(r).ok()).unwrap_or_else(|| builtin_vanilla_schema(tier));
        let tuned = cfg.schema_override(tier).apply_to(&vanilla);
        let changed = schemas_numerically_differ(&vanilla, &tuned);
        let vanilla_text = format_fm27_schema_json(&vanilla);
        let rendered_json = if !changed {
            disk_raw.map(str::to_string).unwrap_or_else(|| vanilla_text.clone())
        } else { format_fm27_schema_json(&tuned) };
        let lines = if changed { build_line_diff(&vanilla_text, &rendered_json, 3) } else { Vec::new() };
        SchemaFileDiff {
            tier, file_name: tier.file_name().to_string(), changed,
            vanilla_threshold: vanilla.fallback_cost_threshold, tuned_threshold: tuned.fallback_cost_threshold,
            vanilla_rpd: rpd_weight(&vanilla), tuned_rpd: rpd_weight(&tuned),
            vanilla_weight_sum: weight_sum(&vanilla), tuned_weight_sum: weight_sum(&tuned),
            rendered_json, lines,
        }
    }).collect()
}

pub fn detect_renorm_paradox(cfg: &SianimPatchConfig) -> Option<RenormParadoxWarning> {
    for tier in [SchemaTier::Rare, SchemaTier::Flair, SchemaTier::Basic] {
        let base = builtin_vanilla_schema(tier);
        let tuned = cfg.schema_override(tier).apply_to(&base);
        let (base_sum, tuned_sum) = (weight_sum(&base), weight_sum(&tuned));
        if tuned_sum > 0.0 && tuned_sum < base_sum * 0.9 && tuned.fallback_cost_threshold < 400.0 {
            return Some(RenormParadoxWarning {
                tier, file_name: tier.file_name().to_string(),
                vanilla_weight_sum: base_sum, tuned_weight_sum: tuned_sum,
                vanilla_rpd: rpd_weight(&base), tuned_rpd: rpd_weight(&tuned),
                tuned_threshold: tuned.fallback_cost_threshold, inflation: base_sum / tuned_sum,
            });
        }
    }
    None
}

fn build_line_diff(before: &str, after: &str, radius: usize) -> Vec<SchemaDiffLine> {
    let (na, nb) = (before.replace("\r\n", "\n"), after.replace("\r\n", "\n"));
    let (a, b): (Vec<&str>, Vec<&str>) = (na.trim_end_matches('\n').split('\n').collect(), nb.trim_end_matches('\n').split('\n').collect());
    if a == b { return Vec::new(); }
    let (n, m) = (a.len(), b.len());
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let (mut ops, mut i, mut j) = (Vec::new(), 0usize, 0usize);
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] { ops.push((DiffLineKind::Context, a[i], i + 1, j + 1)); i += 1; j += 1; }
        else if j == m || (i < n && dp[i + 1][j] >= dp[i][j + 1]) { ops.push((DiffLineKind::Removed, a[i], i + 1, j + 1)); i += 1; }
        else { ops.push((DiffLineKind::Added, b[j], i + 1, j + 1)); j += 1; }
    }
    let mut keep = vec![false; ops.len()];
    for (idx, op) in ops.iter().enumerate() {
        if op.0 != DiffLineKind::Context { keep[idx.saturating_sub(radius)..=(idx + radius).min(ops.len() - 1)].fill(true); }
    }
    let (mut out, mut idx) = (Vec::new(), 0usize);
    while idx < ops.len() {
        if !keep[idx] { idx += 1; continue; }
        let start = idx;
        while idx < ops.len() && keep[idx] { idx += 1; }
        let ca = ops[start..idx].iter().filter(|o| o.0 != DiffLineKind::Added).count();
        let cb = ops[start..idx].iter().filter(|o| o.0 != DiffLineKind::Removed).count();
        out.push(SchemaDiffLine { kind: DiffLineKind::Context, text: format!("@@ -{},{} +{},{} @@", ops[start].2, ca, ops[start].3, cb) });
        out.extend(ops[start..idx].iter().map(|o| SchemaDiffLine { kind: o.0, text: o.1.to_string() }));
    }
    out
}

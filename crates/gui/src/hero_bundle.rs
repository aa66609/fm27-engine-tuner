use crate::deploy_text::{self, DeployText};
use crate::hero_text::{self, HeroText};
use fm27_tuner_core::{
    HeroConfig, HeroFileError, HeroFileFingerprint, HeroFileSnapshot, HeroFileState, HeroMode,
    Lang, LeverConfig, StarFlairMode, read_snapshot,
};
use std::fs;
use std::path::Path;

pub const REL_HEROES_IMPORT: &str = "BepInEx/plugins/FM27EngineTuner/heroes.import.cfg";
#[cfg(target_os = "macos")]
pub const FILE_NATIVE_DLL: &str = "libfm27_engine_hook.dylib";
#[cfg(target_os = "windows")]
pub const FILE_NATIVE_DLL: &str = "fm27_engine_hook.dll";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub const FILE_NATIVE_DLL: &str = "libfm27_engine_hook.so";

#[derive(Debug, PartialEq, Eq)]
pub enum HookHeroSupport {
    Supported,
    Missing,
    Unknown,
}

pub fn hook_supports_heroes(plugin_dir: &Path) -> HookHeroSupport {
    let Ok(bytes) = fs::read(plugin_dir.join(FILE_NATIVE_DLL)) else {
        return HookHeroSupport::Unknown;
    };
    match crate::pe_exports::hook_export_names(&bytes) {
        Ok(names) if names.iter().any(|name| name == "fm27_hook_hero_boosts") => {
            HookHeroSupport::Supported
        }
        Ok(_) => HookHeroSupport::Missing,
        Err(_) => HookHeroSupport::Unknown,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ZipHeroes {
    Include(String),
    SkipEmpty,
    SkipInvalid,
    SkipReadFailed,
    SkipNoFolder,
}

impl ZipHeroes {
    pub fn completion(
        &self,
        lang: Lang,
        n: usize,
        kb: u64,
        edits: HeroEditStatus,
        warning: Option<String>,
    ) -> String {
        let built = deploy_text::fill(
            DeployText::ZipBuilt,
            lang,
            &[("n", &n.to_string()), ("kb", &kb.to_string())],
        );
        [Some(built), self.notice(lang), edits.zip_notice(lang), warning]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn notice(&self, lang: Lang) -> Option<String> {
        let key = match self {
            Self::Include(_) => DeployText::ZipHeroesIncluded,
            Self::SkipInvalid => DeployText::ZipHeroesSkippedInvalid,
            Self::SkipReadFailed => DeployText::ZipHeroesReadFailed,
            Self::SkipEmpty | Self::SkipNoFolder => return None,
        };
        Some(deploy_text::fill(key, lang, &[]))
    }
}

type Snapshot = Result<HeroFileSnapshot, HeroFileError>;

pub fn zip_heroes(snapshot: Option<Snapshot>) -> ZipHeroes {
    match snapshot.map(|result| result.map(|snap| snap.state)) {
        None => ZipHeroes::SkipNoFolder,
        Some(Err(_)) => ZipHeroes::SkipReadFailed,
        Some(Ok(HeroFileState::Invalid(_))) => ZipHeroes::SkipInvalid,
        Some(Ok(HeroFileState::Valid(cfg))) if !cfg.players.is_empty() => {
            ZipHeroes::Include(cfg.serialize())
        }
        Some(Ok(HeroFileState::Valid(_) | HeroFileState::Missing)) => ZipHeroes::SkipEmpty,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum DeployHeroesRow {
    NoFolder,
    NoFile,
    Kept { players: usize, mode: HeroMode },
    ChangedSinceRead { read_at: String },
    Invalid,
    ReadFailed,
}

#[derive(Debug, PartialEq, Eq)]
pub struct NotScopeLimited {
    pub star: Option<StarFlairMode>,
    pub hero: Option<(HeroMode, usize)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HeroActivity {
    Reading,
    Writing,
}

pub struct HeroEditStatus {
    pub activity: Option<HeroActivity>,
    pub has_draft: bool,
}

impl HeroEditStatus {
    fn zip_notice(self, lang: Lang) -> Option<String> {
        let activity = self.activity.map(|job| match job {
            HeroActivity::Reading => DeployText::ZipReading,
            HeroActivity::Writing => DeployText::ZipWriting,
        });
        let draft = self.has_draft.then_some(DeployText::ZipDraft);
        activity.or(draft)?;
        let parts = [activity, draft, Some(DeployText::ZipSavedOnly)];
        Some(
            parts.into_iter()
                .flatten()
                .map(|key| deploy_text::fill(key, lang, &[]))
                .collect::<Vec<_>>()
                .join(" "),
        )
    }
}

#[derive(Debug)]
pub struct DeployHeroes {
    pub row: DeployHeroesRow,
    hero: Option<(HeroMode, usize)>,
    pub warnings: Vec<String>,
    pub match_change_note: String,
    pub hook: HookHeroSupport,
}

impl DeployHeroes {
    pub fn read(
        path: Option<&Path>,
        previous: Option<(&HeroFileFingerprint, String)>,
        lang: Lang,
    ) -> Self {
        let now = path.map(|p| read_snapshot(p, lang));
        let heroes = match &now {
            Some(Ok(HeroFileSnapshot {
                state: HeroFileState::Valid(config),
                ..
            })) => Some(config),
            _ => None,
        };
        Self {
            row: deploy_heroes_row(now.as_ref(), previous),
            hero: heroes
                .filter(|c| c.mode != HeroMode::Off)
                .map(|c| (c.mode, c.players.len())),
            warnings: deploy_hero_warnings(heroes, lang),
            match_change_note: hero_text::fill(HeroText::MatchChangeNote, lang, &[]),
            hook: path
                .and_then(Path::parent)
                .map_or(HookHeroSupport::Unknown, hook_supports_heroes),
        }
    }

    pub fn not_limited(&self, cfg: &LeverConfig) -> Option<NotScopeLimited> {
        let star = cfg.star_flair.is_enabled().then_some(cfg.star_flair.mode);
        let hero = self.hero;
        (star.is_some() || hero.is_some()).then_some(NotScopeLimited { star, hero })
    }
}

pub fn deploy_heroes_row(
    now: Option<&Snapshot>,
    previous: Option<(&HeroFileFingerprint, String)>,
) -> DeployHeroesRow {
    let snapshot = match now {
        None => return DeployHeroesRow::NoFolder,
        Some(Err(_)) => return DeployHeroesRow::ReadFailed,
        Some(Ok(snapshot)) => snapshot,
    };
    match &snapshot.state {
        HeroFileState::Missing => DeployHeroesRow::NoFile,
        HeroFileState::Invalid(_) => DeployHeroesRow::Invalid,
        HeroFileState::Valid(config) => {
            if let Some((fingerprint, read_at)) = previous
                && fingerprint != &snapshot.fingerprint
            {
                return DeployHeroesRow::ChangedSinceRead { read_at };
            }
            DeployHeroesRow::Kept {
                players: config.players.len(),
                mode: config.mode,
            }
        }
    }
}

pub fn deploy_hero_warnings(heroes: Option<&HeroConfig>, lang: Lang) -> Vec<String> {
    let Some(heroes) = heroes else {
        return Vec::new();
    };
    let mut warnings = heroes.validate_lang(lang).warnings;
    warnings.truncate(4);
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle_tests::Fixture;
    use crate::pe_exports::synthetic_pe;

    #[test]
    fn disk_exports_distinguish_supported_old_unreadable_and_missing_plugins() {
        let f = Fixture::new();
        let dll = f.root.join(FILE_NATIVE_DLL);
        let support = || hook_supports_heroes(&f.root);
        assert_eq!(support(), HookHeroSupport::Unknown);
        fs::write(&dll, b"garbage fm27_hook_hero_boosts").unwrap();
        assert_eq!(support(), HookHeroSupport::Unknown);
        fs::write(
            &dll,
            synthetic_pe(&[
                "fm27_hook_start",
                "fm27_hook_players_remapped",
                "fm27_hook_players_skipped_scope",
            ]),
        )
        .unwrap();
        assert_eq!(support(), HookHeroSupport::Missing);
        fs::write(&dll, synthetic_pe(&["fm27_hook_hero_boosts"])).unwrap();
        assert_eq!(support(), HookHeroSupport::Supported);
    }

    #[test]
    fn scope_includes_observe_and_stars_but_hides_both_off() {
        let f = Fixture::new();
        let scope = |cfg: &LeverConfig, heroes: &HeroConfig| {
            f.install(heroes.serialize().as_bytes());
            DeployHeroes::read(Some(&f.heroes), None, Lang::En).not_limited(cfg)
        };
        let mut cfg = LeverConfig::balanced();
        let mut heroes = HeroConfig::parse_strict("hero_mode off\nhero_player 41 steady").unwrap();
        assert_eq!(scope(&cfg, &heroes), None);
        heroes.mode = HeroMode::Observe;
        let observe = scope(&cfg, &heroes).unwrap();
        assert_eq!(observe.hero, Some((HeroMode::Observe, 1)));
        assert_eq!(observe.star, None);
        cfg.star_flair.mode = StarFlairMode::BeyondCap;
        heroes.mode = HeroMode::On;
        let both = scope(&cfg, &heroes).unwrap();
        assert_eq!(both.star, Some(StarFlairMode::BeyondCap));
        assert_eq!(both.hero, Some((HeroMode::On, 1)));
        let no_folder = DeployHeroes::read(None, None, Lang::En);
        assert_eq!(no_folder.not_limited(&cfg).unwrap().hero, None);
    }
}

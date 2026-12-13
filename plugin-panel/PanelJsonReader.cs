#nullable enable

using System;
using System.Collections.Generic;
using System.Text.Json;

namespace FM27EngineTuner.Panel;

public static class PanelJsonReader
{
    public static PanelSnapshotDto ParseSnapshot(string json)
    {
        var dto = new PanelSnapshotDto();
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        dto.Ok = GetBool(root, "ok");
        dto.FingerprintId = GetU64(root, "fingerprint_id");
        dto.HeroPath = GetStr(root, "hero_path") ?? string.Empty;
        dto.State = GetStr(root, "state") ?? (dto.Ok ? "missing" : "error");
        dto.InvalidKind = GetStr(root, "invalid_kind");
        dto.FirstError = GetStr(root, "first_error");
        dto.ErrorKind = GetStr(root, "error_kind");
        dto.Message = GetStr(root, "message");
        if (root.TryGetProperty("config", out var cfgEl) && cfgEl.ValueKind == JsonValueKind.Object)
        {
            dto.Config = ParseHeroConfig(cfgEl);
        }
        return dto;
    }

    public static PanelWriteOutcomeDto ParseWriteOutcome(string json)
    {
        var dto = new PanelWriteOutcomeDto();
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        dto.Ok = GetBool(root, "ok");
        dto.Changed = GetBool(root, "changed");
        dto.Created = GetBool(root, "created");
        dto.Backup = GetStr(root, "backup") ?? "not_needed";
        dto.ErrorKind = GetStr(root, "error_kind");
        dto.InvalidKind = GetStr(root, "invalid_kind");
        dto.FirstError = GetStr(root, "first_error");
        dto.IoStep = GetStr(root, "io_step");
        dto.Message = GetStr(root, "message");
        if (root.TryGetProperty("config", out var cfgEl) && cfgEl.ValueKind == JsonValueKind.Object)
        {
            dto.Config = ParseHeroConfig(cfgEl);
        }
        return dto;
    }

    public static HookStateDto ParseHookState(string json)
    {
        var dto = new HookStateDto();
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        dto.Ok = GetBool(root, "ok");
        dto.Version = GetStr(root, "version") ?? string.Empty;
        dto.ApiVersion = (uint)GetU64(root, "api_version");
        dto.Started = GetBool(root, "started");
        dto.StartCode = GetInt(root, "start_code");
        dto.Disabled = GetBool(root, "disabled");
        dto.HeroPath = GetStr(root, "hero_path");
        if (root.TryGetProperty("hooks", out var hk) && hk.ValueKind == JsonValueKind.Object)
        {
            dto.Vtable20 = GetBool(hk, "vtable20");
            dto.Pressing = GetBool(hk, "pressing");
            dto.Commentary = GetBool(hk, "commentary");
        }
        if (root.TryGetProperty("hero_loaded", out var hl) && hl.ValueKind == JsonValueKind.Object)
        {
            dto.HasHeroLoaded = true;
            dto.HeroLoadedMode = GetStr(hl, "mode") ?? "off";
            dto.HeroLoadedCount = GetInt(hl, "player_count");
            dto.HeroStaleInvalid = GetBool(hl, "stale_invalid");
        }
        if (root.TryGetProperty("star_boost", out var sb) && sb.ValueKind == JsonValueKind.Object)
        {
            dto.HasStarBoost = true;
            dto.StarMode = GetStr(sb, "mode") ?? "off";
            dto.StarModeLabel = GetStr(sb, "mode_label") ?? string.Empty;
            dto.StarEnabled = GetBool(sb, "enabled");
            dto.Scope = GetStr(sb, "scope") ?? "all";
            dto.ScopeLabel = GetStr(sb, "scope_label") ?? string.Empty;
            dto.T1 = ParseStarTier(sb, "t1");
            dto.T2 = ParseStarTier(sb, "t2");
            dto.T3 = ParseStarTier(sb, "t3");
        }
        return dto;
    }

    public static ResolvedTargetsDto ParseResolvedTargets(string json)
    {
        var dto = new ResolvedTargetsDto();
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        dto.Ok = GetBool(root, "ok");
        dto.State = GetStr(root, "state") ?? (dto.Ok ? "missing" : "error");
        dto.Mode = GetStr(root, "mode") ?? "off";
        dto.FirstError = GetStr(root, "first_error");
        dto.Message = GetStr(root, "message");
        if (root.TryGetProperty("players", out var arr) && arr.ValueKind == JsonValueKind.Array)
        {
            foreach (var item in arr.EnumerateArray())
            {
                dto.Players.Add(new ResolvedTargetDto
                {
                    Uid = (uint)GetU64(item, "uid"),
                    Preset = GetStr(item, "preset") ?? "showman",
                    Note = GetStr(item, "note"),
                    CustomCount = GetInt(item, "custom_count"),
                    RawFlairFloor = GetInt(item, "raw_flair_floor"),
                    FlairMin = GetInt(item, "flair_min"),
                    FlairMax = GetInt(item, "flair_max"),
                    ClutchFlairMin = GetInt(item, "clutch_flair_min"),
                    ClutchFlairMax = GetInt(item, "clutch_flair_max"),
                    DribFloor = GetInt(item, "drib_floor"),
                    FtFloor = GetInt(item, "ft_floor"),
                    SaltLock = GetStr(item, "salt_lock") ?? "off",
                    RareProbPct = GetInt(item, "rare_prob_pct"),
                    ClutchRareProbPct = GetInt(item, "clutch_rare_prob_pct"),
                    ZoneMask = GetInt(item, "zone_mask"),
                    AllowGk = GetBool(item, "allow_gk"),
                    Carry = GetBool(item, "carry"),
                });
            }
        }
        return dto;
    }

    public static Dictionary<string, string>? ParseStrings(string json)
    {
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;
        if (!GetBool(root, "ok")) return null;
        if (!root.TryGetProperty("strings", out var dict) || dict.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var result = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var prop in dict.EnumerateObject())
        {
            if (prop.Value.ValueKind == JsonValueKind.String)
            {
                result[prop.Name] = prop.Value.GetString() ?? string.Empty;
            }
        }
        return result;
    }

    private static HookStarTierDto? ParseStarTier(JsonElement parent, string key)
    {
        if (!parent.TryGetProperty(key, out var el) || el.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        return new HookStarTierDto
        {
            Label = GetStr(el, "label") ?? string.Empty,
            Active = GetBool(el, "active"),
            MinCa = GetInt(el, "min_ca"),
            MinReputation = GetInt(el, "min_reputation"),
            FlairFloor = GetInt(el, "flair_floor"),
            LiveEffFlair = GetInt(el, "live_eff_flair"),
        };
    }

    private static HeroConfigDto ParseHeroConfig(JsonElement el)
    {
        var cfg = new HeroConfigDto
        {
            Mode = GetStr(el, "mode") ?? "off",
            Steady = ParseSpec(el, "steady"),
            Showman = ParseSpec(el, "showman"),
            Overload = ParseSpec(el, "overload"),
        };
        if (el.TryGetProperty("players", out var arr) && arr.ValueKind == JsonValueKind.Array)
        {
            foreach (var item in arr.EnumerateArray())
            {
                cfg.Players.Add(ParsePlayer(item));
            }
        }
        return cfg;
    }

    private static HeroPresetSpecDto ParseSpec(JsonElement parent, string key)
    {
        var spec = new HeroPresetSpecDto();
        if (!parent.TryGetProperty(key, out var el) || el.ValueKind != JsonValueKind.Object)
        {
            return spec;
        }
        spec.RawFlairFloor = GetInt(el, "raw_flair_floor");
        spec.FlairRolledMin = GetInt(el, "flair_rolled_min");
        spec.FlairRolledMax = GetInt(el, "flair_rolled_max");
        spec.DribRolledFloor = GetInt(el, "drib_rolled_floor");
        spec.FtRolledFloor = GetInt(el, "ft_rolled_floor");
        spec.SaltLock = GetStr(el, "salt_lock") ?? "off";
        spec.RareProbPct = GetInt(el, "rare_prob_pct");
        spec.ZoneMask = GetInt(el, "zone_mask");
        spec.PpmMask = GetU64(el, "ppm_mask");
        return spec;
    }

    private static HeroPlayerDto ParsePlayer(JsonElement el)
    {
        int? bandMin = null;
        int? bandMax = null;
        if (el.TryGetProperty("flair_band_override", out var band) && band.ValueKind == JsonValueKind.Array)
        {
            int idx = 0;
            foreach (var v in band.EnumerateArray())
            {
                if (idx == 0 && v.TryGetInt32(out int lo)) bandMin = lo;
                else if (idx == 1 && v.TryGetInt32(out int hi)) bandMax = hi;
                idx++;
            }
        }
        return new HeroPlayerDto
        {
            Uid = (uint)GetU64(el, "uid"),
            Preset = GetStr(el, "preset") ?? "showman",
            Archetype = GetStr(el, "archetype") ?? "default",
            AllowGk = GetBool(el, "allow_gk"),
            Carry = GetBool(el, "carry"),
            RawFlairOverride = GetOptInt(el, "raw_flair_override"),
            FlairMinOverride = bandMin,
            FlairMaxOverride = bandMax,
            DribFloorOverride = GetOptInt(el, "drib_floor_override"),
            FtFloorOverride = GetOptInt(el, "ft_floor_override"),
            SaltLockOverride = GetStr(el, "salt_lock_override"),
            RareProbOverride = GetOptInt(el, "rare_prob_override"),
            ZoneMaskOverride = GetOptInt(el, "zone_mask_override"),
            PpmOverride = GetOptU64(el, "ppm_override"),
            Note = GetStr(el, "note"),
        };
    }

    private static bool GetBool(JsonElement el, string name) =>
        el.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.True;

    private static int GetInt(JsonElement el, string name) =>
        el.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out int n) ? n : 0;

    private static int? GetOptInt(JsonElement el, string name) =>
        el.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out int n) ? n : null;

    private static ulong GetU64(JsonElement el, string name) =>
        el.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetUInt64(out ulong n) ? n : 0;

    private static ulong? GetOptU64(JsonElement el, string name) =>
        el.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetUInt64(out ulong n) ? n : null;

    private static string? GetStr(JsonElement el, string name) =>
        el.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;
}

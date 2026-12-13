#nullable enable

using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Text.Json;

namespace FM27EngineTuner.Panel;

public sealed class HeroPresetSpecDto
{
    public int RawFlairFloor { get; set; }
    public int FlairRolledMin { get; set; }
    public int FlairRolledMax { get; set; }
    public int DribRolledFloor { get; set; }
    public int FtRolledFloor { get; set; }
    public string SaltLock { get; set; } = "off";
    public int RareProbPct { get; set; } = 33;
    public int ZoneMask { get; set; }
    public ulong PpmMask { get; set; }

    public HeroPresetSpecDto Clone() => (HeroPresetSpecDto)MemberwiseClone();
}

public sealed class HeroPlayerDto
{
    public uint Uid { get; set; }
    public string Preset { get; set; } = "showman";
    public string Archetype { get; set; } = "default";
    public bool AllowGk { get; set; }
    public bool Carry { get; set; }
    public int? RawFlairOverride { get; set; }
    public int? FlairMinOverride { get; set; }
    public int? FlairMaxOverride { get; set; }
    public int? DribFloorOverride { get; set; }
    public int? FtFloorOverride { get; set; }
    public string? SaltLockOverride { get; set; }
    public int? RareProbOverride { get; set; }
    public int? ZoneMaskOverride { get; set; }
    public ulong? PpmOverride { get; set; }
    public string? Note { get; set; }

    public HeroPlayerDto Clone() => (HeroPlayerDto)MemberwiseClone();

    public int CustomOverrideCount()
    {
        int n = 0;
        if (RawFlairOverride.HasValue) n++;
        if (FlairMinOverride.HasValue && FlairMaxOverride.HasValue) n++;
        if (DribFloorOverride.HasValue) n++;
        if (FtFloorOverride.HasValue) n++;
        if (!string.IsNullOrEmpty(SaltLockOverride)) n++;
        if (RareProbOverride.HasValue) n++;
        if (ZoneMaskOverride.HasValue) n++;
        if (PpmOverride.HasValue) n++;
        if (Carry) n++;
        if (AllowGk) n++;
        if (!string.Equals(Archetype, "default", StringComparison.OrdinalIgnoreCase)) n++;
        return n;
    }
}

public sealed class HeroConfigDto
{
    public string Mode { get; set; } = "off";
    public HeroPresetSpecDto Steady { get; set; } = new();
    public HeroPresetSpecDto Showman { get; set; } = new();
    public HeroPresetSpecDto Overload { get; set; } = new();
    public List<HeroPlayerDto> Players { get; set; } = new();

    public HeroPresetSpecDto SpecFor(string preset) => preset switch
    {
        "steady" => Steady,
        "overload" => Overload,
        _ => Showman,
    };

    public HeroConfigDto Clone()
    {
        var copy = new HeroConfigDto
        {
            Mode = Mode,
            Steady = Steady.Clone(),
            Showman = Showman.Clone(),
            Overload = Overload.Clone(),
        };
        foreach (var p in Players)
        {
            copy.Players.Add(p.Clone());
        }
        return copy;
    }
}

public sealed class PanelSnapshotDto
{
    public bool Ok { get; set; }
    public ulong FingerprintId { get; set; }
    public string HeroPath { get; set; } = string.Empty;
    public string State { get; set; } = "missing";
    public HeroConfigDto? Config { get; set; }
    public string? InvalidKind { get; set; }
    public string? FirstError { get; set; }
    public string? ErrorKind { get; set; }
    public string? Message { get; set; }

    public bool IsUnusable => !Ok || State == "invalid" || State == "error";

    public static bool SameState(PanelSnapshotDto? a, PanelSnapshotDto? b)
    {
        if (ReferenceEquals(a, b)) return true;
        if (a == null || b == null) return false;
        return a.Ok == b.Ok
            && a.State == b.State
            && a.FingerprintId == b.FingerprintId
            && a.FirstError == b.FirstError
            && a.Message == b.Message;
    }
}

public sealed class PanelWriteOutcomeDto
{
    public bool Ok { get; set; }
    public bool Changed { get; set; }
    public bool Created { get; set; }
    public string Backup { get; set; } = "not_needed";
    public HeroConfigDto? Config { get; set; }
    public string? ErrorKind { get; set; }
    public string? InvalidKind { get; set; }
    public string? FirstError { get; set; }
    public string? IoStep { get; set; }
    public string? Message { get; set; }
}

public sealed class HookStarTierDto
{
    public string Label { get; set; } = string.Empty;
    public bool Active { get; set; }
    public int MinCa { get; set; }
    public int MinReputation { get; set; }
    public int FlairFloor { get; set; }
    public int LiveEffFlair { get; set; }
}

public sealed class HookStateDto
{
    public bool Ok { get; set; }
    public string Version { get; set; } = string.Empty;
    public uint ApiVersion { get; set; }
    public bool Started { get; set; }
    public int StartCode { get; set; }
    public bool Disabled { get; set; }
    public bool Vtable20 { get; set; }
    public bool Pressing { get; set; }
    public bool Commentary { get; set; }
    public string? HeroPath { get; set; }
    public bool HasHeroLoaded { get; set; }
    public string HeroLoadedMode { get; set; } = "off";
    public int HeroLoadedCount { get; set; }
    public bool HeroStaleInvalid { get; set; }
    public bool HasStarBoost { get; set; }
    public string StarMode { get; set; } = "off";
    public string StarModeLabel { get; set; } = string.Empty;
    public bool StarEnabled { get; set; }
    public string Scope { get; set; } = "all";
    public string ScopeLabel { get; set; } = string.Empty;
    public HookStarTierDto? T1 { get; set; }
    public HookStarTierDto? T2 { get; set; }
    public HookStarTierDto? T3 { get; set; }

    public bool IsActive => Started && Vtable20;

    public bool MatchesConfig(HeroConfigDto cfg) =>
        HeroLoadedCount == cfg.Players.Count
        && string.Equals(HeroLoadedMode, cfg.Mode, StringComparison.OrdinalIgnoreCase);

    public static bool SameDisplayState(HookStateDto? a, HookStateDto? b)
    {
        if (ReferenceEquals(a, b)) return true;
        if (a == null || b == null) return false;
        return a.Started == b.Started && a.StartCode == b.StartCode && a.Disabled == b.Disabled
            && a.Vtable20 == b.Vtable20 && a.Pressing == b.Pressing && a.Commentary == b.Commentary
            && a.HasHeroLoaded == b.HasHeroLoaded && a.HeroLoadedMode == b.HeroLoadedMode
            && a.HeroLoadedCount == b.HeroLoadedCount && a.HeroStaleInvalid == b.HeroStaleInvalid
            && a.HasStarBoost == b.HasStarBoost && a.StarMode == b.StarMode && a.StarModeLabel == b.StarModeLabel
            && a.StarEnabled == b.StarEnabled && a.Scope == b.Scope && a.ScopeLabel == b.ScopeLabel
            && (a.T1?.Active ?? false) == (b.T1?.Active ?? false)
            && (a.T2?.Active ?? false) == (b.T2?.Active ?? false)
            && (a.T3?.Active ?? false) == (b.T3?.Active ?? false);
    }
}

public sealed class ResolvedTargetDto
{
    public uint Uid { get; set; }
    public string Preset { get; set; } = "showman";
    public string? Note { get; set; }
    public int CustomCount { get; set; }
    public int RawFlairFloor { get; set; }
    public int FlairMin { get; set; }
    public int FlairMax { get; set; }
    public int ClutchFlairMin { get; set; }
    public int ClutchFlairMax { get; set; }
    public int DribFloor { get; set; }
    public int FtFloor { get; set; }
    public string SaltLock { get; set; } = "off";
    public int RareProbPct { get; set; }
    public int ClutchRareProbPct { get; set; }
    public int ZoneMask { get; set; }
    public bool AllowGk { get; set; }
    public bool Carry { get; set; }
}

public sealed class ResolvedTargetsDto
{
    public bool Ok { get; set; }
    public string State { get; set; } = "missing";
    public string Mode { get; set; } = "off";
    public List<ResolvedTargetDto> Players { get; set; } = new();
    public string? FirstError { get; set; }
    public string? Message { get; set; }

    public bool IsUnusable => !Ok || State == "invalid" || State == "error";
}

public sealed class SquadPlayerInfo
{
    public uint Uid { get; set; }
    public string Name { get; set; } = string.Empty;
    public string ShirtName { get; set; } = string.Empty;
    public string SquadNumber { get; set; } = string.Empty;
    public string Position { get; set; } = string.Empty;
    public bool IsGoalkeeper { get; set; }
    public bool IsOtherClub { get; set; }
}

public enum PanelToastKind
{
    Ok,
    Warn,
    Err,
}

public sealed class PanelToast
{
    public PanelToastKind Kind { get; set; }
    public string Title { get; set; } = string.Empty;
    public string Body { get; set; } = string.Empty;
    public string? ActionLabel { get; set; }
    public Action? OnAction { get; set; }
    public double ExpireTime { get; set; }
}

public sealed class PendingWriteConflict
{
    public string PlayerName { get; set; } = string.Empty;
    public string PresetLabel { get; set; } = string.Empty;
    public string OpJson { get; set; } = string.Empty;
    public Action<PanelWriteOutcomeDto>? OnSuccess { get; set; }
    public uint? RemovedUid { get; set; }
}

public static class PanelJsonWriter
{
    public static string EncodeSetMode(string mode, string createMode)
    {
        using var ms = new MemoryStream();
        using (var w = new Utf8JsonWriter(ms))
        {
            w.WriteStartObject();
            w.WriteString("op", "set_mode");
            w.WriteString("mode", mode);
            w.WriteString("create_mode", createMode);
            w.WriteEndObject();
        }
        return Encoding.UTF8.GetString(ms.ToArray());
    }

    public static string EncodeSetPreset(uint uid, string preset, string? note, string createMode)
    {
        using var ms = new MemoryStream();
        using (var w = new Utf8JsonWriter(ms))
        {
            w.WriteStartObject();
            w.WriteString("op", "set_preset");
            w.WriteNumber("uid", uid);
            w.WriteString("preset", preset);
            if (note != null) w.WriteString("note", note);
            w.WriteString("create_mode", createMode);
            w.WriteEndObject();
        }
        return Encoding.UTF8.GetString(ms.ToArray());
    }

    public static string EncodeRemove(uint uid)
    {
        using var ms = new MemoryStream();
        using (var w = new Utf8JsonWriter(ms))
        {
            w.WriteStartObject();
            w.WriteString("op", "remove");
            w.WriteNumber("uid", uid);
            w.WriteEndObject();
        }
        return Encoding.UTF8.GetString(ms.ToArray());
    }

    public static string EncodeHeroConfig(HeroConfigDto cfg)
    {
        using var ms = new MemoryStream();
        using (var w = new Utf8JsonWriter(ms))
        {
            w.WriteStartObject();
            w.WriteString("mode", cfg.Mode);
            WriteSpec(w, "steady", cfg.Steady);
            WriteSpec(w, "showman", cfg.Showman);
            WriteSpec(w, "overload", cfg.Overload);
            w.WriteStartArray("players");
            foreach (var p in cfg.Players) WritePlayer(w, p);
            w.WriteEndArray();
            w.WriteEndObject();
        }
        return Encoding.UTF8.GetString(ms.ToArray());
    }

    private static void WriteSpec(Utf8JsonWriter w, string name, HeroPresetSpecDto s)
    {
        w.WriteStartObject(name);
        w.WriteNumber("raw_flair_floor", s.RawFlairFloor);
        w.WriteNumber("flair_rolled_min", s.FlairRolledMin);
        w.WriteNumber("flair_rolled_max", s.FlairRolledMax);
        w.WriteNumber("drib_rolled_floor", s.DribRolledFloor);
        w.WriteNumber("ft_rolled_floor", s.FtRolledFloor);
        w.WriteString("salt_lock", s.SaltLock);
        w.WriteNumber("rare_prob_pct", s.RareProbPct);
        w.WriteNumber("zone_mask", s.ZoneMask);
        w.WriteNumber("ppm_mask", s.PpmMask);
        w.WriteEndObject();
    }

    private static void WritePlayer(Utf8JsonWriter w, HeroPlayerDto p)
    {
        w.WriteStartObject();
        w.WriteNumber("uid", p.Uid);
        w.WriteString("preset", p.Preset);
        w.WriteString("archetype", p.Archetype);
        w.WriteBoolean("allow_gk", p.AllowGk);
        w.WriteBoolean("carry", p.Carry);
        WriteOptInt(w, "raw_flair_override", p.RawFlairOverride);
        if (p.FlairMinOverride.HasValue && p.FlairMaxOverride.HasValue)
        {
            w.WriteStartArray("flair_band_override");
            w.WriteNumberValue(p.FlairMinOverride.Value);
            w.WriteNumberValue(p.FlairMaxOverride.Value);
            w.WriteEndArray();
        }
        else w.WriteNull("flair_band_override");
        WriteOptInt(w, "drib_floor_override", p.DribFloorOverride);
        WriteOptInt(w, "ft_floor_override", p.FtFloorOverride);
        if (p.SaltLockOverride != null) w.WriteString("salt_lock_override", p.SaltLockOverride);
        else w.WriteNull("salt_lock_override");
        WriteOptInt(w, "rare_prob_override", p.RareProbOverride);
        WriteOptInt(w, "zone_mask_override", p.ZoneMaskOverride);
        if (p.PpmOverride.HasValue) w.WriteNumber("ppm_override", p.PpmOverride.Value);
        else w.WriteNull("ppm_override");
        if (p.Note != null) w.WriteString("note", p.Note);
        else w.WriteNull("note");
        w.WriteEndObject();
    }

    private static void WriteOptInt(Utf8JsonWriter w, string name, int? val)
    {
        if (val.HasValue) w.WriteNumber(name, val.Value);
        else w.WriteNull(name);
    }
}

#nullable enable

using System;

namespace FM27EngineTuner.Panel;

public enum PanelTab
{
    Heroes,
    Pick,
    Compare,
    Settings,
}

public readonly struct StepperSpec
{
    public string Label { get; init; }
    public string Sub { get; init; }
    public int Value { get; init; }
    public int Min { get; init; }
    public int Max { get; init; }
    public int Step { get; init; }
    public bool IsOverridden { get; init; }
    public string LoDesc { get; init; }
    public string HiDesc { get; init; }
    public Action<int> OnSet { get; init; }
    public Action OnReset { get; init; }
    public string Unit { get; init; }
}

public sealed class PanelStateView
{
    public PanelI18n I18n { get; init; } = null!;
    public SquadBinder Squad { get; init; } = null!;
    public HeroConfigDto CurrentConfig { get; init; } = null!;
    public PanelSnapshotDto? Snapshot { get; init; }
    public HookStateDto? HookState { get; init; }
    public ResolvedTargetsDto? Targets { get; init; }
    public bool HasReadApi { get; init; }
    public bool HasWriteApi { get; init; }
    public bool HasResolveApi { get; init; }
    public bool TopbarEntryMounted { get; init; }
    public bool IsSaving { get; init; }
    public bool IsCapturingHotkey { get; init; }
    public string HotkeyText { get; init; } = "F1";
    public bool HotkeyConflict { get; init; }
    public string CreateMode { get; init; } = "observe";
    public string LanguagePref { get; init; } = "auto";
    public string SearchQuery { get; init; } = string.Empty;
    public uint? ArmedRemoveUid { get; init; }
    public uint? EditingUid { get; init; }
    public bool EditDrawerCollapsed { get; init; }
    public HeroPlayerDto? EditDraft { get; init; }
    public HeroPlayerDto? EditBaseline { get; init; }
    public int UnsavedChanges { get; init; }
    public bool FocusSearchNextBuild { get; init; }
}

public sealed class PanelViewActions
{
    public Action<string> SetMode { get; init; } = null!;
    public Action<uint, string, string> SetPreset { get; init; } = null!;
    public Action<uint, string> ClickRemove { get; init; } = null!;
    public Action<uint> ToggleEditPlayer { get; init; } = null!;
    public Action<Action<HeroPlayerDto>> MutateDraft { get; init; } = null!;
    public Action OpenPickTab { get; init; } = null!;
    public Action OpenHeroFolder { get; init; } = null!;
    public Action<uint, string> AddPlayer { get; init; } = null!;
    public Action<string> SetSearchQuery { get; init; } = null!;
    public Action ReloadSquad { get; init; } = null!;
    public Action<string> SetCreateMode { get; init; } = null!;
    public Action BeginHotkeyCapture { get; init; } = null!;
    public Action ResetHotkey { get; init; } = null!;
    public Action<string> SetLanguage { get; init; } = null!;
    public Action<bool> SetSearchFocused { get; init; } = null!;
}

#nullable enable

using System;
using UnityEngine;
using UnityEngine.UIElements;

namespace FM27EngineTuner.Panel;

public sealed class HeroesAndEditViews
{
    private const int MaxSafeFlair = 105;
    internal const ulong HeroPpmPmro = 1UL << 51;

    internal static ulong InheritedPpm(HeroPlayerDto player, HeroPresetSpecDto baseSpec) =>
        string.Equals(player.Archetype, "default", StringComparison.OrdinalIgnoreCase)
            ? baseSpec.PpmMask
            : 0UL;

    internal static bool EffectiveCarry(HeroPlayerDto draft, HeroPresetSpecDto baseSpec) =>
        draft.Carry || (((draft.PpmOverride ?? InheritedPpm(draft, baseSpec)) & HeroPpmPmro) != 0);

    internal static void ApplyCarryIntent(
        HeroPlayerDto draft,
        HeroPlayerDto baseline,
        HeroPresetSpecDto baseSpec,
        bool wantCarry)
    {
        if (wantCarry == EffectiveCarry(baseline, baseSpec))
        {
            draft.Carry = baseline.Carry;
            draft.PpmOverride = baseline.PpmOverride;
        }
        else if (wantCarry)
        {
            draft.Carry = true;
            draft.PpmOverride = baseline.PpmOverride;
        }
        else
        {
            draft.Carry = false;
            ulong inherited = InheritedPpm(baseline, baseSpec);
            draft.PpmOverride = baseline.PpmOverride.HasValue
                ? (baseline.PpmOverride.Value & ~HeroPpmPmro)
                : ((inherited & HeroPpmPmro) != 0 ? (inherited & ~HeroPpmPmro) : null);
        }
    }

    public VisualElement BuildHeroesTab(PanelStateView st, PanelViewActions act)
    {
        var root = new VisualElement();
        PanelI18n i18n = st.I18n;

        if (!st.HasReadApi)
        {
            return BuildNoApiEmpty(i18n, act);
        }
        if (st.Snapshot == null || st.Snapshot.IsUnusable)
        {
            string title = st.Snapshot?.State == "invalid" ? i18n.T("heroes.invalid_title") : i18n.T("toast.io");
            string detail = st.Snapshot?.FirstError ?? st.Snapshot?.Message ?? i18n.T("settings.file_unreadable");
            return BuildInvalidEmpty(i18n, title, detail, act);
        }

        HeroConfigDto cfg = st.CurrentConfig;
        root.Add(PanelStyles.MakeSectionHeader(i18n.T("heroes.mode")));
        root.Add(PanelStyles.MakeSegmentedRow(new[]
        {
            (i18n.T("heroes.mode.off"), cfg.Mode == "off", !st.IsSaving && st.HasWriteApi, (Action)(() => act.SetMode("off"))),
            (i18n.T("heroes.mode.observe"), cfg.Mode == "observe", !st.IsSaving && st.HasWriteApi, (Action)(() => act.SetMode("observe"))),
            (i18n.T("heroes.mode.on"), cfg.Mode == "on", !st.IsSaving && st.HasWriteApi, (Action)(() => act.SetMode("on"))),
        }, false, true));

        var modeDesc = PanelStyles.MakeLabel(i18n.T("heroes.mode.desc"), 12, PanelStyles.Muted, false, true);
        modeDesc.style.marginTop = 6;
        root.Add(modeDesc);

        var scopeRow = new VisualElement();
        scopeRow.style.flexDirection = FlexDirection.Row;
        scopeRow.style.alignItems = Align.Center;
        scopeRow.style.marginTop = 6;
        scopeRow.Add(PanelStyles.MakeChip(i18n.T("heroes.scope"), PanelStyles.Raised, PanelStyles.Muted));
        root.Add(scopeRow);

        if (cfg.Players.Count == 0)
        {
            var addBtn = PanelStyles.MakePillButton(i18n.T("heroes.add_from_squad"), act.OpenPickTab, true);
            root.Add(PanelStyles.MakeEmptyBox("bolt", i18n.T("heroes.empty_title"), i18n.T("heroes.empty_body"), addBtn));
            return root;
        }

        string meta = i18n.TCount("heroes.roster_meta", cfg.Players.Count, ("n", cfg.Players.Count.ToString()));
        Color metaColor = cfg.Players.Count > 5 ? PanelStyles.Warn : PanelStyles.Subtle;
        root.Add(PanelStyles.MakeSectionHeader(i18n.T("heroes.roster"), meta, metaColor));

        foreach (HeroPlayerDto player in cfg.Players)
        {
            root.Add(BuildHeroRow(st, act, player));
            if (st.EditingUid == player.Uid && !st.EditDrawerCollapsed && st.EditDraft != null)
            {
                root.Add(BuildEditPlayerDrawer(st, act, cfg.SpecFor(st.EditDraft.Preset), st.EditDraft));
            }
        }

        var addRow = new VisualElement();
        addRow.style.marginTop = 6;
        addRow.Add(PanelStyles.MakePillButton(i18n.T("heroes.add_from_squad"), act.OpenPickTab, false, false, false, !st.IsSaving && cfg.Players.Count < 64));
        root.Add(addRow);

        root.Add(PanelStyles.MakeSectionHeader(i18n.T("heroes.presets_title"), i18n.T("heroes.flair_cap")));
        AddPresetLegend(root, i18n, "preset.steady", "preset.steady.desc");
        AddPresetLegend(root, i18n, "preset.showman", "preset.showman.desc");
        AddPresetLegend(root, i18n, "preset.overload", "preset.overload.desc");

        return root;
    }

    private static VisualElement BuildHeroRow(PanelStateView st, PanelViewActions act, HeroPlayerDto player)
    {
        PanelI18n i18n = st.I18n;
        bool armed = st.ArmedRemoveUid == player.Uid;
        bool editing = st.EditingUid == player.Uid;
        SquadPlayerInfo? info = st.Squad.FindByUid(player.Uid);
        string displayName = info?.Name ?? (!string.IsNullOrEmpty(player.Note) ? player.Note! : $"#{player.Uid}");
        string numText = !string.IsNullOrEmpty(info?.SquadNumber) ? info!.SquadNumber : "#";
        string posPart = !string.IsNullOrEmpty(info?.Position) ? $"{info!.Position} · " : string.Empty;

        var card = PanelStyles.MakeCard(editing, armed);
        var top = new VisualElement();
        top.style.flexDirection = FlexDirection.Row;
        top.style.alignItems = Align.Center;

        var badge = new VisualElement();
        badge.style.width = 30;
        badge.style.height = 30;
        badge.style.flexShrink = 0;
        badge.style.marginRight = 10;
        badge.style.backgroundColor = new Color(238f / 255f, 244f / 255f, 240f / 255f, 0.10f);
        badge.style.alignItems = Align.Center;
        badge.style.justifyContent = Justify.Center;
        PanelStyles.SetRadius(badge, 8);
        badge.Add(PanelStyles.MakeLabel(numText, 12.5f, PanelStyles.Ink, true));
        top.Add(badge);

        var who = new VisualElement();
        who.style.flexGrow = 1;
        who.style.minWidth = 0;
        who.style.overflow = Overflow.Hidden;
        who.style.marginRight = 8;
        var nameLbl = PanelStyles.MakeLabel(displayName, 13.5f, PanelStyles.Ink, true);
        PanelStyles.ApplyEllipsis(nameLbl);
        who.Add(nameLbl);
        who.Add(PanelStyles.MakeLabel($"{posPart}ID {player.Uid}", 11.5f, PanelStyles.Subtle, false, true));
        top.Add(who);

        int custom = player.CustomOverrideCount();
        if (custom > 0)
        {
            var c = PanelStyles.MakeChip(i18n.TF("edit.overridden_n", ("n", custom.ToString())), PanelStyles.RollSoft, PanelStyles.Roll);
            c.style.marginRight = 6;
            top.Add(c);
        }

        Button rmBtn = armed
            ? PanelStyles.MakePillButton(i18n.T("heroes.remove_confirm"), () => act.ClickRemove(player.Uid, displayName), false, true, true, !st.IsSaving && st.HasWriteApi)
            : PanelStyles.MakeIconButton("×", () => act.ClickRemove(player.Uid, displayName), true, !st.IsSaving && st.HasWriteApi);
        top.Add(rmBtn);
        card.Add(top);

        var bottom = new VisualElement();
        bottom.style.flexDirection = FlexDirection.Row;
        bottom.style.alignItems = Align.Center;
        bottom.style.marginTop = 8;
        bottom.style.paddingLeft = 40;

        bool canEdit = !st.IsSaving && st.HasWriteApi;
        bottom.Add(PanelStyles.MakeSegmentedRow(new[]
        {
            (i18n.T("preset.steady"), player.Preset == "steady", canEdit, (Action)(() => act.SetPreset(player.Uid, displayName, "steady"))),
            (i18n.T("preset.showman"), player.Preset == "showman", canEdit, (Action)(() => act.SetPreset(player.Uid, displayName, "showman"))),
            (i18n.T("preset.overload"), player.Preset == "overload", canEdit, (Action)(() => act.SetPreset(player.Uid, displayName, "overload"))),
        }, true));

        bool canAdjust = canEdit && (st.UnsavedChanges == 0 || editing);
        var adj = PanelStyles.MakePillButton(i18n.T("heroes.adjust"), () => act.ToggleEditPlayer(player.Uid), editing && !st.EditDrawerCollapsed, false, true, canAdjust);
        adj.style.marginLeft = 8;
        bottom.Add(adj);
        card.Add(bottom);

        return card;
    }

    private static VisualElement BuildEditPlayerDrawer(
        PanelStateView st,
        PanelViewActions act,
        HeroPresetSpecDto baseSpec,
        HeroPlayerDto draft)
    {
        PanelI18n i18n = st.I18n;
        var box = PanelStyles.MakeCard(true);
        box.style.marginTop = -2;
        box.style.marginBottom = 8;

        string presetName = i18n.PresetLabel(draft.Preset);
        box.Add(PanelStyles.MakeLabel(i18n.TF("edit.inherit_hint", ("preset", presetName)), 11.5f, PanelStyles.Muted, false, true));

        box.Add(PanelStyles.MakeSectionHeader(i18n.T("edit.section.flair")));
        int lo = draft.FlairMinOverride ?? baseSpec.FlairRolledMin;
        int hi = draft.FlairMaxOverride ?? baseSpec.FlairRolledMax;
        bool bandOver = draft.FlairMinOverride.HasValue && draft.FlairMaxOverride.HasValue;
        bool enabled = !st.IsSaving;
        box.Add(BuildStepperRow(i18n, enabled, new StepperSpec
        {
            Label = i18n.T("edit.flair_band") + " · " + i18n.T("edit.min"),
            Sub = i18n.TF("edit.range_preset", ("range", i18n.T("edit.flair_band.range")), ("v", baseSpec.FlairRolledMin.ToString())),
            Value = lo,
            Min = 0,
            Max = hi,
            Step = 1,
            IsOverridden = bandOver,
            LoDesc = i18n.T("edit.flair_band.lo"),
            HiDesc = i18n.T("edit.flair_band.hi"),
            OnSet = v => act.MutateDraft(d => { d.FlairMinOverride = Math.Clamp(v, 0, hi); d.FlairMaxOverride = hi; }),
            OnReset = () => act.MutateDraft(d => { d.FlairMinOverride = null; d.FlairMaxOverride = null; }),
            Unit = string.Empty,
        }));
        box.Add(BuildStepperRow(i18n, enabled, new StepperSpec
        {
            Label = i18n.T("edit.flair_band") + " · " + i18n.T("edit.max"),
            Sub = i18n.T("edit.cap_note"),
            Value = hi,
            Min = lo,
            Max = MaxSafeFlair,
            Step = 1,
            IsOverridden = bandOver,
            LoDesc = i18n.T("edit.flair_band.lo"),
            HiDesc = i18n.T("edit.flair_band.hi"),
            OnSet = v => act.MutateDraft(d => { d.FlairMinOverride = lo; d.FlairMaxOverride = Math.Clamp(v, lo, MaxSafeFlair); }),
            OnReset = () => act.MutateDraft(d => { d.FlairMinOverride = null; d.FlairMaxOverride = null; }),
            Unit = string.Empty,
        }));

        int rawFlair = draft.RawFlairOverride ?? baseSpec.RawFlairFloor;
        box.Add(BuildStepperRow(i18n, enabled, new StepperSpec
        {
            Label = i18n.T("edit.raw_flair"),
            Sub = i18n.TF("edit.range_preset", ("range", "0–100"), ("v", baseSpec.RawFlairFloor.ToString())),
            Value = rawFlair,
            Min = 0,
            Max = 100,
            Step = 1,
            IsOverridden = draft.RawFlairOverride.HasValue,
            LoDesc = i18n.T("edit.raw_flair.lo"),
            HiDesc = i18n.T("edit.raw_flair.hi"),
            OnSet = v => act.MutateDraft(d => d.RawFlairOverride = Math.Clamp(v, 0, 100)),
            OnReset = () => act.MutateDraft(d => d.RawFlairOverride = null),
            Unit = string.Empty,
        }));

        int drib = draft.DribFloorOverride ?? baseSpec.DribRolledFloor;
        box.Add(BuildStepperRow(i18n, enabled, new StepperSpec
        {
            Label = i18n.T("edit.drib"),
            Sub = i18n.TF("edit.range_preset", ("range", "0–30"), ("v", baseSpec.DribRolledFloor.ToString())),
            Value = drib,
            Min = 0,
            Max = 30,
            Step = 1,
            IsOverridden = draft.DribFloorOverride.HasValue,
            LoDesc = i18n.T("edit.drib.lo"),
            HiDesc = i18n.T("edit.drib.hi"),
            OnSet = v => act.MutateDraft(d => d.DribFloorOverride = Math.Clamp(v, 0, 30)),
            OnReset = () => act.MutateDraft(d => d.DribFloorOverride = null),
            Unit = string.Empty,
        }));

        int ft = draft.FtFloorOverride ?? baseSpec.FtRolledFloor;
        box.Add(BuildStepperRow(i18n, enabled, new StepperSpec
        {
            Label = i18n.T("edit.ft"),
            Sub = i18n.TF("edit.range_preset", ("range", "0–12"), ("v", baseSpec.FtRolledFloor.ToString())),
            Value = ft,
            Min = 0,
            Max = 12,
            Step = 1,
            IsOverridden = draft.FtFloorOverride.HasValue,
            LoDesc = i18n.T("edit.ft.lo"),
            HiDesc = i18n.T("edit.ft.hi"),
            OnSet = v => act.MutateDraft(d => d.FtFloorOverride = Math.Clamp(v, 0, 12)),
            OnReset = () => act.MutateDraft(d => d.FtFloorOverride = null),
            Unit = string.Empty,
        }));

        AddRareAndClutchSection(box, i18n, enabled, act, baseSpec, draft, st.EditBaseline ?? draft);
        return box;
    }

    private static void AddRareAndClutchSection(
        VisualElement box,
        PanelI18n i18n,
        bool enabled,
        PanelViewActions act,
        HeroPresetSpecDto baseSpec,
        HeroPlayerDto draft,
        HeroPlayerDto baseline)
    {
        box.Add(PanelStyles.MakeSectionHeader(i18n.T("edit.section.lock")));
        string salt = draft.SaltLockOverride ?? baseSpec.SaltLock;
        bool saltOn = !string.Equals(salt, "off", StringComparison.OrdinalIgnoreCase);
        var saltRow = new VisualElement();
        saltRow.style.flexDirection = FlexDirection.Row;
        saltRow.style.alignItems = Align.Center;
        saltRow.Add(PanelStyles.MakeSegmentedRow(new[]
        {
            (i18n.T("edit.salt.off"), !saltOn, enabled, (Action)(() => act.MutateDraft(d => d.SaltLockOverride = "off"))),
            (i18n.T("edit.salt.on"), saltOn, enabled, (Action)(() => act.MutateDraft(d => d.SaltLockOverride = "on_ball_mod3"))),
        }, true, true));
        if (draft.SaltLockOverride != null)
        {
            var rst = PanelStyles.MakePillButton(i18n.T("edit.reset_tip"), () => act.MutateDraft(d => d.SaltLockOverride = null), false, false, true, enabled);
            rst.style.marginLeft = 6;
            saltRow.Add(rst);
        }
        box.Add(saltRow);

        int rare = draft.RareProbOverride ?? baseSpec.RareProbPct;
        int zoneMask = draft.ZoneMaskOverride ?? baseSpec.ZoneMask;
        box.Add(BuildStepperRow(i18n, enabled, new StepperSpec
        {
            Label = i18n.T("edit.rare"),
            Sub = i18n.TF("edit.range_preset", ("range", "33–100%"), ("v", baseSpec.RareProbPct + "%")),
            Value = rare,
            Min = 33,
            Max = 100,
            Step = 5,
            IsOverridden = draft.RareProbOverride.HasValue,
            LoDesc = i18n.T("edit.rare.lo"),
            HiDesc = i18n.T("edit.rare.hi"),
            OnSet = v => act.MutateDraft(d => d.RareProbOverride = Math.Clamp(v, 33, 100)),
            OnReset = () => act.MutateDraft(d => d.RareProbOverride = null),
            Unit = "%",
        }));

        int clutchRare = Math.Max(rare, Math.Min(95, rare + 15));
        string derived = zoneMask != 0
            ? i18n.TF("edit.lock_derived", ("r", rare.ToString()), ("rz", clutchRare.ToString()))
            : i18n.TF("edit.lock_derived_no_clutch", ("r", rare.ToString()));
        var derLbl = PanelStyles.MakeLabel(derived, 11.5f, PanelStyles.Muted, false, true);
        derLbl.style.marginBottom = 6;
        box.Add(derLbl);

        box.Add(PanelStyles.MakeSectionHeader(i18n.T("edit.section.zone"), zoneMask != 0 ? i18n.T("edit.zone.any") : i18n.T("edit.zone.none")));
        var chips = new VisualElement();
        chips.style.flexDirection = FlexDirection.Row;
        chips.style.flexWrap = Wrap.Wrap;
        AddZoneChip(chips, i18n.T("edit.zone.trailing"), (zoneMask & 1) != 0, enabled, () => act.MutateDraft(d => d.ZoneMaskOverride = zoneMask ^ 1));
        AddZoneChip(chips, i18n.T("edit.zone.clutch75"), (zoneMask & 2) != 0, enabled, () => act.MutateDraft(d => d.ZoneMaskOverride = zoneMask ^ 2));
        AddZoneChip(chips, i18n.T("edit.zone.crowd"), (zoneMask & 4) != 0, enabled, () => act.MutateDraft(d => d.ZoneMaskOverride = zoneMask ^ 4));
        if (draft.ZoneMaskOverride.HasValue)
        {
            chips.Add(PanelStyles.MakePillButton(i18n.T("edit.reset_tip"), () => act.MutateDraft(d => d.ZoneMaskOverride = null), false, false, true, enabled));
        }
        box.Add(chips);
        box.Add(PanelStyles.MakeLabel(i18n.T("edit.zone.hi"), 11, PanelStyles.Subtle, false, true));

        box.Add(PanelStyles.MakeSectionHeader(i18n.T("edit.section.other")));
        var carryRow = new VisualElement();
        carryRow.style.flexDirection = FlexDirection.Row;
        carryRow.style.alignItems = Align.Center;
        var carryCol = new VisualElement();
        carryCol.style.flexGrow = 1;
        carryCol.Add(PanelStyles.MakeLabel(i18n.T("edit.carry"), 12.5f, PanelStyles.Ink, true));
        carryCol.Add(PanelStyles.MakeLabel(i18n.T("edit.carry.note"), 11, PanelStyles.Subtle, false, true));
        carryRow.Add(carryCol);
        bool carryOn = EffectiveCarry(draft, baseSpec);
        carryRow.Add(PanelStyles.MakePillButton(
            carryOn ? i18n.T("heroes.mode.on") : i18n.T("heroes.mode.off"),
            () => act.MutateDraft(d => ApplyCarryIntent(d, baseline, baseSpec, !carryOn)),
            carryOn, false, true, enabled));
        box.Add(carryRow);
    }

    private static VisualElement BuildStepperRow(PanelI18n i18n, bool enabled, StepperSpec sp)
    {
        var card = PanelStyles.MakeCard();
        var top = new VisualElement();
        top.style.flexDirection = FlexDirection.Row;
        top.style.alignItems = Align.Center;

        var left = new VisualElement();
        left.style.flexGrow = 1;
        left.style.minWidth = 0;
        left.Add(PanelStyles.MakeLabel(sp.Label, 12.5f, PanelStyles.Ink, true));
        left.Add(PanelStyles.MakeLabel(sp.Sub, 11, PanelStyles.Subtle, false, true));
        top.Add(left);

        var valLbl = PanelStyles.MakeLabel(sp.Value + sp.Unit, 15, sp.IsOverridden ? PanelStyles.Roll : PanelStyles.Ink, true);
        valLbl.style.marginRight = 8;
        top.Add(valLbl);

        var minus = PanelStyles.MakeIconButton("-", () => sp.OnSet(Math.Max(sp.Min, sp.Value - sp.Step)), true, enabled && sp.Value > sp.Min);
        minus.style.marginRight = 4;
        top.Add(minus);
        var plus = PanelStyles.MakeIconButton("+", () => sp.OnSet(Math.Min(sp.Max, sp.Value + sp.Step)), true, enabled && sp.Value < sp.Max);
        top.Add(plus);
        if (sp.IsOverridden)
        {
            var rst = PanelStyles.MakeIconBoxButton("sync", sp.OnReset, true, enabled);
            rst.tooltip = i18n.T("edit.reset_tip");
            rst.style.marginLeft = 4;
            top.Add(rst);
        }
        card.Add(top);

        var lohi = new VisualElement();
        lohi.style.flexDirection = FlexDirection.Row;
        lohi.style.marginTop = 5;
        var lo = PanelStyles.MakeLabel($"{i18n.T("edit.low")}：{sp.LoDesc}", 10.5f, PanelStyles.Subtle, false, true);
        lo.style.flexGrow = 1;
        lo.style.flexBasis = 0;
        lo.style.marginRight = 6;
        var hi = PanelStyles.MakeLabel($"{i18n.T("edit.high")}：{sp.HiDesc}", 10.5f, PanelStyles.Subtle, false, true);
        hi.style.flexGrow = 1;
        hi.style.flexBasis = 0;
        hi.style.unityTextAlign = TextAnchor.UpperRight;
        lohi.Add(lo);
        lohi.Add(hi);
        card.Add(lohi);
        return card;
    }

    private static void AddZoneChip(VisualElement parent, string label, bool pressed, bool enabled, Action onClick)
    {
        var btn = PanelStyles.MakePillButton(label, onClick, false, false, true, enabled);
        btn.style.marginRight = 6;
        btn.style.marginBottom = 6;
        if (pressed)
        {
            btn.style.backgroundColor = PanelStyles.RollSoft;
            PanelStyles.SetBorder(btn, 1, PanelStyles.Roll);
            btn.style.color = PanelStyles.Ink;
        }
        parent.Add(btn);
    }

    private static void AddPresetLegend(VisualElement parent, PanelI18n i18n, string nameKey, string descKey)
    {
        var row = PanelStyles.MakeCard();
        row.Add(PanelStyles.MakeLabel(i18n.T(nameKey), 12.5f, PanelStyles.Ink, true));
        row.Add(PanelStyles.MakeLabel(i18n.T(descKey), 11.5f, PanelStyles.Muted, false, true));
        parent.Add(row);
    }

    public static VisualElement BuildNoApiEmpty(PanelI18n i18n, PanelViewActions act)
    {
        var wrap = new VisualElement();
        var openBtn = PanelStyles.MakePillButton(i18n.T("heroes.open_folder"), act.OpenHeroFolder);
        wrap.Add(PanelStyles.MakeEmptyBox("unplug", i18n.T("heroes.no_api_title"), i18n.T("heroes.no_api_body"), openBtn));
        var still = PanelStyles.MakeCard();
        still.Add(PanelStyles.MakeLabel(i18n.T("heroes.still_available"), 12.5f, PanelStyles.Ink, true));
        still.Add(PanelStyles.MakeLabel("• " + i18n.T("heroes.still_pick"), 11.5f, PanelStyles.Muted, false, true));
        still.Add(PanelStyles.MakeLabel("• " + i18n.T("heroes.still_settings"), 11.5f, PanelStyles.Muted, false, true));
        wrap.Add(still);
        return wrap;
    }

    private static VisualElement BuildInvalidEmpty(PanelI18n i18n, string title, string detail, PanelViewActions act)
    {
        var openBtn = PanelStyles.MakePillButton(i18n.T("heroes.open_folder"), act.OpenHeroFolder);
        return PanelStyles.MakeEmptyBox("warn", title, detail, openBtn);
    }
}

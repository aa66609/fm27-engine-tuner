#nullable enable

using System;
using System.Collections.Generic;
using UnityEngine;
using UnityEngine.UIElements;

namespace FM27EngineTuner.Panel;

public sealed class PickAndCompareViews
{
    private TextField? _pickSearchField;
    private Button? _pickClearBtn;
    private VisualElement? _pickResultsHost;

    public VisualElement BuildPickTab(PanelStateView st, PanelViewActions act)
    {
        var root = new VisualElement();
        PanelI18n i18n = st.I18n;

        var searchWrap = new VisualElement();
        searchWrap.style.flexDirection = FlexDirection.Row;
        searchWrap.style.alignItems = Align.Center;
        searchWrap.style.marginTop = 6;
        searchWrap.style.marginBottom = 6;

        var field = new TextField();
        field.style.flexGrow = 1;
        PanelStyles.StyleDarkTextField(field);
        field.SetValueWithoutNotify(st.SearchQuery);
        field.RegisterCallback<FocusInEvent>((Action<FocusInEvent>)(_ =>
        {
            if (DailySceneGate.IsIl2CppAlive(_pickSearchField) && _pickSearchField!.Pointer == field.Pointer) act.SetSearchFocused(true);
        }));
        field.RegisterCallback<FocusOutEvent>((Action<FocusOutEvent>)(_ =>
        {
            if (DailySceneGate.IsIl2CppAlive(_pickSearchField) && _pickSearchField!.Pointer == field.Pointer) act.SetSearchFocused(false);
        }));
        field.RegisterCallback<DetachFromPanelEvent>((Action<DetachFromPanelEvent>)(_ =>
        {
            if (DailySceneGate.IsIl2CppAlive(_pickSearchField) && _pickSearchField!.Pointer == field.Pointer) act.SetSearchFocused(false);
        }));
        field.RegisterCallback<ChangeEvent<string>>((Action<ChangeEvent<string>>)(ev => act.SetSearchQuery(ev.newValue ?? string.Empty)));
        searchWrap.Add(field);
        _pickSearchField = field;

        var clearBtn = PanelStyles.MakeIconButton("×", () =>
        {
            field.SetValueWithoutNotify(string.Empty);
            act.SetSearchQuery(string.Empty);
        }, true, true);
        clearBtn.tooltip = i18n.T("pick.clear");
        clearBtn.style.marginLeft = 6;
        clearBtn.style.display = string.IsNullOrEmpty(st.SearchQuery) ? DisplayStyle.None : DisplayStyle.Flex;
        searchWrap.Add(clearBtn);
        _pickClearBtn = clearBtn;

        root.Add(searchWrap);

        var hint = PanelStyles.MakeLabel(i18n.T("pick.hint"), 11.5f, PanelStyles.Muted, false, true);
        hint.style.marginBottom = 6;
        root.Add(hint);

        _pickResultsHost = new VisualElement();
        PopulatePickResults(_pickResultsHost, st, act);
        root.Add(_pickResultsHost);
        return root;
    }

    public bool FocusSearchField()
    {
        if (!DailySceneGate.IsIl2CppAlive(_pickSearchField) || _pickSearchField!.panel == null) return false;
        _pickSearchField.Focus();
        return true;
    }

    public void BlurSearchField()
    {
        if (!DailySceneGate.IsIl2CppAlive(_pickSearchField) || _pickSearchField!.panel == null) return;
        try
        {
            VisualElement? inner = UQueryExtensions.Q(_pickSearchField, (string?)null, "unity-text-field__input")
                ?? UQueryExtensions.Q(_pickSearchField, (string?)null, "unity-base-text-field__input");
            if (DailySceneGate.IsIl2CppAlive(inner)) inner!.Blur();
            _pickSearchField.Blur();
        }
        catch { }
    }

    public bool RefreshPickResults(PanelStateView st, PanelViewActions act)
    {
        if (_pickResultsHost == null || _pickResultsHost.panel == null) return false;
        if (_pickClearBtn != null)
        {
            _pickClearBtn.style.display = string.IsNullOrEmpty(st.SearchQuery) ? DisplayStyle.None : DisplayStyle.Flex;
        }
        if (_pickSearchField != null && _pickSearchField.value != st.SearchQuery)
        {
            _pickSearchField.SetValueWithoutNotify(st.SearchQuery);
        }
        _pickResultsHost.Clear();
        PopulatePickResults(_pickResultsHost, st, act);
        return true;
    }

    private static void PopulatePickResults(VisualElement host, PanelStateView st, PanelViewActions act)
    {
        PanelI18n i18n = st.I18n;
        SquadPlayerInfo? viewing = st.Squad.ViewingPlayer;
        if (viewing != null)
        {
            host.Add(PanelStyles.MakeSectionHeader(i18n.T("pick.open_title"), i18n.T("pick.open_meta")));
            var desc = PanelStyles.MakeLabel(i18n.T("pick.open_desc"), 11.5f, PanelStyles.Subtle, false, true);
            desc.style.marginBottom = 4;
            host.Add(desc);
            host.Add(BuildSquadRow(st, act, viewing));
        }

        if (!st.Squad.IsReady)
        {
            var reloadBtn = PanelStyles.MakePillButton(i18n.T("pick.reload"), act.ReloadSquad, true);
            host.Add(PanelStyles.MakeEmptyBox("search", i18n.T("pick.not_ready_title"), i18n.T("pick.not_ready_body"), reloadBtn));
            return;
        }

        List<SquadPlayerInfo> rows = st.Squad.SearchSquad(st.SearchQuery);
        if (!string.IsNullOrWhiteSpace(st.SearchQuery))
        {
            string resHdr = i18n.TF("pick.results", ("q", st.SearchQuery.Trim()), ("n", rows.Count.ToString()));
            host.Add(PanelStyles.MakeSectionHeader(resHdr));
            if (rows.Count == 0)
            {
                host.Add(PanelStyles.MakeLabel(
                    i18n.TF("pick.no_results", ("q", st.SearchQuery.Trim())),
                    12, PanelStyles.Muted, false, true));
            }
        }
        else
        {
            int heroInSquad = CountHeroesInSquad(st);
            string squadMeta = i18n.TF("pick.squad_meta", ("n", rows.Count.ToString()), ("h", heroInSquad.ToString()));
            host.Add(PanelStyles.MakeSectionHeader(i18n.T("pick.squad"), squadMeta));
        }

        foreach (SquadPlayerInfo player in rows)
        {
            host.Add(BuildSquadRow(st, act, player));
        }

        var others = PanelStyles.MakeLabel(i18n.T("pick.others_hint"), 11.5f, PanelStyles.Subtle, false, true);
        others.style.marginTop = 8;
        host.Add(others);
    }

    public VisualElement BuildCompareTab(PanelStateView st, PanelViewActions act)
    {
        var root = new VisualElement();
        PanelI18n i18n = st.I18n;

        if (!st.HasReadApi || !st.HasResolveApi)
        {
            return HeroesAndEditViews.BuildNoApiEmpty(i18n, act);
        }

        ResolvedTargetsDto? targets = st.Targets;
        if (targets != null && targets.IsUnusable)
        {
            string title = targets.State == "invalid" ? i18n.T("heroes.invalid_title") : i18n.T("toast.io");
            string detail = targets.FirstError ?? targets.Message ?? i18n.T("settings.file_unreadable");
            var openBtn = PanelStyles.MakePillButton(i18n.T("heroes.open_folder"), act.OpenHeroFolder);
            return PanelStyles.MakeEmptyBox("warn", title, detail, openBtn);
        }
        if (targets == null || targets.State == "missing" || targets.Players.Count == 0)
        {
            var addBtn = PanelStyles.MakePillButton(i18n.T("heroes.add_from_squad"), act.OpenPickTab, true);
            return PanelStyles.MakeEmptyBox("bolt", i18n.T("heroes.empty_title"), i18n.T("heroes.empty_body"), addBtn);
        }

        var hdr = PanelStyles.MakeSectionHeader(i18n.T("compare.target_title"), i18n.T("compare.target_badge"), PanelStyles.Roll);
        root.Add(hdr);
        var desc = PanelStyles.MakeLabel(i18n.T("compare.target_desc"), 11.5f, PanelStyles.Muted, false, true);
        desc.style.marginBottom = 8;
        root.Add(desc);

        foreach (ResolvedTargetDto t in targets.Players)
        {
            root.Add(BuildCompareCard(st, t));
        }

        var foot = PanelStyles.MakeLabel(i18n.T("compare.footer"), 11, PanelStyles.Subtle, false, true);
        foot.style.marginTop = 6;
        root.Add(foot);
        return root;
    }

    private static VisualElement BuildSquadRow(PanelStateView st, PanelViewActions act, SquadPlayerInfo p)
    {
        PanelI18n i18n = st.I18n;
        var card = PanelStyles.MakeCard();
        card.style.flexDirection = FlexDirection.Row;
        card.style.alignItems = Align.Center;

        var num = new VisualElement();
        num.style.width = 28;
        num.style.height = 28;
        num.style.marginRight = 8;
        num.style.flexShrink = 0;
        num.style.backgroundColor = new Color(238f / 255f, 244f / 255f, 240f / 255f, 0.10f);
        num.style.alignItems = Align.Center;
        num.style.justifyContent = Justify.Center;
        PanelStyles.SetRadius(num, 7);
        num.Add(PanelStyles.MakeLabel(string.IsNullOrEmpty(p.SquadNumber) ? "#" : p.SquadNumber, 12, PanelStyles.Ink, true));
        card.Add(num);

        var who = new VisualElement();
        who.style.flexGrow = 1;
        who.style.minWidth = 0;
        who.style.overflow = Overflow.Hidden;
        who.style.marginRight = 8;
        var nameLbl = PanelStyles.MakeLabel(p.Name, 13, PanelStyles.Ink, true);
        PanelStyles.ApplyEllipsis(nameLbl);
        who.Add(nameLbl);
        string sub = string.IsNullOrEmpty(p.Position) ? $"ID {p.Uid}" : $"{p.Position} · ID {p.Uid}";
        var subLbl = PanelStyles.MakeLabel(sub, 11, PanelStyles.Subtle);
        PanelStyles.ApplyEllipsis(subLbl);
        who.Add(subLbl);
        if (p.IsOtherClub)
        {
            who.Add(PanelStyles.MakeChip(i18n.T("pick.other_club"), PanelStyles.Boost, PanelStyles.ToastInk));
        }
        if (p.IsGoalkeeper)
        {
            var gk = PanelStyles.MakeChip(i18n.T("pick.gk_note"), PanelStyles.WarnSoft, PanelStyles.Warn);
            gk.style.marginTop = 3;
            who.Add(gk);
        }
        card.Add(who);

        HeroPlayerDto? existing = FindHero(st.CurrentConfig, p.Uid);
        bool snapshotUsable = st.Snapshot != null && !st.Snapshot.IsUnusable;
        if (existing != null && st.HasReadApi && snapshotUsable)
        {
            string label = i18n.TF("pick.is_hero", ("preset", i18n.PresetLabel(existing.Preset)));
            card.Add(PanelStyles.MakeChip(label, PanelStyles.AccentSoft, PanelStyles.Accent));
        }
        else
        {
            bool full = st.CurrentConfig.Players.Count >= 64;
            bool canAdd = st.HasReadApi && st.HasWriteApi && snapshotUsable && !st.IsSaving && !full;
            string btnText = full ? "64/64" : i18n.T("pick.add");
            card.Add(PanelStyles.MakePillButton(btnText, () => act.AddPlayer(p.Uid, p.Name), canAdd, false, true, canAdd));
        }
        return card;
    }

    private static VisualElement BuildCompareCard(PanelStateView st, ResolvedTargetDto t)
    {
        PanelI18n i18n = st.I18n;
        SquadPlayerInfo? info = st.Squad.FindByUid(t.Uid);
        string name = info?.Name ?? (!string.IsNullOrEmpty(t.Note) ? t.Note! : $"#{t.Uid}");

        var card = PanelStyles.MakeCard();
        var top = new VisualElement();
        top.style.flexDirection = FlexDirection.Row;
        top.style.alignItems = Align.Center;
        top.style.marginBottom = 6;
        var title = PanelStyles.MakeLabel(name, 13.5f, PanelStyles.Ink, true);
        title.style.flexGrow = 1;
        title.style.marginRight = 8;
        PanelStyles.ApplyEllipsis(title);
        top.Add(title);
        top.Add(PanelStyles.MakeChip(i18n.PresetLabel(t.Preset), PanelStyles.AccentSoft, PanelStyles.Accent));
        if (t.CustomCount > 0)
        {
            var c = PanelStyles.MakeChip(i18n.TF("compare.custom_n", ("n", t.CustomCount.ToString())), PanelStyles.RollSoft, PanelStyles.Roll);
            c.style.marginLeft = 5;
            top.Add(c);
        }
        card.Add(top);

        card.Add(BuildBandRow(i18n.T("compare.flair_roll"), t.FlairMin, t.FlairMax, 120));
        if (t.ZoneMask != 0)
        {
            card.Add(BuildBandRow(i18n.T("compare.in_zone_row"), t.ClutchFlairMin, t.ClutchFlairMax, 120));
        }
        card.Add(BuildFloorRow(i18n.T("compare.raw_flair"), i18n.TF("compare.at_least", ("n", t.RawFlairFloor.ToString())), t.RawFlairFloor, 100));
        card.Add(BuildFloorRow(i18n.T("compare.drib"), i18n.TF("compare.at_least", ("n", t.DribFloor.ToString())), t.DribFloor, 30));
        card.Add(BuildFloorRow(i18n.T("compare.ft"), i18n.TF("compare.at_least", ("n", t.FtFloor.ToString())), t.FtFloor, 12));

        bool saltOn = !string.Equals(t.SaltLock, "off", StringComparison.OrdinalIgnoreCase);
        string lockLine = !saltOn
            ? i18n.T("compare.lock_off_preset")
            : (t.ZoneMask != 0
                ? i18n.TF("compare.lock_prob", ("r", t.RareProbPct.ToString()), ("rz", t.ClutchRareProbPct.ToString()))
                : i18n.TF("compare.lock_prob_no_clutch", ("r", t.RareProbPct.ToString())));
        var lockLbl = PanelStyles.MakeLabel(lockLine, 11.5f, PanelStyles.Muted, false, true);
        lockLbl.style.marginTop = 5;
        card.Add(lockLbl);

        var flags = new VisualElement();
        flags.style.flexDirection = FlexDirection.Row;
        flags.style.flexWrap = Wrap.Wrap;
        flags.style.marginTop = 5;
        if (t.ZoneMask == 0)
        {
            flags.Add(PanelStyles.MakeChip(i18n.T("compare.no_zone_preset"), PanelStyles.Track, PanelStyles.Subtle));
        }
        else
        {
            AddTriggerFlag(flags, i18n, "edit.zone.trailing", (t.ZoneMask & 1) != 0);
            AddTriggerFlag(flags, i18n, "edit.zone.clutch75", (t.ZoneMask & 2) != 0);
            AddTriggerFlag(flags, i18n, "edit.zone.crowd", (t.ZoneMask & 4) != 0);
        }
        card.Add(flags);
        return card;
    }

    private static (VisualElement Row, VisualElement Track) MakeCompareTrackRow(string key)
    {
        var row = new VisualElement();
        row.style.flexDirection = FlexDirection.Row;
        row.style.alignItems = Align.Center;
        row.style.marginBottom = 4;

        var k = PanelStyles.MakeLabel(key, 11.5f, PanelStyles.Muted);
        k.style.width = 76;
        row.Add(k);

        var track = new VisualElement();
        track.style.flexGrow = 1;
        track.style.height = 8;
        track.style.backgroundColor = PanelStyles.Track;
        PanelStyles.SetRadius(track, 4);
        track.style.position = Position.Relative;
        row.Add(track);
        return (row, track);
    }

    private static VisualElement BuildBandRow(string key, int lo, int hi, int scaleMax)
    {
        var (row, track) = MakeCompareTrackRow(key);

        float leftPct = Math.Clamp(lo * 100f / scaleMax, 0f, 100f);
        float widthPct = Math.Clamp((hi - lo) * 100f / scaleMax, 2f, 100f - leftPct);
        var band = new VisualElement();
        band.style.position = Position.Absolute;
        band.style.left = Length.Percent(leftPct);
        band.style.width = Length.Percent(widthPct);
        band.style.top = 0;
        band.style.bottom = 0;
        band.style.backgroundColor = PanelStyles.RollSoft;
        PanelStyles.SetBorder(band, 1, PanelStyles.Roll);
        PanelStyles.SetRadius(band, 4);
        track.Add(band);

        var cap = new VisualElement();
        cap.style.position = Position.Absolute;
        cap.style.left = Length.Percent(105f * 100f / scaleMax);
        cap.style.top = -3;
        cap.style.width = 2;
        cap.style.height = 14;
        cap.style.backgroundColor = PanelStyles.Warn;
        track.Add(cap);

        var val = PanelStyles.MakeLabel($"{lo}–{hi}", 12, PanelStyles.Ink, true);
        val.style.width = 62;
        val.style.unityTextAlign = TextAnchor.MiddleRight;
        row.Add(val);
        return row;
    }

    private static VisualElement BuildFloorRow(string key, string valText, int val, int max)
    {
        var (row, track) = MakeCompareTrackRow(key);

        var fill = new VisualElement();
        fill.style.position = Position.Absolute;
        fill.style.left = 0;
        fill.style.top = 2;
        fill.style.bottom = 2;
        fill.style.width = Length.Percent(Math.Clamp(val * 100f / Math.Max(1, max), 0f, 100f));
        fill.style.backgroundColor = PanelStyles.Accent;
        PanelStyles.SetRadius(fill, 2);
        track.Add(fill);

        var v = PanelStyles.MakeLabel(valText, 11.5f, PanelStyles.Ink, true);
        v.style.width = 62;
        v.style.unityTextAlign = TextAnchor.MiddleRight;
        row.Add(v);
        return row;
    }

    private static void AddTriggerFlag(VisualElement parent, PanelI18n i18n, string nameKey, bool active)
    {
        string text = i18n.TF(active ? "compare.trigger_met" : "compare.trigger_disabled", ("name", i18n.T(nameKey)));
        var chip = PanelStyles.MakeChip(text, active ? PanelStyles.RollSoft : PanelStyles.Track, active ? PanelStyles.Roll : PanelStyles.Subtle);
        chip.style.marginRight = 5;
        chip.style.marginBottom = 4;
        parent.Add(chip);
    }

    private static HeroPlayerDto? FindHero(HeroConfigDto cfg, uint uid)
    {
        foreach (HeroPlayerDto p in cfg.Players)
        {
            if (p.Uid == uid) return p;
        }
        return null;
    }

    private static int CountHeroesInSquad(PanelStateView st)
    {
        int n = 0;
        foreach (SquadPlayerInfo p in st.Squad.Squad)
        {
            if (FindHero(st.CurrentConfig, p.Uid) != null) n++;
        }
        return n;
    }
}

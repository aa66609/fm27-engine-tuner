#nullable enable

using System;
using System.Collections.Generic;
using UnityEngine;
using UnityEngine.UIElements;

namespace FM27EngineTuner.Panel;

public sealed class SettingsView
{
    public VisualElement Build(PanelStateView st, PanelViewActions act)
    {
        var root = new VisualElement();
        PanelI18n i18n = st.I18n;

        root.Add(PanelStyles.MakeSectionHeader(i18n.T("settings.create_mode")));
        root.Add(PanelStyles.MakeSegmentedRow(new[]
        {
            (i18n.T("heroes.mode.observe"), st.CreateMode != "on", true, (Action)(() => act.SetCreateMode("observe"))),
            (i18n.T("heroes.mode.on"), st.CreateMode == "on", true, (Action)(() => act.SetCreateMode("on"))),
        }, false, true));
        var cmDesc = PanelStyles.MakeLabel(i18n.T("settings.create_mode_desc"), 11.5f, PanelStyles.Muted, false, true);
        cmDesc.style.marginTop = 5;
        root.Add(cmDesc);

        AddStarBoostSection(root, st, i18n);
        AddHotkeySection(root, st, act, i18n);
        AddLanguageSection(root, st, act, i18n);
        AddStatusSection(root, st, i18n);
        return root;
    }

    private static void AddStarBoostSection(VisualElement root, PanelStateView st, PanelI18n i18n)
    {
        root.Add(PanelStyles.MakeSectionHeader(i18n.T("settings.star"), i18n.T("settings.star_synced")));
        var card = PanelStyles.MakeCard();
        HookStateDto? hs = st.HookState;
        if (hs == null || !hs.HasStarBoost)
        {
            card.Add(PanelStyles.MakeLabel(i18n.T("settings.star_needs_update"), 12, PanelStyles.Muted, false, true));
            root.Add(card);
            return;
        }

        AddKvRow(card, i18n.T("settings.star_mode"), hs.StarModeLabel);
        AddKvRow(card, i18n.T("settings.star_tiers"), FormatStarTiers(hs, i18n));
        AddKvRow(card, i18n.T("settings.star_scope"), i18n.T("settings.all_matches"));
        var note = PanelStyles.MakeLabel(i18n.T("settings.star_readonly"), 11, PanelStyles.Subtle, false, true);
        note.style.marginTop = 4;
        card.Add(note);
        root.Add(card);
    }

    private static string FormatStarTiers(HookStateDto hs, PanelI18n i18n)
    {
        if (!hs.StarEnabled) return i18n.T("heroes.mode.off");
        var active = new List<string>(3);
        if (hs.T1 != null && hs.T1.Active) active.Add(hs.T1.Label);
        if (hs.T2 != null && hs.T2.Active) active.Add(hs.T2.Label);
        if (hs.T3 != null && hs.T3.Active) active.Add(hs.T3.Label);
        if (active.Count == 3) return i18n.T("settings.star_tiers_on");
        if (active.Count == 0) return i18n.T("heroes.mode.off");
        return string.Join(" · ", active);
    }

    private static void AddHotkeySection(VisualElement root, PanelStateView st, PanelViewActions act, PanelI18n i18n)
    {
        root.Add(PanelStyles.MakeSectionHeader(i18n.T("settings.hotkey")));
        var card = PanelStyles.MakeCard();
        var row = new VisualElement();
        row.style.flexDirection = FlexDirection.Row;
        row.style.alignItems = Align.Center;

        string shown = st.IsCapturingHotkey ? i18n.T("settings.hotkey_capture") : st.HotkeyText;
        var keyLbl = PanelStyles.MakeLabel(shown, 13, st.IsCapturingHotkey ? PanelStyles.Warn : PanelStyles.Ink, true);
        keyLbl.style.flexGrow = 1;
        row.Add(keyLbl);

        var changeBtn = PanelStyles.MakePillButton(i18n.T("settings.hotkey_change"), act.BeginHotkeyCapture, st.IsCapturingHotkey, false, true);
        changeBtn.style.marginRight = 6;
        row.Add(changeBtn);
        row.Add(PanelStyles.MakePillButton(i18n.T("settings.hotkey_reset"), act.ResetHotkey, false, false, true));
        card.Add(row);

        if (st.HotkeyConflict)
        {
            var warn = PanelStyles.MakeLabel(i18n.TF("settings.hotkey_conflict", ("key", st.HotkeyText)), 11.5f, PanelStyles.Warn, true, true);
            warn.style.marginTop = 5;
            card.Add(warn);
        }
        var desc = PanelStyles.MakeLabel(i18n.T("settings.hotkey_desc"), 11, PanelStyles.Subtle, false, true);
        desc.style.marginTop = 5;
        card.Add(desc);
        root.Add(card);
    }

    private static void AddLanguageSection(VisualElement root, PanelStateView st, PanelViewActions act, PanelI18n i18n)
    {
        root.Add(PanelStyles.MakeSectionHeader(i18n.T("settings.language")));
        var wrap = new VisualElement();
        wrap.style.flexDirection = FlexDirection.Row;
        wrap.style.flexWrap = Wrap.Wrap;
        (string Code, string Label)[] langs =
        {
            ("auto", i18n.T("settings.lang_follow")),
            ("zh-TW", "繁體中文"),
            ("zh-CN", "简体中文"),
            ("en", "English"),
            ("ko", "한국어"),
            ("ja", "日本語"),
        };
        foreach (var (code, label) in langs)
        {
            bool active = string.Equals(st.LanguagePref, code, StringComparison.OrdinalIgnoreCase);
            var btn = PanelStyles.MakePillButton(label, () => act.SetLanguage(code), active, false, true);
            btn.style.marginRight = 6;
            btn.style.marginBottom = 6;
            wrap.Add(btn);
        }
        root.Add(wrap);
    }

    private static void AddStatusSection(VisualElement root, PanelStateView st, PanelI18n i18n)
    {
        root.Add(PanelStyles.MakeSectionHeader(i18n.T("settings.status")));
        var card = PanelStyles.MakeCard();
        HookStateDto? hs = st.HookState;

        string hookVal = hs != null && hs.IsActive
            ? i18n.TF("settings.hook_running", ("ver", "v" + hs.Version))
            : i18n.T("settings.api_missing");
        string apiVal = st.HasReadApi && hs != null
            ? i18n.TF("settings.api_ok", ("n", hs.ApiVersion.ToString()))
            : i18n.T("settings.api_missing");
        string entryVal = st.TopbarEntryMounted ? i18n.T("settings.entry_ok") : i18n.T("settings.entry_failed");
        string fileVal = st.HasReadApi && st.Snapshot != null && !st.Snapshot.IsUnusable
            ? i18n.TF("settings.file_where", ("n", st.CurrentConfig.Players.Count.ToString()))
            : (st.HasReadApi ? (st.Snapshot?.FirstError ?? st.Snapshot?.Message ?? i18n.T("settings.file_unreadable")) : i18n.T("settings.file_unreadable"));
        string scopeVal = hs != null && hs.HasStarBoost ? hs.ScopeLabel : i18n.T("settings.api_missing");

        AddKvRow(card, i18n.T("settings.status.hook"), hookVal);
        AddKvRow(card, i18n.T("settings.status.api"), apiVal);
        AddKvRow(card, i18n.T("settings.status.entry"), entryVal);
        AddKvRow(card, i18n.T("settings.status.file"), fileVal);
        AddKvRow(card, i18n.T("settings.status.scope"), scopeVal);

        var scopeNote = PanelStyles.MakeLabel(i18n.T("settings.scope_note"), 11, PanelStyles.Subtle, false, true);
        scopeNote.style.marginTop = 4;
        card.Add(scopeNote);
        root.Add(card);
    }

    private static void AddKvRow(VisualElement parent, string key, string val)
    {
        var row = new VisualElement();
        row.style.flexDirection = FlexDirection.Row;
        row.style.alignItems = Align.Center;
        row.style.marginBottom = 4;
        var k = PanelStyles.MakeLabel(key, 12, PanelStyles.Muted);
        k.style.flexGrow = 1;
        var v = PanelStyles.MakeLabel(val, 12, PanelStyles.Ink, true);
        v.style.unityTextAlign = TextAnchor.MiddleRight;
        row.Add(k);
        row.Add(v);
        parent.Add(row);
    }
}

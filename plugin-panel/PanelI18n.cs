#nullable enable

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using SI.Translation;
using UnityEngine;

namespace FM27EngineTuner.Panel;

public sealed class PanelI18n
{
    public const byte LangZhTw = 0;
    public const byte LangZhCn = 1;
    public const byte LangEn = 2;
    public const byte LangKo = 3;
    public const byte LangJa = 4;

    private static readonly Dictionary<string, string> FallbackEn = new(StringComparer.Ordinal)
    {
        ["panel.subtitle"] = "Hero Panel",
        ["panel.tab.heroes"] = "Heroes",
        ["panel.tab.pick"] = "Pick player",
        ["panel.tab.compare"] = "Compare",
        ["panel.tab.settings"] = "Settings",
        ["panel.search"] = "Search my squad",
        ["panel.close"] = "Close",
        ["panel.close_hint"] = "or press {hotkey}",
        ["entry.heroes"] = "Heroes",
        ["entry.count"] = "{n}",
        ["entry.saving"] = "Saving",
        ["entry.needs_update"] = "Update needed",
        ["entry.open_aria"] = "Open Engine Tuner Hero Panel ({hotkey})",
        ["entry.close_aria"] = "Close Engine Tuner Hero Panel ({hotkey})",
        ["sync.mode_observe"] = "Log Only — switch to On to apply",
        ["sync.mode_off"] = "Hero Mode is Off",
        ["sync.needs_update"] = "Update needed",
        ["sync.no_panel_api"] = "Match Plugin outdated; roster unreadable",
        ["heroes.mode.off"] = "Off",
        ["heroes.mode.observe"] = "Log Only",
        ["heroes.mode.on"] = "On",
        ["heroes.no_api_title"] = "Match Plugin outdated: cannot read the hero roster",
        ["heroes.no_api_body"] = "The installed Match Plugin does not support the in-game panel yet, so it cannot read or edit heroes.cfg. Update Engine Tuner, run Apply to FM27 again, and restart the game.",
        ["heroes.open_folder"] = "Open heroes.cfg folder",
        ["heroes.still_available"] = "Still available",
        ["heroes.still_pick"] = "Pick player: browse your squad; adding is off",
        ["heroes.still_settings"] = "Settings: hotkey, language, and status",
        ["pick.clear"] = "Clear search",
        ["pick.hint"] = "Searches your loaded squad only. Add puts the player on the hero roster as Showman; change presets on the Heroes tab.",
        ["pick.open_title"] = "Viewing Player",
        ["pick.open_meta"] = "Player page on screen",
        ["pick.open_desc"] = "Read from the game's player page; players from other clubs can be added too.",
        ["pick.other_club"] = "Other club",
        ["pick.results"] = "{n} match \"{q}\"",
        ["pick.no_results"] = "No one in your squad matches \"{q}\"",
        ["pick.squad"] = "My squad",
        ["pick.squad_meta"] = "{n} players, {h} on hero roster",
        ["pick.add"] = "Add",
        ["pick.gk_note"] = "GK skipped by default",
        ["pick.others_hint"] = "To add a player from another club, open their player page using game search; they appear here under Viewing Player.",
        ["pick.not_ready_title"] = "Your squad is not ready yet",
        ["pick.not_ready_body"] = "The game has not loaded your squad yet. Your save may still be loading, or you are not managing a club. The panel retries for up to 30 seconds.",
        ["pick.reload"] = "Reload squad",
        ["settings.create_mode"] = "Hero Mode for a new roster",
        ["settings.create_mode_desc"] = "If heroes.cfg does not exist yet, the first player added creates it in this mode. Log Only writes logs without changing values; switch to On from the Heroes tab once the roster looks right. An existing file keeps its mode.",
        ["settings.star"] = "Star Boost",
        ["settings.star_synced"] = "Synced with levers.cfg",
        ["settings.hotkey"] = "Hotkey to open the panel",
        ["settings.hotkey_change"] = "Change",
        ["settings.hotkey_reset"] = "Reset to default",
        ["settings.hotkey_desc"] = "Default: F1 (not on the game's shortcut list). Click Change, then press a new key or combo. F8, F9, F10, Alt+S, Alt+T, Alt+1 to Alt+9, and Ctrl+Shift+B are used by other mods and will show a warning. The hotkey pauses while searching and is disabled during matches.",
        ["settings.hotkey_capture"] = "Press a new key or combo",
        ["settings.hotkey_conflict"] = "{key} is used by another mod",
        ["settings.language"] = "Language",
        ["settings.lang_follow"] = "Follow game",
        ["settings.status"] = "Status",
        ["settings.status.hook"] = "Match Plugin",
        ["settings.status.api"] = "Panel Link",
        ["settings.status.entry"] = "Top Bar Entry",
        ["settings.status.file"] = "heroes.cfg",
        ["settings.status.scope"] = "Attribute Scope",
        ["settings.api_missing"] = "Missing",
        ["settings.file_unreadable"] = "Unreadable (Match Plugin update needed)",
        ["settings.star_needs_update"] = "Requires a Match Plugin update",
        ["settings.entry_ok"] = "Added (left of Search)",
        ["settings.entry_failed"] = "Not inserted; F1 only",
        ["settings.scope_note"] = "Attribute Scope only affects attribute tuning in levers.cfg, not Star Boost or Hero Mode.",
        ["toast.added_body_observe"] = "Preset: {preset}. Log Only is active; switch to On to apply in matches.",
        ["toast.added_body_off"] = "Preset: {preset}. Hero Mode is Off; switch to On to apply in matches.",
        ["toast.mode_set_observe_body"] = "Logs only without changing values. Switch to On when ready.",
        ["toast.mode_set_off_body"] = "Boosts are off; players revert to normal next match.",
        ["toast.close"] = "Close",
    };

    private static readonly Dictionary<string, string> FallbackZhTw = new(StringComparer.Ordinal)
    {
        ["panel.subtitle"] = "英雄面板",
        ["panel.tab.heroes"] = "英雄",
        ["panel.tab.pick"] = "挑選球員",
        ["panel.tab.compare"] = "對照",
        ["panel.tab.settings"] = "設定",
        ["panel.search"] = "搜尋我方球員",
        ["panel.close"] = "關閉",
        ["panel.close_hint"] = "或按 {hotkey}",
        ["entry.heroes"] = "英雄",
        ["entry.count"] = "{n}",
        ["entry.saving"] = "儲存中",
        ["entry.needs_update"] = "需要更新",
        ["entry.open_aria"] = "開啟 Engine Tuner 英雄面板（{hotkey}）",
        ["entry.close_aria"] = "關閉 Engine Tuner 英雄面板（{hotkey}）",
        ["sync.mode_observe"] = "目前為僅記日誌（切為開啟才生效）",
        ["sync.mode_off"] = "英雄模式已關閉",
        ["sync.needs_update"] = "需要更新",
        ["sync.no_panel_api"] = "引擎外掛版本過舊，無法讀取名單",
        ["heroes.mode.off"] = "關閉",
        ["heroes.mode.observe"] = "僅記日誌",
        ["heroes.mode.on"] = "開啟",
        ["heroes.no_api_title"] = "引擎外掛版本過舊，無法讀取英雄名單",
        ["heroes.no_api_body"] = "目前安裝的引擎外掛尚未支援遊戲內面板，無法讀取或修改 heroes.cfg。請更新 Engine Tuner，重新執行「套用至 FM27」後重開遊戲。",
        ["heroes.open_folder"] = "開啟 heroes.cfg 所在資料夾",
        ["heroes.still_available"] = "仍可使用",
        ["heroes.still_pick"] = "挑選球員：可瀏覽我方名單，無法加入",
        ["heroes.still_settings"] = "設定：熱鍵、語言與狀態",
        ["pick.clear"] = "清除搜尋",
        ["pick.hint"] = "只搜尋已載入的我方名單。按「加入」即寫入英雄名單，預設組為「炫技」，之後可在「英雄」分頁修改。",
        ["pick.open_title"] = "目前檢視的球員",
        ["pick.open_meta"] = "遊戲畫面上的球員頁",
        ["pick.open_desc"] = "從遊戲的球員頁讀取到這位球員，非我方球員也能加入。",
        ["pick.other_club"] = "他隊",
        ["pick.results"] = "「{q}」符合 {n} 人",
        ["pick.no_results"] = "我方名單中沒有符合「{q}」的球員",
        ["pick.squad"] = "我方名單",
        ["pick.squad_meta"] = "{n} 人，{h} 人已是英雄",
        ["pick.add"] = "加入",
        ["pick.gk_note"] = "門將預設不套用",
        ["pick.others_hint"] = "要加入其他球隊的球員：先用遊戲內搜尋開啟他的球員頁，這裡就會出現「目前檢視的球員」。",
        ["pick.not_ready_title"] = "我方名單尚未就緒",
        ["pick.not_ready_body"] = "遊戲尚未提供球隊名單，可能是存檔仍在載入，或目前沒有執教球隊。面板會每隔幾秒重試，最多 30 秒。",
        ["pick.reload"] = "重新讀取名單",
        ["settings.create_mode"] = "新建名單時的英雄模式",
        ["settings.create_mode_desc"] = "尚未建立 heroes.cfg 時，第一次加入球員會用此模式建立檔案。「僅記日誌」只寫日誌、不改數值，確認名單無誤後再到「英雄」分頁切換為「開啟」。若檔案已存在，則不會更動其模式。",
        ["settings.star"] = "明星加成",
        ["settings.star_synced"] = "與 levers.cfg 同步",
        ["settings.hotkey"] = "開啟面板的熱鍵",
        ["settings.hotkey_change"] = "變更",
        ["settings.hotkey_reset"] = "重設為預設",
        ["settings.hotkey_desc"] = "預設為 F1（不在遊戲的快捷鍵清單中）。按「變更」後按下新的按鍵或組合鍵；F8、F9、F10、Alt+S、Alt+T、Alt+1 至 Alt+9、Ctrl+Shift+B 已被其他 Mod 使用，選到時會提醒。輸入搜尋文字時熱鍵暫停；比賽中熱鍵不生效。",
        ["settings.hotkey_capture"] = "請按下新的按鍵或組合鍵",
        ["settings.hotkey_conflict"] = "{key} 已被其他 Mod 使用",
        ["settings.language"] = "語言",
        ["settings.lang_follow"] = "跟隨遊戲",
        ["settings.status"] = "狀態",
        ["settings.status.hook"] = "引擎外掛",
        ["settings.status.api"] = "面板連線",
        ["settings.status.entry"] = "頂部列入口",
        ["settings.status.file"] = "heroes.cfg",
        ["settings.status.scope"] = "屬性套用範圍",
        ["settings.api_missing"] = "未偵測到",
        ["settings.file_unreadable"] = "無法讀取（需更新引擎外掛）",
        ["settings.star_needs_update"] = "需更新引擎外掛才能顯示",
        ["settings.entry_ok"] = "已加入（搜尋左側）",
        ["settings.entry_failed"] = "加入失敗，僅能使用 F1",
        ["settings.scope_note"] = "屬性套用範圍只影響 levers.cfg 的屬性調校，不影響明星加成與英雄模式。",
        ["toast.added_body_observe"] = "預設組「{preset}」。目前為僅記日誌，切為開啟才會生效。",
        ["toast.added_body_off"] = "預設組「{preset}」。英雄模式目前關閉，切為開啟才會生效。",
        ["toast.mode_set_observe_body"] = "只寫日誌、不改數值；確認名單後再切為開啟。",
        ["toast.mode_set_off_body"] = "已停用強化，下一場比賽將還原球員數值。",
        ["toast.close"] = "關閉通知",
    };

    private Dictionary<string, string> _strings = new(StringComparer.Ordinal);
    private const long PreferenceReadIntervalMs = 4000;
    private static long _nextPreferenceReadMs;
    private static bool _prefCachedHit;
    private static byte _prefCachedLang = LangEn;
    public byte ActiveLangCode { get; private set; } = LangZhTw;
    public bool LoadedFromNative { get; private set; }

    public void Load(NativePanelBridge bridge, string preference, bool allowSiLookup = false)
    {
        ActiveLangCode = ResolveLangCode(preference, allowSiLookup);
        Dictionary<string, string>? nativeDict = bridge.ReadStrings(ActiveLangCode);
        if (nativeDict != null && nativeDict.Count > 0)
        {
            _strings = nativeDict;
            LoadedFromNative = true;
        }
        else
        {
            LoadedFromNative = false;
            _strings = ActiveLangCode == LangZhTw || ActiveLangCode == LangZhCn
                ? new Dictionary<string, string>(FallbackZhTw, StringComparer.Ordinal)
                : new Dictionary<string, string>(FallbackEn, StringComparer.Ordinal);
        }
    }

    public bool SyncLanguageIfChanged(NativePanelBridge bridge, string preference, bool allowSiLookup)
    {
        byte resolved = ResolveLangCode(preference, allowSiLookup);
        bool needNativeUpgrade = !LoadedFromNative && bridge.HasStringsApi;
        if (resolved == ActiveLangCode && !needNativeUpgrade)
        {
            return false;
        }
        Load(bridge, preference, allowSiLookup);
        return true;
    }

    public string T(string key)
    {
        if (_strings.TryGetValue(key, out string? v)) return v;
        if ((ActiveLangCode == LangZhTw || ActiveLangCode == LangZhCn)
            && FallbackZhTw.TryGetValue(key, out string? fbZh)) return fbZh;
        if (FallbackEn.TryGetValue(key, out string? fb)) return fb;
        return key;
    }

    public string TF(string key, params (string Name, string Val)[] args)
    {
        string text = T(key);
        foreach (var (name, val) in args)
        {
            text = text.Replace("{" + name + "}", val, StringComparison.Ordinal);
        }
        return text;
    }

    public string TCount(string baseKey, int n, params (string Name, string Val)[] args)
    {
        string key = n == 1 && _strings.ContainsKey(baseKey + "_one") ? baseKey + "_one" : baseKey;
        return TF(key, args);
    }

    public string PresetLabel(string preset) => preset switch
    {
        "steady" => T("preset.steady"),
        "overload" => T("preset.overload"),
        _ => T("preset.showman"),
    };

    public string ModeLabel(string mode) => mode switch
    {
        "on" => T("heroes.mode.on"),
        "observe" => T("heroes.mode.observe"),
        _ => T("heroes.mode.off"),
    };

    public static byte ResolveLangCode(string preference, bool allowSiLookup = false)
    {
        switch (preference.Trim().ToLowerInvariant())
        {
            case "zh-tw": return LangZhTw;
            case "zh-cn": return LangZhCn;
            case "en": return LangEn;
            case "ko": return LangKo;
            case "ja": return LangJa;
        }
        if (allowSiLookup && TryReadSiGameLanguage(out byte siLang))
        {
            return siLang;
        }
        if (TryReadPreferenceFileLanguageCached(out byte prefLang))
        {
            return prefLang;
        }
        try
        {
            switch (Application.systemLanguage)
            {
                case SystemLanguage.ChineseTraditional: return LangZhTw;
                case SystemLanguage.ChineseSimplified:
                case SystemLanguage.Chinese: return LangZhCn;
                case SystemLanguage.Korean: return LangKo;
                case SystemLanguage.Japanese: return LangJa;
                case SystemLanguage.English: return LangEn;
            }
        }
        catch
        {
        }
        string uiName = CultureInfo.CurrentUICulture.Name.ToLowerInvariant();
        if (uiName.StartsWith("zh-tw", StringComparison.Ordinal) || uiName.StartsWith("zh-hk", StringComparison.Ordinal)) return LangZhTw;
        if (uiName.StartsWith("zh", StringComparison.Ordinal)) return LangZhCn;
        if (uiName.StartsWith("ko", StringComparison.Ordinal)) return LangKo;
        if (uiName.StartsWith("ja", StringComparison.Ordinal)) return LangJa;
        return LangEn;
    }

    private static bool TryReadSiGameLanguage(out byte lang)
    {
        lang = LangEn;
        try
        {
            if (TranslationManager.IsAvailable)
            {
                string? cur = TranslationManager.CurrentLanguage;
                if (!string.IsNullOrWhiteSpace(cur))
                {
                    lang = MapGameLanguageToken(cur);
                    return true;
                }
            }
        }
        catch
        {
        }
        return false;
    }

    public static void InvalidatePreferenceCache() => _nextPreferenceReadMs = 0;

    private static bool TryReadPreferenceFileLanguageCached(out byte lang)
    {
        long now = Environment.TickCount64;
        if (now >= _nextPreferenceReadMs)
        {
            _prefCachedHit = TryReadPreferenceFileLanguage(out _prefCachedLang);
            _nextPreferenceReadMs = now + PreferenceReadIntervalMs;
        }
        lang = _prefCachedLang;
        return _prefCachedHit;
    }

    private static bool TryReadPreferenceFileLanguage(out byte lang)
    {
        lang = LangEn;
        try
        {
            string localApp = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            if (string.IsNullOrEmpty(localApp)) return false;
            string prefRoot = Path.Combine(localApp, "Sports Interactive", "Football Manager 27", "Preferences");
            if (!Directory.Exists(prefRoot)) return false;

            string? newest = null;
            DateTime newestUtc = DateTime.MinValue;
            foreach (string file in Directory.EnumerateFiles(prefRoot, "current_language.xml", SearchOption.AllDirectories))
            {
                DateTime t = File.GetLastWriteTimeUtc(file);
                if (t >= newestUtc)
                {
                    newestUtc = t;
                    newest = file;
                }
            }
            if (newest == null) return false;
            string xml = File.ReadAllText(newest);
            const string marker = "value=\"";
            int idx = xml.IndexOf(marker, StringComparison.OrdinalIgnoreCase);
            if (idx < 0) return false;
            int start = idx + marker.Length;
            int end = xml.IndexOf('"', start);
            if (end <= start) return false;
            string token = xml.Substring(start, end - start).Trim();
            if (string.IsNullOrEmpty(token)) return false;
            lang = MapGameLanguageToken(token);
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static byte MapGameLanguageToken(string raw)
    {
        string tok = raw.Trim().ToLowerInvariant();
        if (tok.Contains("tchinese", StringComparison.Ordinal)
            || tok.Contains("traditional", StringComparison.Ordinal)
            || tok.StartsWith("zh-tw", StringComparison.Ordinal)
            || tok.StartsWith("zh_tw", StringComparison.Ordinal)
            || tok.StartsWith("zh-hk", StringComparison.Ordinal)
            || tok.Contains("zh-hant", StringComparison.Ordinal))
        {
            return LangZhTw;
        }
        if (tok.Contains("chinese", StringComparison.Ordinal)
            || tok == "zh"
            || tok.StartsWith("zh-", StringComparison.Ordinal)
            || tok.StartsWith("zh_", StringComparison.Ordinal))
        {
            return LangZhCn;
        }
        if (tok.Contains("korean", StringComparison.Ordinal) || tok == "ko" || tok.StartsWith("ko-", StringComparison.Ordinal))
        {
            return LangKo;
        }
        if (tok.Contains("japanese", StringComparison.Ordinal) || tok == "ja" || tok.StartsWith("ja-", StringComparison.Ordinal))
        {
            return LangJa;
        }
        return LangEn;
    }
}

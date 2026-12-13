#nullable enable

using System;
using System.Collections.Generic;
using Il2CppInterop.Runtime;
using UnityEngine;
using UnityEngine.TextCore.Text;
using UnityEngine.UIElements;

namespace FM27EngineTuner.Panel;

public static class PanelFonts
{
    private const int MaxWalkNodes = 450;
    private const float RetryCooldownSeconds = 2.5f;

    private static FontDefinition? _cached;
    private static FontDefinition? _cachedStrong;
    private static bool _cachedHasCjk;
    private static bool _cachedIsMultiScript;
    private static byte _cachedLang = byte.MaxValue;
    private static float _nextRetryTime;

    public static int Version { get; private set; }

    public static void ResetCache()
    {
        _cached = null;
        _cachedStrong = null;
        _cachedHasCjk = false;
        _cachedIsMultiScript = false;
        _cachedLang = byte.MaxValue;
        _nextRetryTime = 0f;
        Version++;
    }

    public static void ResolveFromHost(VisualElement? hostRoot, byte langCode)
    {
        bool alive = IsFontAlive(_cached);
        if (alive && (_cachedIsMultiScript || (_cachedHasCjk && _cachedLang == langCode))) return;
        if (Time.unscaledTime < _nextRetryTime) return;
        if (DailySceneGate.IsIl2CppAlive(hostRoot))
        {
            FontDefinition? fromTree = TryFindFontInSubtree(hostRoot!);
            if (IsFontAlive(fromTree))
            {
                bool hasCjk = HasCjkCapableAsset(fromTree!);
                Adopt(fromTree!, hasCjk, langCode);
                if (hasCjk) return;
            }
        }
        FontDefinition? fromAssets = TryFindLoadedFontAsset(langCode);
        if (IsFontAlive(fromAssets))
        {
            Adopt(fromAssets!, true, langCode);
            return;
        }
        _nextRetryTime = Time.unscaledTime + RetryCooldownSeconds;
    }

    public static void Apply(VisualElement? el)
    {
        if (!DailySceneGate.IsIl2CppAlive(el)) return;
        if (!IsFontAlive(_cached) && Time.unscaledTime >= _nextRetryTime)
        {
            FontDefinition? fallback = TryFindLoadedFontAsset(PanelI18n.LangZhTw);
            if (IsFontAlive(fallback)) Adopt(fallback!, true, PanelI18n.LangZhTw);
            else _nextRetryTime = Time.unscaledTime + RetryCooldownSeconds;
        }
        if (!IsFontAlive(_cached)) return;
        try
        {
            el!.style.unityFontDefinition = new StyleFontDefinition(_cached!);
        }
        catch
        {
        }
    }

    public static void ApplyEmphasis(VisualElement? el)
    {
        if (!DailySceneGate.IsIl2CppAlive(el)) return;
        try
        {
            el!.style.unityFontStyleAndWeight = FontStyle.Normal;
            if (IsFontAlive(_cachedStrong))
            {
                el.style.unityFontDefinition = new StyleFontDefinition(_cachedStrong!);
                return;
            }
        }
        catch
        {
        }
        Apply(el);
    }

    private static void Adopt(FontDefinition fd, bool hasCjk, byte langCode)
    {
        bool unchanged = _cachedLang == langCode && SameAsset(_cached, fd);
        _cached = fd;
        _cachedHasCjk = hasCjk;
        _cachedIsMultiScript = IsMultiScript(fd);
        _cachedLang = langCode;
        if (unchanged) return;
        _cachedStrong = FindStrongWeight(fd, hasCjk, langCode);
        Version++;
    }

    private static bool SameAsset(FontDefinition? a, FontDefinition b)
    {
        try
        {
            return IsFontAlive(a) && DailySceneGate.IsUnityAlive(a!.fontAsset) && DailySceneGate.IsUnityAlive(b.fontAsset)
                && a.fontAsset.Pointer == b.fontAsset.Pointer;
        }
        catch
        {
            return false;
        }
    }

    private static bool IsMultiScript(FontDefinition fd)
    {
        try
        {
            FontAsset? fa = fd.fontAsset;
            return DailySceneGate.IsUnityAlive(fa) && !IsCjkFontName(fa!.name ?? string.Empty) && HasFallbackTable(fa);
        }
        catch
        {
            return false;
        }
    }

    private static FontDefinition? FindStrongWeight(FontDefinition fd, bool hasCjk, byte langCode)
    {
        try
        {
            FontAsset? fa = fd.fontAsset;
            if (!DailySceneGate.IsUnityAlive(fa)) return null;
            FontAsset? strong = StrongFromWeightTable(fa!) ?? StrongFromFamilyName(fa!.name ?? string.Empty);
            if (!DailySceneGate.IsUnityAlive(strong) || strong!.Pointer == fa!.Pointer) return null;
            char probe = !hasCjk ? 'A' : langCode == PanelI18n.LangKo ? '\uD55C' : '\u7684';
            return strong.HasCharacter(probe, true, false) ? FontDefinition.FromSDFFont(strong) : null;
        }
        catch
        {
            return null;
        }
    }

    private static FontAsset? StrongFromWeightTable(FontAsset fa)
    {
        var table = fa.fontWeightTable;
        if (!DailySceneGate.IsIl2CppAlive(table)) return null;
        for (int idx = 6; idx <= 7 && idx < table!.Length; idx++)
        {
            FontAsset? face = table[idx]?.regularTypeface;
            if (DailySceneGate.IsUnityAlive(face)) return face;
        }
        return null;
    }

    private static FontAsset? StrongFromFamilyName(string regularName)
    {
        int cut = regularName.IndexOf("-Regular", StringComparison.OrdinalIgnoreCase);
        if (cut <= 0) return null;
        string prefix = regularName.Substring(0, cut + 1);
        var all = Resources.FindObjectsOfTypeAll(Il2CppType.Of<FontAsset>());
        if (all == null) return null;
        FontAsset? bold = null;
        for (int i = 0; i < all.Length; i++)
        {
            FontAsset? fa = all[i]?.TryCast<FontAsset>();
            if (!DailySceneGate.IsUnityAlive(fa)) continue;
            string name = fa!.name ?? string.Empty;
            if (!name.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) || name.Contains("Fallback", StringComparison.OrdinalIgnoreCase)) continue;
            string weight = name.Substring(prefix.Length);
            if (weight.StartsWith("SemiBold", StringComparison.OrdinalIgnoreCase)) return fa;
            if (bold == null && weight.StartsWith("Bold", StringComparison.OrdinalIgnoreCase)) bold = fa;
        }
        return bold;
    }

    private static FontDefinition? TryFindFontInSubtree(VisualElement root)
    {
        FontDefinition? fallback = null;
        var queue = new Queue<VisualElement>();
        queue.Enqueue(root);
        int visited = 0;

        while (queue.Count > 0 && visited < MaxWalkNodes)
        {
            VisualElement cur = queue.Dequeue();
            visited++;
            if (!DailySceneGate.IsIl2CppAlive(cur)) continue;
            string? elName = null;
            try { elName = cur.name; } catch { }
            if (elName == "ftet-hero-panel" || elName == TopbarEntry.EntryElementName) continue;

            UnityEngine.UIElements.TextElement? te = null;
            try { te = cur.TryCast<UnityEngine.UIElements.TextElement>(); } catch { }
            if (DailySceneGate.IsIl2CppAlive(te))
            {
                try
                {
                    FontDefinition? fd = te!.resolvedStyle.unityFontDefinition;
                    if (IsUsableGameFont(fd))
                    {
                        string? txt = te.text;
                        if (!string.IsNullOrEmpty(txt) && ContainsCjk(txt))
                        {
                            return fd;
                        }
                        if (!IsFontAlive(fallback) || HasCjkCapableAsset(fd!))
                        {
                            fallback = fd;
                        }
                    }
                }
                catch
                {
                }
            }

            try
            {
                int n = cur.childCount;
                for (int i = 0; i < n && queue.Count < MaxWalkNodes; i++)
                {
                    VisualElement child = cur[i];
                    if (DailySceneGate.IsIl2CppAlive(child)) queue.Enqueue(child);
                }
            }
            catch
            {
            }
        }
        return fallback;
    }

    private static FontDefinition? TryFindLoadedFontAsset(byte langCode)
    {
        try
        {
            var all = Resources.FindObjectsOfTypeAll(Il2CppType.Of<FontAsset>());
            if (all == null) return null;

            FontAsset? bestPrimary = null;
            FontAsset? bestLang = null;
            FontAsset? bestAnyCjk = null;

            for (int i = 0; i < all.Length; i++)
            {
                FontAsset? fa = all[i]?.TryCast<FontAsset>();
                if (!DailySceneGate.IsUnityAlive(fa)) continue;
                string name = fa!.name ?? string.Empty;
                if (string.IsNullOrEmpty(name) || name.Contains("Fallback", StringComparison.OrdinalIgnoreCase)) continue;

                if (name.StartsWith("ABCSocial-Regular", StringComparison.OrdinalIgnoreCase) && HasFallbackTable(fa))
                {
                    bestPrimary = fa;
                    break;
                }
                if (MatchesPreferredLangFont(name, langCode) && bestLang == null)
                {
                    bestLang = fa;
                }
                if (IsCjkFontName(name) && bestAnyCjk == null)
                {
                    bestAnyCjk = fa;
                }
            }

            FontAsset? pick = bestPrimary ?? bestLang ?? bestAnyCjk;
            if (DailySceneGate.IsUnityAlive(pick))
            {
                return FontDefinition.FromSDFFont(pick!);
            }
        }
        catch
        {
        }
        return null;
    }

    private static bool IsUsableGameFont(FontDefinition? fd)
    {
        if (!IsFontAlive(fd)) return false;
        FontAsset? fa = fd!.fontAsset;
        if (!DailySceneGate.IsUnityAlive(fa)) return false;
        string name = fa!.name ?? string.Empty;
        if (string.IsNullOrEmpty(name) || name.Contains("Liberation", StringComparison.OrdinalIgnoreCase)) return false;
        return IsCjkFontName(name) || HasFallbackTable(fa);
    }

    private static bool HasCjkCapableAsset(FontDefinition fd)
    {
        try
        {
            FontAsset? fa = fd.fontAsset;
            if (!DailySceneGate.IsUnityAlive(fa)) return false;
            string name = fa!.name ?? string.Empty;
            return IsCjkFontName(name) || HasFallbackTable(fa);
        }
        catch
        {
            return false;
        }
    }

    private static bool HasFallbackTable(FontAsset fa)
    {
        try
        {
            var tbl = fa.fallbackFontAssetTable;
            return DailySceneGate.IsIl2CppAlive(tbl) && tbl!.Count > 0;
        }
        catch
        {
            return false;
        }
    }

    private static bool IsFontAlive(FontDefinition? fd)
    {
        if (!DailySceneGate.IsIl2CppAlive(fd)) return false;
        try
        {
            return DailySceneGate.IsUnityAlive(fd!.fontAsset) || DailySceneGate.IsUnityAlive(fd.font);
        }
        catch
        {
            return false;
        }
    }

    private static bool MatchesPreferredLangFont(string name, byte langCode) => langCode switch
    {
        PanelI18n.LangKo => name.Contains("Paperlogy", StringComparison.OrdinalIgnoreCase),
        PanelI18n.LangJa => name.Contains("NotoSansJP", StringComparison.OrdinalIgnoreCase),
        PanelI18n.LangZhTw => name.Contains("NotoSansTC", StringComparison.OrdinalIgnoreCase)
            || name.Contains("NotoSansSC", StringComparison.OrdinalIgnoreCase),
        _ => name.Contains("NotoSansSC", StringComparison.OrdinalIgnoreCase),
    };

    private static bool IsCjkFontName(string name) =>
        name.Contains("NotoSansSC", StringComparison.OrdinalIgnoreCase)
        || name.Contains("NotoSansTC", StringComparison.OrdinalIgnoreCase)
        || name.Contains("NotoSansJP", StringComparison.OrdinalIgnoreCase)
        || name.Contains("Paperlogy", StringComparison.OrdinalIgnoreCase);

    private static bool ContainsCjk(string s)
    {
        for (int i = 0; i < s.Length; i++)
        {
            char c = s[i];
            if ((c >= '\u3040' && c <= '\u9FFF') || (c >= '\uAC00' && c <= '\uD7AF')) return true;
        }
        return false;
    }
}

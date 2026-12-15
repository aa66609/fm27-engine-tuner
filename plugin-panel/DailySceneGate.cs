#nullable enable

using System;
using FM.Match;
using FM.UI;
using Il2CppInterop.Runtime;
using Il2CppInterop.Runtime.InteropTypes;
using SI.Bindable;
using SI.UI;
using UnityEngine;
using UnityEngine.SceneManagement;
using UnityEngine.UIElements;

namespace FM27EngineTuner.Panel;

public readonly struct TopbarMountTarget
{
    public UIDocument Document { get; init; }
    public VisualElement Menu { get; init; }
    public VisualElement SearchAnchor { get; init; }
    public bool IsLightTheme { get; init; }
}

public sealed class DailySceneGate
{
    private const uint OverviewTitleBarPanelId = 1905439488u;
    private const uint TeamSelectionTitleBarPanelId = 1883068160u;
    private const uint MatchPlayerReportPanelId = 2386148096u;

    private static readonly string[] ForbiddenSceneTokens =
    {
        "matchplayback",
        "changingroom",
        "loading",
    };

    private static readonly string[] ForbiddenPanelTokens =
    {
        "teamselectiontitlebar",
        "fullscreenexperiencetitlebar",
        "overviewprototype",
        "matchloadingscreen",
        "halftimeteamreport",
        "fulltimeteamreport",
        "halftimepanel",
        "matchplayerreport",
        "instantresultpanel",
    };

    private static readonly string[] ForbiddenLayerTokens =
    {
        "fullscreenmatchsimulation",
        "menubodymatch",
        "loadingscreen",
        "processingcard",
    };

    private Il2CppSystem.Collections.Generic.List<DocumentHandle>? _docHandlesScratch;
    private Il2CppSystem.Collections.Generic.List<PanelManager.LayerInfo>? _layersScratch;
    private float _nextControllerCheck;
    private bool _hasLiveMatchController;
    private int _lastSceneCount = -1;
    private UIDocument? _lastTopbarDoc;

    public bool IsDailyScreen(float nowSeconds)
    {
        try
        {
            return FMUtilities.IsMainGameScene() && !FMUtilities.IsMatchScene() && !FMUtilities.IsLoadingScene()
                && !HasForbiddenLoadedScene()
                && !HasLiveMatchController(nowSeconds)
                && CheckPanelManagerDailyState();
        }
        catch
        {
            return false;
        }
    }

    public TopbarMountTarget? FindTopbarTarget()
    {
        try
        {
            if (TryBuildTopbarTarget(_lastTopbarDoc, out TopbarMountTarget cached)) return cached;
            _lastTopbarDoc = null;
            var docs = UnityEngine.Object.FindObjectsOfType(Il2CppType.Of<UIDocument>());
            if (docs == null) return null;
            for (int i = 0; i < docs.Length; i++)
            {
                var doc = docs[i]?.TryCast<UIDocument>();
                if (!TryBuildTopbarTarget(doc, out TopbarMountTarget found)) continue;
                _lastTopbarDoc = doc;
                return found;
            }
        }
        catch
        {
        }
        return null;
    }

    private static bool TryBuildTopbarTarget(UIDocument? doc, out TopbarMountTarget target)
    {
        target = default;
        try
        {
            if (!IsUnityAlive(doc) || !doc!.isActiveAndEnabled) return false;
            VisualElement? root = doc.rootVisualElement;
            if (!IsIl2CppAlive(root)) return false;
            VisualElement? menu = UQueryExtensions.Q(root!, "NonDiageticMenu", (string?)null);
            if (!IsIl2CppAlive(menu)) return false;
            VisualElement? anchor = UQueryExtensions.Q(menu!, "GlobalSearchTutorialAnchor", (string?)null);
            if (!IsIl2CppAlive(anchor)) return false;
            Rect b = menu!.worldBound;
            if (float.IsNaN(b.x) || b.x <= -1000f || b.width <= 0f) return false;
            VisualElement? mainNav = UQueryExtensions.Q(root!, "MainNav", (string?)null);
            bool isLight = IsIl2CppAlive(mainNav) && mainNav!.ClassListContains("nav-on-light");
            target = new TopbarMountTarget
            {
                Document = doc,
                Menu = menu,
                SearchAnchor = anchor!,
                IsLightTheme = isLight,
            };
            return true;
        }
        catch
        {
            return false;
        }
    }

    public UIDocument? FindFallbackOverlayDocument()
    {
        try
        {
            var docs = UnityEngine.Object.FindObjectsOfType(Il2CppType.Of<UIDocument>());
            if (docs == null) return null;
            UIDocument? firstGood = null;
            for (int i = 0; i < docs.Length; i++)
            {
                var doc = docs[i]?.TryCast<UIDocument>();
                if (!IsUnityAlive(doc) || !doc!.isActiveAndEnabled) continue;
                VisualElement? root = doc.rootVisualElement;
                if (!IsIl2CppAlive(root)) continue;
                Rect b = root!.worldBound;
                if (float.IsNaN(b.x) || b.x <= -1000f || b.width < 300f || b.height < 200f) continue;
                if (UQueryExtensions.Q(root, "MainNav", (string?)null) != null) return doc;
                if (firstGood == null) firstGood = doc;
            }
            return firstGood;
        }
        catch
        {
            return null;
        }
    }

    private bool HasLiveMatchController(float nowSeconds)
    {
        int scenes = SceneManager.sceneCount;
        if (nowSeconds >= _nextControllerCheck || scenes != _lastSceneCount)
        {
            _lastSceneCount = scenes;
            _nextControllerCheck = nowSeconds + 1.5f;
            try
            {
                var found = UnityEngine.Object.FindObjectsOfType(Il2CppType.Of<MatchPlaybackController>());
                _hasLiveMatchController = found != null && found.Length > 0;
            }
            catch
            {
                _hasLiveMatchController = true;
            }
        }
        return _hasLiveMatchController;
    }

    private static bool HasForbiddenLoadedScene()
    {
        int count = SceneManager.sceneCount;
        for (int i = 0; i < count; i++)
        {
            string name = SceneManager.GetSceneAt(i).name ?? string.Empty;
            string low = name.ToLowerInvariant();
            for (int j = 0; j < ForbiddenSceneTokens.Length; j++)
            {
                if (low.Contains(ForbiddenSceneTokens[j], StringComparison.Ordinal))
                {
                    return true;
                }
            }
        }
        return false;
    }

    private bool CheckPanelManagerDailyState()
    {
        if (!PanelManager.Exists()) return false;
        PanelManager? mgr = PanelManager.Instance;
        if (!IsUnityAlive(mgr)) return false;

        _docHandlesScratch ??= new Il2CppSystem.Collections.Generic.List<DocumentHandle>();
        _layersScratch ??= new Il2CppSystem.Collections.Generic.List<PanelManager.LayerInfo>();
        _docHandlesScratch.Clear();
        mgr!.GetDocumentHandles(_docHandlesScratch);

        bool overviewVisible = false;
        int docCount = _docHandlesScratch.Count;
        for (int d = 0; d < docCount; d++)
        {
            _layersScratch.Clear();
            mgr.GetLayersForDocument(_docHandlesScratch[d], _layersScratch);
            int layerCount = _layersScratch.Count;
            for (int l = 0; l < layerCount; l++)
            {
                PanelManager.LayerInfo? li = _layersScratch[l];
                if (!IsIl2CppAlive(li)) continue;

                var openList = li!.Open;
                if (!IsIl2CppAlive(openList)) continue;
                int openCount = openList!.Count;
                if (openCount == 0) continue;

                string layerDesc = TryReadLayerName(li).ToLowerInvariant();
                bool forbiddenLayer = ContainsAny(layerDesc, ForbiddenLayerTokens);

                for (int p = 0; p < openCount; p++)
                {
                    SI.Bindable.Panel? panel = openList[p];
                    if (!IsVisiblePanel(panel)) continue;
                    if (forbiddenLayer)
                    {
                        ClearScratch();
                        return false;
                    }

                    uint pid = GetPanelUidSafe(panel!);
                    if (pid == OverviewTitleBarPanelId)
                    {
                        overviewVisible = true;
                        continue;
                    }
                    if (pid == TeamSelectionTitleBarPanelId || pid == MatchPlayerReportPanelId)
                    {
                        ClearScratch();
                        return false;
                    }

                    var (pidName, instName) = GetPanelNamesSafe(panel!);
                    string desc = CombineLower(pidName, instName);
                    if (ContainsAny(desc, ForbiddenPanelTokens))
                    {
                        ClearScratch();
                        return false;
                    }
                    if (pidName.Contains("overviewtitlebar", StringComparison.OrdinalIgnoreCase))
                    {
                        overviewVisible = true;
                        continue;
                    }
                }
            }
        }

        ClearScratch();
        return overviewVisible;
    }

    private void ClearScratch()
    {
        _layersScratch?.Clear();
        _docHandlesScratch?.Clear();
    }

    private static string TryReadLayerName(PanelManager.LayerInfo li)
    {
        try
        {
            PanelLayerSettings.Layer? layer = li.Layer;
            if (!IsIl2CppAlive(layer)) return string.Empty;
            return layer!.Name ?? string.Empty;
        }
        catch
        {
            return string.Empty;
        }
    }

    private static bool IsVisiblePanel(SI.Bindable.Panel? panel)
    {
        if (!IsIl2CppAlive(panel)) return false;
        try
        {
            if (!panel!.IsVisible) return false;
            var rs = panel.resolvedStyle;
            if (rs.display == DisplayStyle.None || rs.visibility == Visibility.Hidden)
            {
                return false;
            }
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static uint GetPanelUidSafe(SI.Bindable.Panel panel)
    {
        try
        {
            PanelID? panelId = panel.PanelID;
            return IsUnityAlive(panelId) ? panelId!.ID : 0u;
        }
        catch
        {
            return 0u;
        }
    }

    private static (string PidName, string InstName) GetPanelNamesSafe(SI.Bindable.Panel panel)
    {
        string pidName = string.Empty;
        string instName = string.Empty;
        try
        {
            PanelID? panelId = panel.PanelID;
            if (IsUnityAlive(panelId)) pidName = panelId!.name ?? string.Empty;
        }
        catch { }
        try { instName = panel.InstanceName ?? string.Empty; } catch { }
        return (pidName, instName);
    }

    private static string CombineLower(string a, string b)
    {
        if (string.IsNullOrEmpty(a)) return b.ToLowerInvariant();
        if (string.IsNullOrEmpty(b)) return a.ToLowerInvariant();
        return (a + " " + b).ToLowerInvariant();
    }

    internal static bool IsIl2CppAlive(Il2CppObjectBase? obj)
    {
        if (ReferenceEquals(obj, null)) return false;
        try
        {
            return !obj.WasCollected && obj.Pointer != IntPtr.Zero;
        }
        catch
        {
            return false;
        }
    }

    internal static bool IsUnityAlive(UnityEngine.Object? obj)
    {
        if (ReferenceEquals(obj, null)) return false;
        try
        {
            return !obj.WasCollected && obj.Pointer != IntPtr.Zero && obj != null;
        }
        catch
        {
            return false;
        }
    }

    private static bool ContainsAny(string text, string[] tokens)
    {
        if (string.IsNullOrEmpty(text)) return false;
        for (int i = 0; i < tokens.Length; i++)
        {
            if (text.Contains(tokens[i], StringComparison.Ordinal)) return true;
        }
        return false;
    }
}

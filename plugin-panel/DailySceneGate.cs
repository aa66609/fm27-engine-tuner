#nullable enable

using System;
using System.Collections.Generic;
using FM.Match;
using FM.UI;
using Il2CppInterop.Runtime;
using SI.Bindable;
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

    private float _nextControllerCheck;
    private bool _hasLiveMatchController;

    public bool IsDailyScreen(float nowSeconds)
    {
        try
        {
            if (!FMUtilities.IsMainGameScene() || FMUtilities.IsMatchScene() || FMUtilities.IsLoadingScene())
            {
                return false;
            }
            if (HasForbiddenLoadedScene())
            {
                return false;
            }
            if (HasLiveMatchController(nowSeconds))
            {
                return false;
            }
            if (!CheckPanelManagerDailyState())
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

    public TopbarMountTarget? FindTopbarTarget()
    {
        try
        {
            var docs = UnityEngine.Object.FindObjectsOfType(Il2CppType.Of<UIDocument>());
            if (docs == null) return null;
            for (int i = 0; i < docs.Length; i++)
            {
                var doc = docs[i]?.TryCast<UIDocument>();
                if (doc == null || !doc.isActiveAndEnabled) continue;
                VisualElement? root = doc.rootVisualElement;
                if (root == null) continue;
                VisualElement? menu = UQueryExtensions.Q(root, "NonDiageticMenu", (string?)null);
                if (menu == null) continue;
                VisualElement? anchor = UQueryExtensions.Q(menu, "GlobalSearchTutorialAnchor", (string?)null);
                if (anchor == null) continue;
                Rect b = menu.worldBound;
                if (float.IsNaN(b.x) || b.x <= -1000f || b.width <= 0f) continue;
                VisualElement? mainNav = UQueryExtensions.Q(root, "MainNav", (string?)null);
                bool isLight = mainNav != null && mainNav.ClassListContains("nav-on-light");
                return new TopbarMountTarget
                {
                    Document = doc,
                    Menu = menu,
                    SearchAnchor = anchor,
                    IsLightTheme = isLight,
                };
            }
        }
        catch
        {
        }
        return null;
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
                if (doc == null || !doc.isActiveAndEnabled) continue;
                VisualElement? root = doc.rootVisualElement;
                if (root == null) continue;
                Rect b = root.worldBound;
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

    public void InvalidateMatchControllerCache()
    {
        _nextControllerCheck = 0f;
    }

    private bool HasLiveMatchController(float nowSeconds)
    {
        if (nowSeconds >= _nextControllerCheck)
        {
            _nextControllerCheck = nowSeconds + 0.35f;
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

    private static bool CheckPanelManagerDailyState()
    {
        PanelManager? mgr = PanelManager.Instance;
        if (mgr == null) return false;
        var openList = new Il2CppSystem.Collections.Generic.List<SI.Bindable.Panel>();
        mgr.GetAllOpenPanels(openList);
        bool overviewVisible = false;
        int n = openList.Count;
        for (int i = 0; i < n; i++)
        {
            SI.Bindable.Panel? panel = openList[i];
            if (panel == null || !panel.IsVisible) continue;
            PanelID? panelId = panel.PanelID;
            uint pid = panelId != null ? panelId.ID : 0u;
            if (pid == OverviewTitleBarPanelId)
            {
                overviewVisible = true;
                continue;
            }
            if (pid == TeamSelectionTitleBarPanelId || pid == MatchPlayerReportPanelId)
            {
                return false;
            }
            string pidName = panelId != null ? (panelId.name ?? panelId.ToString() ?? string.Empty) : string.Empty;
            string instName = panel.InstanceName ?? string.Empty;
            string desc = (pidName + " " + instName).ToLowerInvariant();
            if (ContainsAny(desc, ForbiddenPanelTokens))
            {
                return false;
            }
            string layerDesc = TryDescribeLayer(mgr, panel).ToLowerInvariant();
            if (ContainsAny(layerDesc, ForbiddenLayerTokens))
            {
                return false;
            }
        }
        return overviewVisible;
    }

    private static string TryDescribeLayer(PanelManager mgr, SI.Bindable.Panel panel)
    {
        try
        {
            if (mgr.TryGetLayerInfoForPanel(panel, out PanelManager.LayerInfo layerInfo) && layerInfo != null)
            {
                return layerInfo.Layer.ToString();
            }
        }
        catch
        {
        }
        return string.Empty;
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

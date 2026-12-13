#nullable enable

using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using BepInEx.Configuration;
using BepInEx.Logging;
using SI.Input;
using UnityEngine;
using UnityEngine.InputSystem;
using UnityEngine.UIElements;

namespace FM27EngineTuner.Panel;

public sealed partial class PanelController : MonoBehaviour
{
    private const uint WriteTimeoutMs = 2000u;
    private const float PollIntervalSeconds = 0.45f;
    private const float ArmedRemoveSeconds = 3.0f;
    private const string InputRequesterKey = "FM27EngineTuner.Panel.Search";

    private ManualLogSource? _log;
    private NativePanelBridge? _bridge;
    private ConfigEntry<string>? _cfgHotkey;
    private ConfigEntry<string>? _cfgLanguage;
    private ConfigEntry<string>? _cfgCreateMode;

    private readonly PanelI18n _i18n = new();
    private readonly DailySceneGate _gate = new();
    private readonly SquadBinder _squad = new();
    private readonly HeroesAndEditViews _heroesViews = new();
    private readonly PickAndCompareViews _pickCompareViews = new();
    private readonly SettingsView _settingsView = new();
    private readonly ConcurrentQueue<Action> _mainQueue = new();
    private readonly HashSet<uint> _notifiedMissingUids = new();

    private TopbarEntry? _topbarEntry;
    private PanelShellRefs? _shell;
    private UIDocument? _overlayDoc;

    private PanelHotkeyBinding _hotkey = PanelHotkeyBinding.Default;
    private PanelTab _activeTab = PanelTab.Heroes;
    private bool _isOpen;
    private bool _hasOpenedOnce;
    private bool _isDailyVisible;
    private bool _isSaving;
    private bool _isCapturingHotkey;
    private bool _searchFocused;
    private bool _focusSearchNext;
    private bool _notifiedHookDisabled;
    private float _nextPollTime;
    private float _armedExpireTime;

    private PanelSnapshotDto? _snapshot;
    private HookStateDto? _hookState;
    private ResolvedTargetsDto? _targets;
    private string _searchQuery = string.Empty;
    private uint? _armedRemoveUid;
    private uint? _editingUid;
    private bool _editDrawerCollapsed;
    private HeroPlayerDto? _editDraft;
    private HeroPlayerDto? _editBaseline;
    private HeroConfigDto? _editSnapshotConfig;
    private ulong _editSnapshotFp;
    private PendingWriteConflict? _pendingConflict;
    private PanelToast? _toast;
    private bool _uiDirty;
    private bool _pickPreserveRefreshDirty;

    public PanelController(IntPtr ptr) : base(ptr) { }

    internal void Initialize(
        ManualLogSource log,
        NativePanelBridge bridge,
        ConfigEntry<string> cfgHotkey,
        ConfigEntry<string> cfgLanguage,
        ConfigEntry<string> cfgCreateMode)
    {
        _log = log;
        _bridge = bridge;
        _cfgHotkey = cfgHotkey;
        _cfgLanguage = cfgLanguage;
        _cfgCreateMode = cfgCreateMode;
        _hotkey = PanelHotkeyBinding.ParseOrDefault(cfgHotkey.Value);
        _i18n.Load(bridge, cfgLanguage.Value, false);
        _topbarEntry = new TopbarEntry(TogglePanel);
        _squad.Attach(() => RequestUiRefresh(true));
        RefreshNativeReadOnly();
    }

    private void Update()
    {
        DrainMainThreadQueue();
        if (_bridge == null || _topbarEntry == null) return;

        float now = Time.unscaledTime;
        if (_armedRemoveUid.HasValue && now >= _armedExpireTime)
        {
            _armedRemoveUid = null;
            RequestUiRefresh(true);
        }
        if (_toast != null && _toast.ExpireTime > 0 && now >= _toast.ExpireTime)
        {
            _toast = null;
            RequestUiRefresh(true);
        }

        if (now >= _nextPollTime)
        {
            _nextPollTime = now + PollIntervalSeconds;
            PollDailyState(now);
        }

        HandleKeyboardInput();

        if (_isOpen && _hasOpenedOnce)
        {
            _squad.EnsureLoaded(now);
        }
        if (_isOpen && (_uiDirty || _pickPreserveRefreshDirty))
        {
            FlushPendingUiRefresh();
        }
    }

    private void OnDisable()
    {
        ReleaseInputBlock();
        _squad.Dispose();
        DetachOverlay();
        _topbarEntry?.Detach();
    }

    private void OnDestroy()
    {
        ReleaseInputBlock();
        _squad.Dispose();
        DetachOverlay();
        _topbarEntry?.Detach();
        PanelIcons.DisposeAll();
    }

    private void PollDailyState(float now)
    {
        if (_bridge == null || _topbarEntry == null) return;
        bool isDaily = _gate.IsDailyScreen(now);
        if (!isDaily)
        {
            if (_isDailyVisible || _isOpen)
            {
                _isDailyVisible = false;
                ClosePanelKeepDraft();
                ReleaseInputBlock();
                _topbarEntry.Hide();
            }
            return;
        }

        _isDailyVisible = true;
        if (!_bridge.HasReadApi)
        {
            _bridge.TryBind();
        }
        bool langChanged = _cfgLanguage != null && _i18n.SyncLanguageIfChanged(_bridge, _cfgLanguage.Value, true);

        TopbarMountTarget? target = _gate.FindTopbarTarget();
        if (target.HasValue)
        {
            _topbarEntry.EnsureMounted(target.Value);
        }
        else
        {
            _topbarEntry.Detach();
        }

        bool dataChanged = RefreshNativeReadOnly();
        UpdateTopbarEntryVisual();

        if (_hookState != null && _hookState.Disabled)
        {
            ReleaseInputBlock();
            if (!_notifiedHookDisabled)
            {
                _notifiedHookDisabled = true;
                ShowToast(PanelToastKind.Warn, _i18n.T("toast.hook_disabled"), _i18n.T("toast.hook_disabled_body"), 0);
            }
        }
        if (_isOpen)
        {
            _squad.RefreshViewingPlayer();
            EnsureOverlayMounted();
            if (langChanged || dataChanged)
            {
                RequestUiRefresh(!langChanged);
            }
        }
    }

    private void HandleKeyboardInput()
    {
        if (!_isDailyVisible) return;
        Keyboard? kb = Keyboard.current;
        if (kb == null) return;

        if (_isCapturingHotkey)
        {
            if (PanelHotkeyBinding.TryCaptureFromKeyboard(kb, out var captured, out bool cancelled))
            {
                _isCapturingHotkey = false;
                _hotkey = captured;
                if (_cfgHotkey != null) _cfgHotkey.Value = captured.Format();
                RequestUiRefresh(false);
                UpdateTopbarEntryVisual();
            }
            else if (cancelled)
            {
                _isCapturingHotkey = false;
                RequestUiRefresh(false);
            }
            return;
        }

        if (_searchFocused) return;
        if (_hotkey.WasPressedThisFrame(kb))
        {
            TogglePanel();
        }
    }

    private void TogglePanel()
    {
        if (!_isDailyVisible) return;
        if (_isOpen) ClosePanelKeepDraft();
        else OpenPanel();
    }

    private void OpenPanel()
    {
        _isOpen = true;
        _hasOpenedOnce = true;
        _squad.EnsureLoaded(Time.unscaledTime);
        RefreshNativeReadOnly();
        if (!EnsureOverlayMounted() || _shell == null)
        {
            _isOpen = false;
            UpdateTopbarEntryVisual();
            return;
        }
        _uiDirty = true;
        UpdateTopbarEntryVisual();
    }

    private void ClosePanelKeepDraft()
    {
        _isOpen = false;
        _isCapturingHotkey = false;
        _searchFocused = false;
        ReleaseInputBlock();
        if (_shell != null)
        {
            _shell.Root.style.display = DisplayStyle.None;
        }
        UpdateTopbarEntryVisual();
    }

    private bool EnsureOverlayMounted()
    {
        UIDocument? hostDoc = null;
        if (_topbarEntry != null)
        {
            UIDocument? mounted = _topbarEntry.MountedDocument;
            if (mounted != null && mounted.isActiveAndEnabled && mounted.rootVisualElement != null)
            {
                hostDoc = mounted;
            }
        }
        if (hostDoc == null)
        {
            TopbarMountTarget? top = _gate.FindTopbarTarget();
            if (top.HasValue && top.Value.Document != null
                && top.Value.Document.isActiveAndEnabled
                && top.Value.Document.rootVisualElement != null)
            {
                hostDoc = top.Value.Document;
            }
        }
        if (hostDoc == null)
        {
            hostDoc = _gate.FindFallbackOverlayDocument();
        }
        VisualElement? hostRoot = hostDoc != null && hostDoc.isActiveAndEnabled ? hostDoc.rootVisualElement : null;
        if (hostDoc == null || hostRoot == null) return false;

        if (_shell != null
            && _overlayDoc != null
            && _overlayDoc.Pointer == hostDoc.Pointer
            && _shell.Root.parent != null
            && _shell.Root.parent.Pointer == hostRoot.Pointer
            && _shell.Root.panel != null)
        {
            _shell.Root.style.display = DisplayStyle.Flex;
            AnchorOverlay();
            return true;
        }

        DetachOverlay();
        _overlayDoc = hostDoc;
        _shell = PanelShellBuilder.Build(ClosePanelKeepDraft);
        hostRoot.Add(_shell.Root);
        _uiDirty = true;
        AnchorOverlay();
        return true;
    }

    private void DetachOverlay()
    {
        if (_shell != null)
        {
            _shell.Root.RemoveFromHierarchy();
            _shell = null;
        }
        _overlayDoc = null;
    }

    private void AnchorOverlay()
    {
        if (_shell == null || _overlayDoc == null || !_overlayDoc.isActiveAndEnabled) return;
        VisualElement? root = _overlayDoc.rootVisualElement;
        if (root == null) return;
        PanelShellBuilder.PositionAnchored(_shell.Root, _topbarEntry?.GetWorldBound(), root.worldBound);
    }

    private bool RefreshNativeReadOnly()
    {
        if (_bridge == null || !_bridge.HasReadApi) return false;
        PanelSnapshotDto? prevSnap = _snapshot;
        HookStateDto? prevHook = _hookState;

        byte lang = _i18n.ActiveLangCode;
        _snapshot = _bridge.ReadSnapshot(lang);
        _hookState = _bridge.ReadHookState(lang);
        if (_activeTab == PanelTab.Compare && _bridge.HasResolveTargetsApi)
        {
            _targets = _bridge.ResolveTargets(lang);
        }

        return !PanelSnapshotDto.SameState(prevSnap, _snapshot)
            || !HookStateDto.SameDisplayState(prevHook, _hookState);
    }

    private HeroConfigDto CurrentConfigOrEmpty() => _snapshot?.Config ?? new HeroConfigDto();

    private void UpdateTopbarEntryVisual()
    {
        if (_topbarEntry == null || _bridge == null) return;
        TopbarEntryState state;
        int? count = null;
        if (!_bridge.HasReadApi)
        {
            state = TopbarEntryState.NeedsUpdate;
        }
        else if (_hookState != null && !_hookState.IsActive)
        {
            state = TopbarEntryState.Inactive;
            count = CurrentConfigOrEmpty().Players.Count;
        }
        else if (_isSaving)
        {
            state = TopbarEntryState.Saving;
            count = CurrentConfigOrEmpty().Players.Count;
        }
        else
        {
            HeroConfigDto cfg = CurrentConfigOrEmpty();
            count = cfg.Players.Count;
            bool warn = (_snapshot == null || _snapshot.IsUnusable)
                || (_hookState != null && (_hookState.HeroStaleInvalid || _hookState.Disabled))
                || (_hookState != null && _hookState.HasHeroLoaded && !_hookState.MatchesConfig(cfg))
                || _pendingConflict != null
                || CountDraftChanges() > 0;
            state = warn ? TopbarEntryState.Warn : TopbarEntryState.Synced;
        }
        _topbarEntry.UpdateVisual(_i18n, state, count, _isOpen, _hotkey.Format());
    }

    private void DrainMainThreadQueue()
    {
        while (_mainQueue.TryDequeue(out Action? work))
        {
            try
            {
                work();
            }
            catch (Exception ex)
            {
                _log?.LogError($"Panel UI callback error: {ex}");
            }
        }
    }

    private void AcquireInputBlock()
    {
        try
        {
            SI.Input.InputManager? mgr = SI.Input.InputManager.Exists() ? SI.Input.InputManager.Instance : null;
            if (mgr != null)
            {
                mgr.BlockInput(new InputRequestKey(this, InputRequesterKey));
            }
        }
        catch
        {
        }
    }

    private void ReleaseInputBlock()
    {
        try
        {
            SI.Input.InputManager? mgr = SI.Input.InputManager.Exists() ? SI.Input.InputManager.Instance : null;
            if (mgr != null)
            {
                mgr.RemoveAllInputBlockRequestsFromRequester(this);
            }
        }
        catch
        {
        }
    }
}

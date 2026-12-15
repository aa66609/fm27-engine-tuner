#nullable enable

using System;
using UnityEngine;
using UnityEngine.UIElements;

namespace FM27EngineTuner.Panel;

public sealed partial class PanelRuntime
{
    private void RequestUiRefresh(bool preserveFocusedPickSearch = true)
    {
        if (!_isOpen) return;
        if (!preserveFocusedPickSearch)
        {
            _uiDirty = true;
            _pickPreserveRefreshDirty = false;
        }
        else if (!_uiDirty)
        {
            _pickPreserveRefreshDirty = true;
        }
    }

    private void FlushPendingUiRefresh()
    {
        NotifyMissingSquadHeroIfAny(CurrentConfigOrEmpty());
        if (_uiDirty)
        {
            _uiDirty = false;
            _pickPreserveRefreshDirty = false;
            RebuildOverlay();
            return;
        }
        _pickPreserveRefreshDirty = false;
        if (_activeTab == PanelTab.Pick && _searchFocused && _shell != null)
        {
            HeroConfigDto cfg = CurrentConfigOrEmpty();
            int unsaved = CountDraftChanges();
            UpdateSyncRail(cfg, unsaved);
            RebuildSheetAndToastSlots(unsaved);
            if (_pickCompareViews.RefreshPickResults(BuildStateView(cfg, unsaved), BuildViewActions()))
            {
                return;
            }
        }
        RebuildOverlay();
    }

    private void NotifyMissingSquadHeroIfAny(HeroConfigDto cfg)
    {
        if (_toast != null || !_squad.IsReady || _snapshot == null || !_snapshot.Ok || _snapshot.State != "valid")
        {
            return;
        }
        foreach (HeroPlayerDto p in cfg.Players)
        {
            if (_squad.FindByUid(p.Uid) == null && _notifiedMissingUids.Add(p.Uid))
            {
                _toast = new PanelToast
                {
                    Kind = PanelToastKind.Warn,
                    Title = _i18n.T("toast.not_found"),
                    Body = _i18n.TF("toast.not_found_body", ("uid", p.Uid.ToString())),
                    ExpireTime = 0,
                };
                return;
            }
        }
    }

    private void RebuildOverlay()
    {
        if (_shell == null || _bridge == null) return;
        PanelShellBuilder.RefreshChromeFonts(_shell);
        HeroConfigDto cfg = CurrentConfigOrEmpty();
        int unsaved = CountDraftChanges();

        _shell.SubtitleLabel.text = _i18n.T("panel.subtitle");
        _shell.HotkeyPillLabel.text = _hotkey.Format();
        _shell.CloseButton.text = _i18n.T("panel.close");
        _shell.CloseHintLabel.text = _i18n.TF("panel.close_hint", ("hotkey", _hotkey.Format()));

        UpdateSyncRail(cfg, unsaved);

        _shell.TabsHost.Clear();
        _shell.TabsHost.Add(PanelStyles.MakeSegmentedRow(new[]
        {
            (_i18n.T("panel.tab.heroes"), _activeTab == PanelTab.Heroes, true, (Action)(() => SwitchTab(PanelTab.Heroes))),
            (_i18n.T("panel.tab.pick"), _activeTab == PanelTab.Pick, true, (Action)(() => SwitchTab(PanelTab.Pick))),
            (_i18n.T("panel.tab.compare"), _activeTab == PanelTab.Compare, true, (Action)(() => SwitchTab(PanelTab.Compare))),
            (_i18n.T("panel.tab.settings"), _activeTab == PanelTab.Settings, true, (Action)(() => SwitchTab(PanelTab.Settings))),
        }));
        var searchBtn = PanelStyles.MakeIconBoxButton("search", () =>
        {
            if (_activeTab == PanelTab.Pick && _pickCompareViews.FocusSearchField()) return;
            _focusSearchNext = true;
            SwitchTab(PanelTab.Pick);
        }, true, true);
        searchBtn.tooltip = _i18n.T("panel.search");
        searchBtn.style.marginLeft = 8;
        _shell.TabsHost.Add(searchBtn);

        bool shouldFocusSearch = _focusSearchNext && _activeTab == PanelTab.Pick;
        PanelStateView stView = BuildStateView(cfg, unsaved);
        _focusSearchNext = false;

        PanelViewActions actions = BuildViewActions();
        _shell.ScrollBody.Clear();
        VisualElement content = _activeTab switch
        {
            PanelTab.Pick => _pickCompareViews.BuildPickTab(stView, actions),
            PanelTab.Compare => _pickCompareViews.BuildCompareTab(stView, actions),
            PanelTab.Settings => _settingsView.Build(stView, actions),
            _ => _heroesViews.BuildHeroesTab(stView, actions),
        };
        _shell.ScrollBody.Add(content);
        if (shouldFocusSearch)
        {
            _pickCompareViews.FocusSearchField();
        }

        RebuildSheetAndToastSlots(unsaved);
    }

    private void RebuildSheetAndToastSlots(int unsaved)
    {
        if (_shell == null) return;
        _shell.SheetSlot.Clear();
        if (_pendingConflict != null)
        {
            PendingWriteConflict c = _pendingConflict;
            _shell.SheetSlot.Add(PanelShellBuilder.BuildChangedSheet(
                _i18n, c, _isSaving,
                () =>
                {
                    if (_isSaving || _bridge == null) return;
                    _pendingConflict = null;
                    RunApplyOp(c.OpJson, c.PlayerName, c.PresetLabel, c.OnSuccess, c.RemovedUid);
                },
                () =>
                {
                    if (_isSaving) return;
                    _pendingConflict = null;
                    RequestUiRefresh(true);
                    UpdateTopbarEntryVisual();
                }));
        }
        else if (unsaved > 0 && _editingUid.HasValue && _editDraft != null)
        {
            _shell.SheetSlot.Add(PanelShellBuilder.BuildEditSaveBar(
                _i18n, unsaved, _isSaving, DiscardEditDraft, SaveEditDraft));
        }

        _shell.ToastSlot.Clear();
        if (_toast != null)
        {
            _shell.ToastSlot.Add(PanelShellBuilder.BuildToast(_i18n, _toast, () => { _toast = null; RequestUiRefresh(true); }));
        }
    }

    private void UpdateSyncRail(HeroConfigDto cfg, int unsaved)
    {
        if (_shell == null || _bridge == null) return;
        Color dotCol = PanelStyles.Accent;
        Color statusCol = PanelStyles.Ink;
        string status;
        string detail;
        string modeTiming = cfg.Mode switch
        {
            "on" => _i18n.T("sync.next_match"),
            "observe" => _i18n.T("sync.mode_observe"),
            _ => _i18n.T("sync.mode_off"),
        };
        string timing = modeTiming;

        if (!_bridge.HasReadApi)
        {
            dotCol = PanelStyles.Ghost;
            status = _i18n.T("sync.needs_update");
            detail = _i18n.T("sync.no_panel_api");
            timing = string.Empty;
        }
        else if (_hookState != null && !_hookState.IsActive)
        {
            dotCol = PanelStyles.Ghost;
            status = _i18n.T("settings.status.hook");
            detail = _i18n.T("settings.api_missing");
            timing = string.Empty;
        }
        else if (_pendingConflict != null)
        {
            dotCol = PanelStyles.Warn;
            statusCol = PanelStyles.Warn;
            status = _i18n.T("sync.pending");
            detail = _i18n.T("sync.waiting");
        }
        else if (unsaved > 0)
        {
            dotCol = PanelStyles.Warn;
            statusCol = PanelStyles.Warn;
            status = _i18n.TF("sync.unsaved", ("n", unsaved.ToString()));
            detail = string.Empty;
            timing = cfg.Mode == "on" ? _i18n.T("sync.after_save") : modeTiming;
        }
        else if (_snapshot == null || _snapshot.IsUnusable)
        {
            dotCol = PanelStyles.Warn;
            statusCol = PanelStyles.Warn;
            status = _snapshot?.State == "invalid" ? _i18n.T("heroes.invalid_title") : _i18n.T("toast.io");
            detail = _hookState != null && _hookState.HeroStaleInvalid
                ? _i18n.T("sync.hook_stale")
                : (_snapshot?.FirstError ?? _snapshot?.Message ?? _i18n.T("settings.file_unreadable"));
            timing = string.Empty;
        }
        else if (_hookState != null && _hookState.Disabled)
        {
            dotCol = PanelStyles.Warn;
            statusCol = PanelStyles.Warn;
            status = _i18n.T("toast.hook_disabled");
            detail = string.Empty;
            timing = string.Empty;
        }
        else if (_hookState != null && _hookState.HeroStaleInvalid)
        {
            dotCol = PanelStyles.Warn;
            statusCol = PanelStyles.Warn;
            status = _i18n.T("sync.hook_stale");
            detail = _i18n.TCount("sync.file_only", cfg.Players.Count, ("file", cfg.Players.Count.ToString()));
        }
        else if (_hookState != null && _hookState.HasHeroLoaded && !_hookState.MatchesConfig(cfg))
        {
            dotCol = PanelStyles.Warn;
            statusCol = PanelStyles.Warn;
            status = _i18n.T("sync.hook_stale");
            detail = _i18n.TCount("sync.counts", cfg.Players.Count, ("file", cfg.Players.Count.ToString()), ("hook", _hookState.HeroLoadedCount.ToString()));
        }
        else if (cfg.Players.Count == 0)
        {
            dotCol = PanelStyles.Ghost;
            status = _i18n.T("sync.empty");
            detail = _squad.IsRetrying(Time.unscaledTime) ? _i18n.T("sync.squad_loading") : string.Empty;
        }
        else
        {
            if (cfg.Mode != "on")
            {
                dotCol = PanelStyles.Ghost;
            }
            status = _i18n.T("sync.in_sync");
            detail = _hookState != null && _hookState.HasHeroLoaded
                ? _i18n.TCount("sync.counts", cfg.Players.Count, ("file", cfg.Players.Count.ToString()), ("hook", _hookState.HeroLoadedCount.ToString()))
                : _i18n.TCount("sync.file_only", cfg.Players.Count, ("file", cfg.Players.Count.ToString()));
        }

        _shell.SyncDot.style.backgroundColor = dotCol;
        _shell.SyncStatusLabel.style.color = statusCol;
        _shell.SyncStatusLabel.text = status;
        _shell.SyncDetailLabel.text = detail;
        _shell.SyncTimingLabel.text = timing;
    }

    private PanelViewActions BuildViewActions() => new()
    {
        SetMode = mode =>
        {
            string op = PanelJsonWriter.EncodeSetMode(mode, _cfgCreateMode?.Value ?? "observe");
            RunApplyOp(op, string.Empty, _i18n.ModeLabel(mode), outcome =>
            {
                string effectiveMode = outcome.Config?.Mode ?? mode;
                int count = outcome.Config?.Players.Count ?? 0;
                string body = effectiveMode switch
                {
                    "on" => _i18n.TCount("toast.mode_set_body", count, ("n", count.ToString())),
                    "observe" => _i18n.T("toast.mode_set_observe_body"),
                    _ => _i18n.T("toast.mode_set_off_body"),
                };
                ShowToast(
                    PanelToastKind.Ok,
                    _i18n.TF("toast.mode_set", ("mode", _i18n.ModeLabel(effectiveMode))),
                    body,
                    4.0);
            });
        },
        SetPreset = (uid, name, preset) =>
        {
            string presetLabel = _i18n.PresetLabel(preset);
            string op = PanelJsonWriter.EncodeSetPreset(uid, preset, null, _cfgCreateMode?.Value ?? "observe");
            RunApplyOp(op, name, presetLabel, _ =>
            {
                ShowToast(PanelToastKind.Ok, _i18n.TF("toast.preset_set", ("name", name), ("preset", presetLabel)), string.Empty, 4.0);
            });
        },
        ClickRemove = (uid, name) =>
        {
            if (_armedRemoveUid != uid)
            {
                _armedRemoveUid = uid;
                _armedExpireTime = Time.unscaledTime + ArmedRemoveSeconds;
                RequestUiRefresh(true);
                return;
            }
            _armedRemoveUid = null;
            string op = PanelJsonWriter.EncodeRemove(uid);
            RunApplyOp(op, name, string.Empty, _ =>
            {
                ShowToast(PanelToastKind.Ok, _i18n.TF("toast.removed", ("name", name)), string.Empty, 4.0);
            }, uid);
        },
        ToggleEditPlayer = ToggleEditPlayer,
        MutateDraft = mut =>
        {
            if (_editDraft == null || _isSaving) return;
            mut(_editDraft);
            RequestUiRefresh(false);
            UpdateTopbarEntryVisual();
        },
        OpenPickTab = () => SwitchTab(PanelTab.Pick),
        OpenHeroFolder = OpenHeroFolder,
        AddPlayer = (uid, name) =>
        {
            string presetLabel = _i18n.PresetLabel("showman");
            string createMode = _cfgCreateMode?.Value ?? "observe";
            string op = PanelJsonWriter.EncodeSetPreset(uid, "showman", name, createMode);
            RunApplyOp(op, name, presetLabel, outcome =>
            {
                string effectiveMode = outcome.Config?.Mode ?? createMode;
                string bodyKey = effectiveMode switch
                {
                    "on" => "toast.added_body",
                    "observe" => "toast.added_body_observe",
                    _ => "toast.added_body_off",
                };
                ShowToast(
                    PanelToastKind.Ok,
                    _i18n.TF("toast.added", ("name", name)),
                    _i18n.TF(bodyKey, ("preset", presetLabel)),
                    4.0);
            });
        },
        SetSearchQuery = q =>
        {
            _searchQuery = q;
            if (_activeTab != PanelTab.Pick || !_pickCompareViews.RefreshPickResults(BuildStateView(CurrentConfigOrEmpty(), CountDraftChanges()), BuildViewActions()))
            {
                _uiDirty = true;
            }
        },
        ReloadSquad = () => { _squad.ReloadManual(Time.unscaledTime); RequestUiRefresh(true); },
        SetCreateMode = m => { if (_cfgCreateMode != null) _cfgCreateMode.Value = m; RequestUiRefresh(false); },
        BeginHotkeyCapture = () => { _isCapturingHotkey = true; RequestUiRefresh(false); },
        ResetHotkey = () =>
        {
            _isCapturingHotkey = false;
            _hotkey = PanelHotkeyBinding.Default;
            if (_cfgHotkey != null) _cfgHotkey.Value = _hotkey.Format();
            RequestUiRefresh(false);
            UpdateTopbarEntryVisual();
        },
        SetLanguage = lang =>
        {
            if (_cfgLanguage != null) _cfgLanguage.Value = lang;
            PanelI18n.InvalidatePreferenceCache();
            if (_bridge != null) _i18n.Load(_bridge, lang, true);
            PanelFonts.ResolveFromHost(DailySceneGate.IsUnityAlive(_overlayDoc) ? _overlayDoc!.rootVisualElement : null, _i18n.ActiveLangCode);
            RefreshNativeReadOnly();
            RequestUiRefresh(false);
            UpdateTopbarEntryVisual();
        },
        SetSearchFocused = focused =>
        {
            _searchFocused = focused;
            if (focused) AcquireInputBlock();
            else ReleaseInputBlock();
        },
    };

    private PanelStateView BuildStateView(HeroConfigDto cfg, int unsaved) => new()
    {
        I18n = _i18n,
        Squad = _squad,
        CurrentConfig = cfg,
        Snapshot = _snapshot,
        HookState = _hookState,
        Targets = _targets,
        HasReadApi = _bridge?.HasReadApi ?? false,
        HasWriteApi = _bridge?.HasWriteApi ?? false,
        HasResolveApi = _bridge?.HasResolveTargetsApi ?? false,
        TopbarEntryMounted = _topbarEntry?.IsMounted ?? false,
        IsSaving = _isSaving,
        IsCapturingHotkey = _isCapturingHotkey,
        HotkeyText = _hotkey.Format(),
        HotkeyConflict = _hotkey.IsKnownModConflict(),
        CreateMode = _cfgCreateMode?.Value ?? "observe",
        LanguagePref = _cfgLanguage?.Value ?? "auto",
        SearchQuery = _searchQuery,
        ArmedRemoveUid = _armedRemoveUid,
        EditingUid = _editingUid,
        EditDrawerCollapsed = _editDrawerCollapsed,
        EditDraft = _editDraft,
        EditBaseline = _editBaseline,
        UnsavedChanges = unsaved,
        FocusSearchNextBuild = _focusSearchNext,
    };

    private void SwitchTab(PanelTab tab)
    {
        _activeTab = tab;
        _isCapturingHotkey = false;
        if (tab != PanelTab.Pick)
        {
            _searchFocused = false;
            ReleaseInputBlock();
        }
        if (tab == PanelTab.Compare && _bridge != null && _bridge.HasResolveTargetsApi)
        {
            _targets = _bridge.ResolveTargets(_i18n.ActiveLangCode);
        }
        _uiDirty = true;
    }
}

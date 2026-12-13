#nullable enable

using System;
using System.Diagnostics;
using System.IO;
using System.Threading.Tasks;
using UnityEngine;

namespace FM27EngineTuner.Panel;

public sealed partial class PanelController
{
    private const int MaxSafeFlairCap = 105;

    private void ToggleEditPlayer(uint uid)
    {
        if (_editingUid == uid)
        {
            if (CountDraftChanges() > 0) _editDrawerCollapsed = !_editDrawerCollapsed;
            else ClearEditDraftFields();
            RequestUiRefresh(false);
            UpdateTopbarEntryVisual();
            return;
        }
        if (CountDraftChanges() > 0) return;
        RefreshNativeReadOnly();
        if (_snapshot == null || _snapshot.IsUnusable || _snapshot.Config == null) return;
        foreach (HeroPlayerDto p in _snapshot.Config.Players)
        {
            if (p.Uid == uid)
            {
                _editingUid = uid;
                _editDrawerCollapsed = false;
                _editBaseline = p.Clone();
                _editDraft = p.Clone();
                _editSnapshotConfig = _snapshot.Config.Clone();
                _editSnapshotFp = _snapshot.FingerprintId;
                RequestUiRefresh(false);
                UpdateTopbarEntryVisual();
                return;
            }
        }
    }

    private void ClearEditDraftFields()
    {
        _editingUid = null;
        _editDrawerCollapsed = false;
        _editDraft = null;
        _editBaseline = null;
        _editSnapshotConfig = null;
    }

    private void DiscardEditDraft()
    {
        ClearEditDraftFields();
        if (_toast != null && (_toast.OnAction == ReloadAndRebaseDraft || _toast.OnAction == SaveEditDraft))
        {
            _toast = null;
        }
        RequestUiRefresh(true);
        UpdateTopbarEntryVisual();
    }

    private void SaveEditDraft()
    {
        if (_bridge == null || _editDraft == null || !_editingUid.HasValue || _isSaving) return;
        HeroConfigDto next = (_editSnapshotConfig ?? CurrentConfigOrEmpty()).Clone();
        bool replaced = false;
        for (int i = 0; i < next.Players.Count; i++)
        {
            if (next.Players[i].Uid == _editingUid.Value)
            {
                next.Players[i] = _editDraft.Clone();
                replaced = true;
                break;
            }
        }
        if (!replaced)
        {
            ShowToast(PanelToastKind.Err, _i18n.T("toast.conflict"), string.Empty, 0, _i18n.T("toast.reload"), ReloadAndRebaseDraft);
            UpdateTopbarEntryVisual();
            return;
        }

        int changedCount = CountDraftChanges();
        string cfgJson = PanelJsonWriter.EncodeHeroConfig(next);
        ulong fp = _editSnapshotFp;
        byte lang = _i18n.ActiveLangCode;
        _isSaving = true;
        RequestUiRefresh(true);
        UpdateTopbarEntryVisual();

        Task.Run(() =>
        {
            PanelWriteOutcomeDto outcome = _bridge.ReplaceIfUnchanged(fp, cfgJson, lang, WriteTimeoutMs);
            _mainQueue.Enqueue(() => FinishEditSave(outcome, changedCount));
        });
    }

    private void FinishEditSave(PanelWriteOutcomeDto outcome, int changedCount)
    {
        _isSaving = false;
        if (outcome.Ok)
        {
            _toast = null;
            ClearEditDraftFields();
            RefreshNativeReadOnly();
            if (outcome.Backup == "kept_existing")
            {
                ShowToast(PanelToastKind.Warn, _i18n.T("toast.kept_existing"), _i18n.T("toast.kept_existing_body"), 0);
            }
            else if (outcome.Changed)
            {
                ShowToast(PanelToastKind.Ok, _i18n.TCount("toast.saved", changedCount, ("n", changedCount.ToString())), string.Empty, 4.0);
            }
        }
        else if (outcome.ErrorKind == "conflict")
        {
            ShowToast(PanelToastKind.Err, _i18n.T("toast.conflict"), outcome.Message ?? string.Empty, 0, _i18n.T("toast.reload"), ReloadAndRebaseDraft);
        }
        else
        {
            ShowWriteErrorToast(outcome, SaveEditDraft);
        }
        RequestUiRefresh(true);
        UpdateTopbarEntryVisual();
    }

    private void ReloadAndRebaseDraft()
    {
        RefreshNativeReadOnly();
        if (!_editingUid.HasValue || _editDraft == null)
        {
            _toast = null;
            RequestUiRefresh(true);
            UpdateTopbarEntryVisual();
            return;
        }
        if (_snapshot == null || _snapshot.IsUnusable)
        {
            string msg = _snapshot?.FirstError ?? _snapshot?.Message ?? _i18n.T("settings.file_unreadable");
            ShowToast(PanelToastKind.Err, _i18n.T(_snapshot?.State == "invalid" ? "toast.invalid" : "toast.io"), msg, 0, _i18n.T("toast.reload"), ReloadAndRebaseDraft);
            RequestUiRefresh(true);
            UpdateTopbarEntryVisual();
            return;
        }
        if (RebaseActiveDraftFromSnapshot(true))
        {
            _toast = null;
        }
        else
        {
            ShowToast(PanelToastKind.Warn, _i18n.T("toast.conflict"), _i18n.T("sync.pending"), 4.0);
        }
        RequestUiRefresh(true);
        UpdateTopbarEntryVisual();
    }

    private bool RebaseActiveDraftFromSnapshot(bool allowClearDeleted)
    {
        if (!_editingUid.HasValue || _editDraft == null || _editBaseline == null) return false;
        if (_snapshot == null || _snapshot.IsUnusable) return false;

        HeroPlayerDto? fresh = null;
        if (_snapshot.Config != null)
        {
            foreach (HeroPlayerDto p in _snapshot.Config.Players)
            {
                if (p.Uid == _editingUid.Value)
                {
                    fresh = p;
                    break;
                }
            }
        }
        if (fresh == null)
        {
            if (allowClearDeleted || CountDraftChanges() == 0) ClearEditDraftFields();
            return false;
        }

        HeroPlayerDto oldDraft = _editDraft;
        HeroPlayerDto oldBase = _editBaseline;
        HeroPlayerDto rebased = fresh.Clone();
        if (oldDraft.RawFlairOverride != oldBase.RawFlairOverride) rebased.RawFlairOverride = oldDraft.RawFlairOverride;
        RebaseFlairBand(oldDraft, oldBase, fresh, rebased, _snapshot.Config!);
        if (oldDraft.DribFloorOverride != oldBase.DribFloorOverride) rebased.DribFloorOverride = oldDraft.DribFloorOverride;
        if (oldDraft.FtFloorOverride != oldBase.FtFloorOverride) rebased.FtFloorOverride = oldDraft.FtFloorOverride;
        if (oldDraft.SaltLockOverride != oldBase.SaltLockOverride) rebased.SaltLockOverride = oldDraft.SaltLockOverride;
        if (oldDraft.RareProbOverride != oldBase.RareProbOverride) rebased.RareProbOverride = oldDraft.RareProbOverride;
        if (oldDraft.ZoneMaskOverride != oldBase.ZoneMaskOverride) rebased.ZoneMaskOverride = oldDraft.ZoneMaskOverride;
        if (oldDraft.Carry != oldBase.Carry) rebased.Carry = oldDraft.Carry;

        _editBaseline = fresh.Clone();
        _editDraft = rebased;
        _editSnapshotConfig = _snapshot.Config!.Clone();
        _editSnapshotFp = _snapshot.FingerprintId;
        if (_editDrawerCollapsed && CountDraftChanges() == 0) ClearEditDraftFields();
        return true;
    }

    private void RebaseFlairBand(
        HeroPlayerDto oldDraft,
        HeroPlayerDto oldBase,
        HeroPlayerDto fresh,
        HeroPlayerDto rebased,
        HeroConfigDto freshConfig)
    {
        if (oldDraft.FlairMinOverride == oldBase.FlairMinOverride && oldDraft.FlairMaxOverride == oldBase.FlairMaxOverride)
        {
            return;
        }
        if (!oldDraft.FlairMinOverride.HasValue && !oldDraft.FlairMaxOverride.HasValue)
        {
            rebased.FlairMinOverride = null;
            rebased.FlairMaxOverride = null;
            return;
        }
        HeroPresetSpecDto oldSpec = (_editSnapshotConfig ?? freshConfig).SpecFor(oldBase.Preset);
        HeroPresetSpecDto freshSpec = freshConfig.SpecFor(fresh.Preset);
        int oldDraftLo = oldDraft.FlairMinOverride ?? oldSpec.FlairRolledMin;
        int oldDraftHi = oldDraft.FlairMaxOverride ?? oldSpec.FlairRolledMax;
        int oldBaseLo = oldBase.FlairMinOverride ?? oldSpec.FlairRolledMin;
        int oldBaseHi = oldBase.FlairMaxOverride ?? oldSpec.FlairRolledMax;
        bool minChanged = oldDraftLo != oldBaseLo;
        bool maxChanged = oldDraftHi != oldBaseHi;
        if (!minChanged && !maxChanged) return;
        int targetLo = minChanged ? oldDraftLo : (rebased.FlairMinOverride ?? freshSpec.FlairRolledMin);
        int targetHi = maxChanged ? oldDraftHi : (rebased.FlairMaxOverride ?? freshSpec.FlairRolledMax);
        targetHi = Math.Clamp(targetHi, 0, MaxSafeFlairCap);
        targetLo = Math.Clamp(targetLo, 0, targetHi);
        rebased.FlairMinOverride = targetLo;
        rebased.FlairMaxOverride = targetHi;
    }

    private void RunApplyOp(string opJson, string playerName, string presetLabel, Action<PanelWriteOutcomeDto>? onSuccess, uint? removedUid = null)
    {
        if (_bridge == null || _isSaving) return;
        byte lang = _i18n.ActiveLangCode;
        _isSaving = true;
        RequestUiRefresh(true);
        UpdateTopbarEntryVisual();

        Task.Run(() =>
        {
            PanelWriteOutcomeDto outcome = _bridge.ApplyOp(opJson, lang, WriteTimeoutMs);
            _mainQueue.Enqueue(() =>
            {
                _isSaving = false;
                if (outcome.Ok)
                {
                    _toast = null;
                    RefreshNativeReadOnly();
                    if (removedUid.HasValue && _editingUid == removedUid.Value) ClearEditDraftFields();
                    if (_editingUid.HasValue) RebaseActiveDraftFromSnapshot(false);
                    if (outcome.Backup == "kept_existing")
                    {
                        ShowToast(PanelToastKind.Warn, _i18n.T("toast.kept_existing"), _i18n.T("toast.kept_existing_body"), 0);
                    }
                    else if (outcome.Changed)
                    {
                        onSuccess?.Invoke(outcome);
                    }
                }
                else if (outcome.ErrorKind == "changed_during_write")
                {
                    _pendingConflict = new PendingWriteConflict
                    {
                        PlayerName = playerName,
                        PresetLabel = presetLabel,
                        OpJson = opJson,
                        OnSuccess = onSuccess,
                        RemovedUid = removedUid,
                    };
                }
                else
                {
                    ShowWriteErrorToast(outcome, () => RunApplyOp(opJson, playerName, presetLabel, onSuccess, removedUid));
                }
                RequestUiRefresh(true);
                UpdateTopbarEntryVisual();
            });
        });
    }

    private void ShowWriteErrorToast(PanelWriteOutcomeDto outcome, Action? onRetry)
    {
        string titleKey = outcome.ErrorKind switch
        {
            "busy" => "toast.busy",
            "existing_invalid" => "toast.invalid",
            "changed_during_write" => "toast.changed",
            "conflict" => "toast.conflict",
            "full" => "toast.full",
            "reserved_uid" => "toast.reserved",
            "rejected" => "toast.rejected",
            _ => "toast.io",
        };
        PanelToastKind kind = outcome.ErrorKind == "busy" ? PanelToastKind.Warn : PanelToastKind.Err;
        string? actLbl = outcome.ErrorKind == "busy" && onRetry != null ? _i18n.T("toast.retry") : null;
        ShowToast(kind, _i18n.T(titleKey), outcome.FirstError ?? outcome.Message ?? string.Empty, 0, actLbl, actLbl != null ? onRetry : null);
    }

    private void ShowToast(PanelToastKind kind, string title, string body, double durationSec, string? actionLabel = null, Action? onAction = null)
    {
        _toast = new PanelToast
        {
            Kind = kind,
            Title = title,
            Body = body,
            ActionLabel = actionLabel,
            OnAction = onAction,
            ExpireTime = durationSec > 0 ? Time.unscaledTime + durationSec : 0,
        };
        RequestUiRefresh(true);
    }

    private void OpenHeroFolder()
    {
        string dir = _bridge?.PluginDir ?? string.Empty;
        if (string.IsNullOrEmpty(dir)) return;
        try
        {
            Directory.CreateDirectory(dir);
            Process.Start(new ProcessStartInfo("explorer.exe", $"\"{dir}\"") { UseShellExecute = true });
        }
        catch
        {
            ShowToast(PanelToastKind.Warn, _i18n.T("heroes.open_folder"), dir, 6.0);
        }
    }

    private int CountDraftChanges()
    {
        if (_editDraft == null || _editBaseline == null) return 0;
        int n = 0;
        if (_editDraft.RawFlairOverride != _editBaseline.RawFlairOverride) n++;
        if (_editDraft.FlairMinOverride != _editBaseline.FlairMinOverride || _editDraft.FlairMaxOverride != _editBaseline.FlairMaxOverride) n++;
        if (_editDraft.DribFloorOverride != _editBaseline.DribFloorOverride) n++;
        if (_editDraft.FtFloorOverride != _editBaseline.FtFloorOverride) n++;
        if (_editDraft.SaltLockOverride != _editBaseline.SaltLockOverride) n++;
        if (_editDraft.RareProbOverride != _editBaseline.RareProbOverride) n++;
        if (_editDraft.ZoneMaskOverride != _editBaseline.ZoneMaskOverride) n++;
        if (_editDraft.Carry != _editBaseline.Carry) n++;
        return n;
    }
}

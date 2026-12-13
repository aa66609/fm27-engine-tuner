#nullable enable

using System;
using System.Collections.Generic;
using Il2CppInterop.Runtime;
using SI.Bindable;
using SI.Core;

namespace FM27EngineTuner.Panel;

public sealed class SquadBinder : IDisposable
{
    private const uint PlayerReportPanelId = 2208093440u;
    private const float RetryIntervalSeconds = 2.5f;
    private const float MaxRetryWindowSeconds = 30.0f;
    private const int MaxSquadPlayers = 120;

    private readonly Il2CppSystem.Object _owner = new();
    private readonly List<SquadPlayerInfo> _squad = new();
    private readonly Dictionary<uint, SquadPlayerInfo> _byUid = new();
    private readonly List<MutablePlayerSlot> _slots = new();
    private readonly List<ActiveBindEntry> _squadRootBinds = new();
    private readonly List<ActiveBindEntry> _squadFieldBinds = new();
    private readonly List<Bindings.Key> _squadTempKeys = new();
    private readonly List<ActiveBindEntry> _viewRootBinds = new();
    private readonly List<ActiveBindEntry> _viewObjBinds = new();
    private readonly List<Bindings.Key> _viewTempKeys = new();

    private Action? _onChanged;
    private BindingSubsystem? _bindings;
    private PanelManager.PanelOpeningDelegate? _openHandler;
    private PanelManager.PanelClosedDelegate? _closeHandler;
    private bool _panelEventsHooked;

    private SquadPlayerInfo? _viewingPlayer;
    private MutablePlayerSlot? _viewSlot;
    private MutablePlayerSlot? _viewObjSlot;
    private uint _viewPanelIdent;
    private int _squadGen;
    private int _squadBatch;
    private int _viewGen;
    private int _viewObjBatch;
    private bool _hasAttemptedLoad;
    private float _firstAttemptTime;
    private float _nextRetryTime;

    public IReadOnlyList<SquadPlayerInfo> Squad => _squad;
    public SquadPlayerInfo? ViewingPlayer => _viewingPlayer;
    public bool IsReady => _squad.Count > 0;
    public bool IsRetrying(float now) => _hasAttemptedLoad && !IsReady && (now - _firstAttemptTime) < MaxRetryWindowSeconds;

    public void Attach(Action onChanged)
    {
        _onChanged = onChanged;
    }

    public SquadPlayerInfo? FindByUid(uint uid)
    {
        if (_byUid.TryGetValue(uid, out SquadPlayerInfo? found)) return found;
        if (_viewingPlayer != null && _viewingPlayer.Uid == uid) return _viewingPlayer;
        return null;
    }

    public void EnsureLoaded(float now)
    {
        EnsurePanelEventsHooked();
        if (!_hasAttemptedLoad)
        {
            _hasAttemptedLoad = true;
            _firstAttemptTime = now;
            RefreshNow(now);
            return;
        }
        if (!IsReady && now >= _nextRetryTime && (now - _firstAttemptTime) < MaxRetryWindowSeconds)
        {
            RefreshNow(now);
        }
    }

    public void ReloadManual(float now)
    {
        EnsurePanelEventsHooked();
        _hasAttemptedLoad = true;
        _firstAttemptTime = now;
        RefreshNow(now);
    }

    public void RefreshNow(float now)
    {
        _nextRetryTime = now + RetryIntervalSeconds;
        BeginSquadSubscription();
        RefreshViewingPlayer();
    }

    public void RefreshViewingPlayer()
    {
        EnsurePanelEventsHooked();
        try
        {
            PanelManager? mgr = PanelManager.Exists() ? PanelManager.Instance : null;
            if (!DailySceneGate.IsUnityAlive(mgr)) return;
            var openList = new Il2CppSystem.Collections.Generic.List<SI.Bindable.Panel>();
            mgr!.GetAllOpenPanels(openList);
            for (int i = 0; i < openList.Count; i++)
            {
                SI.Bindable.Panel? panel = openList[i];
                if (!DailySceneGate.IsIl2CppAlive(panel) || !panel!.IsVisible) continue;
                if (!IsPlayerReportPanel(panel.PanelID)) continue;
                if (_viewPanelIdent == panel.Identifier && _viewRootBinds.Count > 0) return;
                AttachViewingKey(panel.Identifier, panel.Key);
                return;
            }
            if (_viewPanelIdent != 0u || _viewingPlayer != null)
            {
                ClearViewingSubscription();
                _onChanged?.Invoke();
            }
        }
        catch
        {
        }
    }

    public List<SquadPlayerInfo> SearchSquad(string query)
    {
        string clean = SquadBindingHelpers.StripZeroWidth(query).Trim();
        if (string.IsNullOrEmpty(clean))
        {
            return new List<SquadPlayerInfo>(_squad);
        }
        var results = new List<SquadPlayerInfo>();
        foreach (SquadPlayerInfo p in _squad)
        {
            if (SquadBindingHelpers.MatchesQuery(p, clean)) results.Add(p);
        }
        return results;
    }

    public void Dispose()
    {
        _squadGen++;
        _squadBatch++;
        _viewGen++;
        _viewObjBatch++;
        SquadBindingHelpers.ReleaseBindings(_bindings, _squadFieldBinds, _squadTempKeys);
        SquadBindingHelpers.ReleaseBindings(_bindings, _squadRootBinds, _squadTempKeys);
        ClearViewingSubscription();
        UnhookPanelEvents();
        _slots.Clear();
        _squad.Clear();
        _byUid.Clear();
        _hasAttemptedLoad = false;
        _bindings = null;
    }

    private void BeginSquadSubscription()
    {
        _squadGen++;
        _squadBatch++;
        int gen = _squadGen;
        BindingSubsystem? b = SquadBindingHelpers.FindBindingSubsystem();
        BindingSubsystem? prev = _bindings ?? b;
        SquadBindingHelpers.ReleaseBindings(prev, _squadFieldBinds, _squadTempKeys);
        SquadBindingHelpers.ReleaseBindings(prev, _squadRootBinds, _squadTempKeys);
        _slots.Clear();
        _bindings = b;
        if (b == null || !SquadBindingHelpers.TryFindClubKey(b, out Bindings.Key clubKey, out string playersPath))
        {
            RebuildSquadSnapshot();
            return;
        }
        try
        {
            Bindings.Key pk = clubKey;
            Il2CppSystem.ReadOnlySpan<char> sp = Il2CppSystem.MemoryExtensions.AsSpan(playersPath);
            Bindings.ValueChangedCallback? cb = DelegateSupport.ConvertDelegate<Bindings.ValueChangedCallback>(
                (Action<Bindings.Key, TypedValue>)((_, tv) => OnSquadPlayersReceived(gen, tv)));
            if (cb == null)
            {
                RebuildSquadSnapshot();
                return;
            }
            Bindings.Key boundKey = b.Bind(ref pk, ref sp, _owner, cb);
            _squadRootBinds.Add(new ActiveBindEntry { ParentKey = clubKey, RelativePath = playersPath, Callback = cb });
            TypedValue? immediate = b.Get(ref boundKey);
            if (immediate != null && !immediate.IsNull)
            {
                OnSquadPlayersReceived(gen, immediate);
            }
            else
            {
                RebuildSquadSnapshot();
            }
        }
        catch
        {
            RebuildSquadSnapshot();
        }
    }

    private void OnSquadPlayersReceived(int gen, TypedValue? tv)
    {
        if (gen != _squadGen || _bindings == null) return;
        _squadBatch++;
        int batch = _squadBatch;
        SquadBindingHelpers.ReleaseBindings(_bindings, _squadFieldBinds, _squadTempKeys);
        _slots.Clear();

        Il2CppSystem.Collections.Generic.List<TypedValue>? list = null;
        if (tv != null && !tv.IsNull)
        {
            try
            {
                tv.TryGet(out list);
            }
            catch
            {
                list = null;
            }
        }
        if (list == null || list.Count == 0)
        {
            RebuildSquadSnapshot();
            return;
        }

        int cap = Math.Min(list.Count, MaxSquadPlayers);
        bool batching = true;
        for (int i = 0; i < cap; i++)
        {
            TypedValue? item = list[i];
            if (item == null || item.IsNull) continue;
            var slot = new MutablePlayerSlot();
            _slots.Add(slot);
            try
            {
                string tmpPath = $"ftet.sq.{gen}.{batch}.{i}";
                Il2CppSystem.ReadOnlySpan<char> tmpSpan = Il2CppSystem.MemoryExtensions.AsSpan(tmpPath);
                Bindings.Key personKey = _bindings.Set(ref tmpSpan, item, Bindings.NodeFlags.Temporary, Bindings.SetFlags.Default);
                _squadTempKeys.Add(personKey);
                SquadBindingHelpers.BindPlayerFields(
                    _bindings, _owner, personKey, slot, _squadFieldBinds,
                    () => gen == _squadGen && batch == _squadBatch,
                    () => { if (!batching) RebuildSquadSnapshot(); });
            }
            catch
            {
            }
        }
        batching = false;
        RebuildSquadSnapshot();
    }

    private void RebuildSquadSnapshot()
    {
        _squad.Clear();
        _byUid.Clear();
        foreach (MutablePlayerSlot slot in _slots)
        {
            SquadPlayerInfo? info = slot.ToInfo(false);
            if (info == null || _byUid.ContainsKey(info.Uid)) continue;
            _byUid[info.Uid] = info;
            _squad.Add(info);
        }
        if (_viewingPlayer != null)
        {
            _viewingPlayer.IsOtherClub = !_byUid.ContainsKey(_viewingPlayer.Uid);
        }
        _onChanged?.Invoke();
    }

    private void AttachViewingKey(uint ident, Bindings.Key siteKey)
    {
        ClearViewingSubscription();
        _viewGen++;
        _viewObjBatch++;
        int gen = _viewGen;
        _viewPanelIdent = ident;
        _viewSlot = new MutablePlayerSlot();
        BindingSubsystem? b = _bindings ?? SquadBindingHelpers.FindBindingSubsystem();
        _bindings = b;
        if (b == null) return;

        SquadBindingHelpers.BindPlayerFields(b, _owner, siteKey, _viewSlot, _viewRootBinds, () => gen == _viewGen, RebuildViewingSnapshot, "Player.");
        SquadBindingHelpers.BindPlayerFields(b, _owner, siteKey, _viewSlot, _viewRootBinds, () => gen == _viewGen, RebuildViewingSnapshot, "player.");
        BindViewingObjectNode(b, siteKey, "Player", gen);
        BindViewingObjectNode(b, siteKey, "player", gen);
        RebuildViewingSnapshot();
    }

    private void BindViewingObjectNode(BindingSubsystem b, Bindings.Key siteKey, string rel, int gen)
    {
        try
        {
            Bindings.Key pk = siteKey;
            Il2CppSystem.ReadOnlySpan<char> sp = Il2CppSystem.MemoryExtensions.AsSpan(rel);
            Bindings.ValueChangedCallback? cb = DelegateSupport.ConvertDelegate<Bindings.ValueChangedCallback>(
                (Action<Bindings.Key, TypedValue>)((_, tv) => OnViewingPlayerObj(gen, rel, tv)));
            if (cb == null) return;
            Bindings.Key bk = b.Bind(ref pk, ref sp, _owner, cb);
            _viewRootBinds.Add(new ActiveBindEntry { ParentKey = siteKey, RelativePath = rel, Callback = cb });
            TypedValue? imm = b.Get(ref bk);
            if (imm != null && !imm.IsNull) OnViewingPlayerObj(gen, rel, imm);
        }
        catch
        {
        }
    }

    private void OnViewingPlayerObj(int gen, string tag, TypedValue? tv)
    {
        if (gen != _viewGen || tv == null || tv.IsNull || _bindings == null) return;
        _viewObjBatch++;
        int batch = _viewObjBatch;
        SquadBindingHelpers.ReleaseBindings(_bindings, _viewObjBinds, _viewTempKeys);
        var objSlot = new MutablePlayerSlot();
        _viewObjSlot = objSlot;
        try
        {
            string tmpPath = $"ftet.vw.{gen}.{batch}.{tag}";
            Il2CppSystem.ReadOnlySpan<char> tmpSpan = Il2CppSystem.MemoryExtensions.AsSpan(tmpPath);
            Bindings.Key pKey = _bindings.Set(ref tmpSpan, tv, Bindings.NodeFlags.Temporary, Bindings.SetFlags.Default);
            _viewTempKeys.Add(pKey);
            SquadBindingHelpers.BindPlayerFields(
                _bindings, _owner, pKey, objSlot, _viewObjBinds,
                () => gen == _viewGen && batch == _viewObjBatch,
                RebuildViewingSnapshot);
        }
        catch
        {
        }
        RebuildViewingSnapshot();
    }

    private void RebuildViewingSnapshot()
    {
        SquadPlayerInfo? info = _viewObjSlot?.ToInfo(false) ?? _viewSlot?.ToInfo(false);
        if (info != null)
        {
            info.IsOtherClub = !_byUid.ContainsKey(info.Uid);
        }
        _viewingPlayer = info;
        _onChanged?.Invoke();
    }

    private void ClearViewingSubscription()
    {
        SquadBindingHelpers.ReleaseBindings(_bindings, _viewObjBinds, _viewTempKeys);
        SquadBindingHelpers.ReleaseBindings(_bindings, _viewRootBinds, _viewTempKeys);
        _viewSlot = null;
        _viewObjSlot = null;
        _viewingPlayer = null;
        _viewPanelIdent = 0u;
    }

    private void EnsurePanelEventsHooked()
    {
        if (_panelEventsHooked) return;
        try
        {
            PanelManager? mgr = PanelManager.Exists() ? PanelManager.Instance : null;
            if (!DailySceneGate.IsUnityAlive(mgr)) return;
            _openHandler = DelegateSupport.ConvertDelegate<PanelManager.PanelOpeningDelegate>(
                (Action<PanelID, uint, Bindings.Key, RebindMethod>)OnPanelOpening);
            _closeHandler = DelegateSupport.ConvertDelegate<PanelManager.PanelClosedDelegate>(
                (Action<PanelID, uint>)OnPanelClosed);
            if (_openHandler != null) mgr!.add_OnPanelOpening(_openHandler);
            if (_closeHandler != null) mgr!.add_OnPanelClosed(_closeHandler);
            _panelEventsHooked = true;
        }
        catch
        {
        }
    }

    private void UnhookPanelEvents()
    {
        if (!_panelEventsHooked) return;
        try
        {
            PanelManager? mgr = PanelManager.Exists() ? PanelManager.Instance : null;
            if (DailySceneGate.IsUnityAlive(mgr))
            {
                if (_openHandler != null) mgr!.remove_OnPanelOpening(_openHandler);
                if (_closeHandler != null) mgr!.remove_OnPanelClosed(_closeHandler);
            }
        }
        catch
        {
        }
        _panelEventsHooked = false;
        _openHandler = null;
        _closeHandler = null;
    }

    private void OnPanelOpening(PanelID? pid, uint ident, Bindings.Key key, RebindMethod _)
    {
        if (!_hasAttemptedLoad || !IsPlayerReportPanel(pid)) return;
        AttachViewingKey(ident, key);
    }

    private void OnPanelClosed(PanelID? pid, uint ident)
    {
        if (ident != 0u && ident == _viewPanelIdent)
        {
            ClearViewingSubscription();
            _onChanged?.Invoke();
        }
    }

    private static bool IsPlayerReportPanel(PanelID? pid)
    {
        if (!DailySceneGate.IsUnityAlive(pid)) return false;
        try
        {
            if (pid!.ID == PlayerReportPanelId) return true;
            return string.Equals(pid.name, "PlayerReport", StringComparison.OrdinalIgnoreCase);
        }
        catch
        {
            return false;
        }
    }
}

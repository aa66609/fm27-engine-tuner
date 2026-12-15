#nullable enable

using System;
using System.Collections.Generic;
using FM.Input;
using Il2CppInterop.Runtime.InteropTypes.Arrays;
using SI.Input;
using UnityEngine;
using UnityEngine.InputSystem;
using SiInputManager = SI.Input.InputManager;

namespace FM27EngineTuner.Panel;

internal sealed class PanelInputBlocker
{
    private const string InputRequesterKey = "FM27EngineTuner.Panel.Search";
    private readonly List<InputActionMap> _blockedMaps = new();

    public void Acquire(MonoBehaviour? host)
    {
        if (_blockedMaps.Count > 0 || !DailySceneGate.IsUnityAlive(host)) return;
        try
        {
            SiInputManager? mgr = SiInputManager.Exists() ? SiInputManager.Instance : null;
            if (!DailySceneGate.IsUnityAlive(mgr)) return;
            InputActionAsset? asset = mgr!.m_asset;
            if (!DailySceneGate.IsUnityAlive(asset)) return;

            var key = new InputRequestKey(host!, InputRequesterKey);
            bool blockedAny = TryBlockExclusiveMaps(mgr!, asset!, key);
            if (!blockedAny)
            {
                TryBlockMapByName(mgr!, asset!, key, "GameWorld");
            }
        }
        catch
        {
            Release(host);
        }
    }

    public void Release(MonoBehaviour? host)
    {
        if (_blockedMaps.Count == 0) return;
        try
        {
            if (DailySceneGate.IsUnityAlive(host))
            {
                SiInputManager? mgr = SiInputManager.Exists() ? SiInputManager.Instance : null;
                if (DailySceneGate.IsUnityAlive(mgr))
                {
                    var key = new InputRequestKey(host!, InputRequesterKey);
                    for (int i = 0; i < _blockedMaps.Count; i++)
                    {
                        InputActionMap map = _blockedMaps[i];
                        if (DailySceneGate.IsIl2CppAlive(map))
                        {
                            mgr!.UnblockActionMap(key, map);
                        }
                    }
                }
            }
        }
        catch
        {
        }
        finally
        {
            _blockedMaps.Clear();
        }
    }

    private bool TryBlockExclusiveMaps(SiInputManager mgr, InputActionAsset asset, InputRequestKey key)
    {
        GameInputManager? gameMgr = mgr.TryCast<GameInputManager>();
        if (!DailySceneGate.IsUnityAlive(gameMgr)) return false;
        Il2CppStringArray? names = gameMgr!.m_actionMapsToDisableOnExclusiveInput;
        if (names == null || names.Length == 0) return false;

        bool blockedAny = false;
        for (int i = 0; i < names.Length; i++)
        {
            if (TryBlockMapByName(mgr, asset, key, names[i]))
            {
                blockedAny = true;
            }
        }
        return blockedAny;
    }

    private bool TryBlockMapByName(SiInputManager mgr, InputActionAsset asset, InputRequestKey key, string? mapName)
    {
        if (string.IsNullOrWhiteSpace(mapName)) return false;
        if (mapName.Equals("UI", StringComparison.OrdinalIgnoreCase)) return false;
        InputActionMap? map = asset.FindActionMap(mapName, false);
        if (!DailySceneGate.IsIl2CppAlive(map)) return false;
        for (int i = 0; i < _blockedMaps.Count; i++)
        {
            if (_blockedMaps[i].Pointer == map!.Pointer) return true;
        }
        _blockedMaps.Add(map!);
        mgr.BlockActionMap(key, map!, true);
        return true;
    }
}

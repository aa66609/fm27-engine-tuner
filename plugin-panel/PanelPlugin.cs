#nullable enable

using System;
using System.IO;
using System.Reflection;
using System.Runtime.Versioning;
using BepInEx;
using BepInEx.Configuration;
using BepInEx.Logging;
using BepInEx.Unity.IL2CPP;
using Il2CppInterop.Runtime.Attributes;
using Il2CppInterop.Runtime.Injection;
using UnityEngine;

[assembly: TargetFramework(".NETCoreApp,Version=v6.0", FrameworkDisplayName = ".NET 6.0")]
[assembly: AssemblyTitle("FM27 Engine Tuner Panel")]
[assembly: AssemblyProduct("FM27 Engine Tuner")]
[assembly: AssemblyVersion("2.3.3.0")]
[assembly: AssemblyFileVersion("2.3.3.0")]
[assembly: AssemblyInformationalVersion("2.3.3")]

namespace FM27EngineTuner.Panel;

/// <summary>
/// Daily-screen in-game Hero Panel plugin for FM27 Engine Tuner (BepInEx 6 IL2CPP / UI Toolkit).
/// </summary>
[BepInPlugin(PluginGuid, PluginName, PluginVersion)]
[BepInDependency("com.fm27enginetuner.plugin", BepInDependency.DependencyFlags.SoftDependency)]
public sealed class PanelPlugin : BasePlugin
{
    public const string PluginGuid = "com.fm27enginetuner.panel";
    public const string PluginName = "FM27 Engine Tuner Panel";
    public const string PluginVersion = "2.3.3";

    private GameObject? _hostObject;

    public override void Load()
    {
        string? pluginDir = Path.GetDirectoryName(typeof(PanelPlugin).Assembly.Location);
        if (string.IsNullOrEmpty(pluginDir))
        {
            pluginDir = Path.Combine(Paths.PluginPath, "FM27EngineTuner");
        }

        ConfigEntry<string> cfgHotkey = Config.Bind("Panel", "Hotkey", "F1", "Hotkey to toggle the daily-screen Hero Panel.");
        ConfigEntry<string> cfgLanguage = Config.Bind("Panel", "Language", "auto", "Panel UI language (auto, zh-TW, zh-CN, en, ko, ja).");
        ConfigEntry<string> cfgCreateMode = Config.Bind("Panel", "CreateMode", "observe", "Initial hero_mode when creating a new heroes.cfg (observe or on).");

        var bridge = new NativePanelBridge(pluginDir);

        if (!ClassInjector.IsTypeRegisteredInIl2Cpp<PanelController>())
        {
            ClassInjector.RegisterTypeInIl2Cpp<PanelController>();
        }

        _hostObject = new GameObject("FM27EngineTunerPanelHost");
        _hostObject.hideFlags = HideFlags.HideAndDontSave;
        UnityEngine.Object.DontDestroyOnLoad(_hostObject);

        PanelController controller = _hostObject.AddComponent<PanelController>();
        var runtime = new PanelRuntime();
        runtime.Initialize(controller, Log, bridge, cfgHotkey, cfgLanguage, cfgCreateMode);
        controller.Attach(runtime, Log);

        Log.LogInfo(
            $"{PluginName} {PluginVersion} loaded (dir={pluginDir}, panelApi={(bridge.HasReadApi ? "v" + bridge.ApiVersion : "missing")})");
    }
}

public sealed class PanelController : MonoBehaviour
{
    private PanelRuntime? _runtime;
    private ManualLogSource? _log;
    private bool _loggedUpdateError;

    public PanelController(IntPtr ptr) : base(ptr) { }

    [HideFromIl2Cpp]
    internal void Attach(PanelRuntime runtime, ManualLogSource log)
    {
        _runtime = runtime;
        _log = log;
    }

    private void Update()
    {
        try
        {
            _runtime?.Update();
        }
        catch (Exception ex)
        {
            if (!_loggedUpdateError)
            {
                _loggedUpdateError = true;
                _log?.LogError($"PanelController.Update error: {ex}");
            }
        }
    }

    private void OnDisable()
    {
        try
        {
            _runtime?.OnDisable();
        }
        catch
        {
        }
    }

    private void OnDestroy()
    {
        try
        {
            _runtime?.OnDestroy();
        }
        catch
        {
        }
    }
}

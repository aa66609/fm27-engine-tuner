#nullable enable

using System;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Text;
using BepInEx;
using BepInEx.Unity.IL2CPP;

[assembly: TargetFramework(".NETCoreApp,Version=v6.0", FrameworkDisplayName = ".NET 6.0")]
[assembly: AssemblyTitle("FM27 Engine Tuner")]
[assembly: AssemblyProduct("FM27 Engine Tuner")]
[assembly: AssemblyVersion("2.3.2.0")]
[assembly: AssemblyFileVersion("2.3.2.0")]
[assembly: AssemblyInformationalVersion("2.3.2")]

namespace FM27EngineTuner;

/// <summary>
/// Thin BepInEx 6 (IL2CPP / .NET 6) loader that resolves sibling paths as UTF-8 and hands off
/// match-engine hooking to the platform's native library.
/// </summary>
[BepInPlugin(PluginGuid, PluginName, PluginVersion)]
public sealed class Plugin : BasePlugin
{
    public const string PluginGuid = "com.fm27enginetuner.plugin";
    public const string PluginName = "FM27 Engine Tuner";
    public const string PluginVersion = "2.3.2";

    private static IntPtr _nativeHookHandle;

    public static IntPtr NativeHookHandle => _nativeHookHandle;
    public static string? PluginDirectory { get; private set; }

    public override void Load()
    {
        string? pluginDir = Path.GetDirectoryName(typeof(Plugin).Assembly.Location);
        if (string.IsNullOrEmpty(pluginDir))
        {
            pluginDir = Path.Combine(Paths.PluginPath, "FM27EngineTuner");
        }
        PluginDirectory = pluginDir;

        string hookName = OperatingSystem.IsMacOS() ? "libfm27_engine_hook.dylib"
            : OperatingSystem.IsLinux() ? "libfm27_engine_hook.so" : "fm27_engine_hook.dll";
        string hookDllPath = Path.Combine(pluginDir, hookName);
        string cfgPath = Path.Combine(pluginDir, "levers.cfg");
        string logPath = Path.Combine(pluginDir, "FM27EngineTuner.log");

        if (!File.Exists(hookDllPath))
        {
            Log.LogError($"{PluginName} {PluginVersion}: missing native hook library at {hookDllPath}");
            return;
        }

        try
        {
            _nativeHookHandle = NativeLibrary.Load(hookDllPath);
            IntPtr startExport = NativeLibrary.GetExport(_nativeHookHandle, "fm27_hook_start");

            int status = InvokeHookStart(startExport, cfgPath, logPath);
            switch (status)
            {
                case 0:
                    Log.LogInfo($"{PluginName} {PluginVersion} loaded — native hook worker started (config: {cfgPath}, log: {logPath})");
                    break;
                case 1:
                    Log.LogWarning($"{PluginName} {PluginVersion} inactive — levers.cfg is invalid or unreadable ({cfgPath}); fix or redeploy levers.cfg and restart FM27. See {logPath} for details.");
                    break;
                case 2:
                    Log.LogError($"{PluginName} {PluginVersion} failed to spawn native hook worker thread. See {logPath} for details.");
                    break;
                case 3:
                    Log.LogInfo($"{PluginName} {PluginVersion} native hook is already running.");
                    break;
                default:
                    Log.LogWarning($"{PluginName} {PluginVersion} native hook returned unexpected status code {status}.");
                    break;
            }
        }
        catch (Exception ex)
        {
            Log.LogError($"{PluginName} {PluginVersion} failed to initialize native hook ({hookDllPath}): {ex}");
        }
    }

    private static unsafe int InvokeHookStart(IntPtr exportAddress, string cfgPath, string logPath)
    {
        byte[] cfgUtf8 = Encoding.UTF8.GetBytes(cfgPath);
        byte[] logUtf8 = Encoding.UTF8.GetBytes(logPath);

        var startFn = (delegate* unmanaged[Cdecl]<byte*, nuint, byte*, nuint, int>)exportAddress;
        fixed (byte* cfgPtr = cfgUtf8)
        fixed (byte* logPtr = logUtf8)
        {
            return startFn(cfgPtr, (nuint)cfgUtf8.Length, logPtr, (nuint)logUtf8.Length);
        }
    }
}

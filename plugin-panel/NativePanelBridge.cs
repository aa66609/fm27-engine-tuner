#nullable enable

using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;

namespace FM27EngineTuner.Panel;

public sealed class NativePanelBridge
{
    private IntPtr _handle;
    private IntPtr _fnVersion;
    private IntPtr _fnFree;
    private IntPtr _fnReadSnapshot;
    private IntPtr _fnApplyOp;
    private IntPtr _fnReplaceIfUnchanged;
    private IntPtr _fnInstallHeroConfig;
    private IntPtr _fnHookState;
    private IntPtr _fnResolveTargets;
    private IntPtr _fnStrings;

    public const uint ExpectedApiVersion = 1u;

    public string PluginDir { get; }
    public string HeroFilePath => Path.Combine(PluginDir, "heroes.cfg");
    public uint ApiVersion { get; private set; }
    public bool LibraryLoaded => _handle != IntPtr.Zero;
    public bool ApiSupported => _fnVersion != IntPtr.Zero && ApiVersion == ExpectedApiVersion;
    public bool HasReadApi => ApiSupported && _fnReadSnapshot != IntPtr.Zero && _fnFree != IntPtr.Zero;
    public bool HasWriteApi => ApiSupported && _fnApplyOp != IntPtr.Zero && _fnReplaceIfUnchanged != IntPtr.Zero && _fnFree != IntPtr.Zero;
    public bool HasInstallApi => ApiSupported && _fnInstallHeroConfig != IntPtr.Zero;
    public bool HasHookStateApi => ApiSupported && _fnHookState != IntPtr.Zero && _fnFree != IntPtr.Zero;
    public bool HasResolveTargetsApi => ApiSupported && _fnResolveTargets != IntPtr.Zero && _fnFree != IntPtr.Zero;
    public bool HasStringsApi => ApiSupported && _fnStrings != IntPtr.Zero && _fnFree != IntPtr.Zero;

    public NativePanelBridge(string pluginDir)
    {
        PluginDir = pluginDir;
        TryBind();
    }

    public bool TryBind()
    {
        if (_handle == IntPtr.Zero)
        {
            _handle = TryGetLoaderHandle();
        }
        if (_handle == IntPtr.Zero)
        {
            string hookName = OperatingSystem.IsMacOS() ? "libfm27_engine_hook.dylib"
                : OperatingSystem.IsLinux() ? "libfm27_engine_hook.so" : "fm27_engine_hook.dll";
            string dllPath = Path.Combine(PluginDir, hookName);
            if (File.Exists(dllPath) && NativeLibrary.TryLoad(dllPath, out IntPtr loaded))
            {
                _handle = loaded;
            }
        }
        if (_handle == IntPtr.Zero)
        {
            return false;
        }

        NativeLibrary.TryGetExport(_handle, "fm27_panel_api_version", out _fnVersion);
        NativeLibrary.TryGetExport(_handle, "fm27_panel_free_string", out _fnFree);
        NativeLibrary.TryGetExport(_handle, "fm27_panel_read_snapshot", out _fnReadSnapshot);
        NativeLibrary.TryGetExport(_handle, "fm27_panel_apply_op", out _fnApplyOp);
        NativeLibrary.TryGetExport(_handle, "fm27_panel_replace_if_unchanged", out _fnReplaceIfUnchanged);
        NativeLibrary.TryGetExport(_handle, "fm27_panel_install_hero_config", out _fnInstallHeroConfig);
        NativeLibrary.TryGetExport(_handle, "fm27_panel_hook_state", out _fnHookState);
        NativeLibrary.TryGetExport(_handle, "fm27_panel_resolve_targets", out _fnResolveTargets);
        NativeLibrary.TryGetExport(_handle, "fm27_panel_strings", out _fnStrings);

        if (_fnVersion != IntPtr.Zero)
        {
            ApiVersion = InvokeVersion(_fnVersion);
        }
        return HasReadApi;
    }

    public PanelSnapshotDto? ReadSnapshot(byte langCode)
    {
        if (!HasReadApi) return null;
        string? raw = CallLangJson(_fnReadSnapshot, langCode);
        return string.IsNullOrEmpty(raw) ? null : PanelJsonReader.ParseSnapshot(raw);
    }

    public PanelWriteOutcomeDto ApplyOp(string opJson, byte langCode, uint timeoutMs)
    {
        if (!HasWriteApi)
        {
            return new PanelWriteOutcomeDto { Ok = false, ErrorKind = "no_api", Message = "Panel write export missing" };
        }
        string? raw = CallApplyOp(_fnApplyOp, opJson, langCode, timeoutMs);
        if (string.IsNullOrEmpty(raw))
        {
            return new PanelWriteOutcomeDto { Ok = false, ErrorKind = "internal", Message = "Empty native response" };
        }
        return PanelJsonReader.ParseWriteOutcome(raw);
    }

    public PanelWriteOutcomeDto ReplaceIfUnchanged(ulong fpId, string cfgJson, byte langCode, uint timeoutMs)
    {
        if (!HasWriteApi)
        {
            return new PanelWriteOutcomeDto { Ok = false, ErrorKind = "no_api", Message = "Panel write export missing" };
        }
        string? raw = CallReplace(_fnReplaceIfUnchanged, fpId, cfgJson, langCode, timeoutMs);
        if (string.IsNullOrEmpty(raw))
        {
            return new PanelWriteOutcomeDto { Ok = false, ErrorKind = "internal", Message = "Empty native response" };
        }
        return PanelJsonReader.ParseWriteOutcome(raw);
    }

    public int InstallHeroConfig()
    {
        if (!HasInstallApi) return 1;
        return InvokeInstall(_fnInstallHeroConfig);
    }

    public HookStateDto? ReadHookState(byte langCode)
    {
        if (!HasHookStateApi) return null;
        string? raw = CallLangJson(_fnHookState, langCode);
        return string.IsNullOrEmpty(raw) ? null : PanelJsonReader.ParseHookState(raw);
    }

    public ResolvedTargetsDto? ResolveTargets(byte langCode)
    {
        if (!HasResolveTargetsApi) return null;
        string? raw = CallLangJson(_fnResolveTargets, langCode);
        return string.IsNullOrEmpty(raw) ? null : PanelJsonReader.ParseResolvedTargets(raw);
    }

    public Dictionary<string, string>? ReadStrings(byte langCode)
    {
        if (!HasStringsApi) return null;
        string? raw = CallLangJson(_fnStrings, langCode);
        return string.IsNullOrEmpty(raw) ? null : PanelJsonReader.ParseStrings(raw);
    }

    private static IntPtr TryGetLoaderHandle()
    {
        try
        {
            foreach (Assembly asm in AppDomain.CurrentDomain.GetAssemblies())
            {
                if (!string.Equals(asm.GetName().Name, "FM27EngineTuner", StringComparison.OrdinalIgnoreCase))
                {
                    continue;
                }
                Type? pluginType = asm.GetType("FM27EngineTuner.Plugin", false);
                PropertyInfo? prop = pluginType?.GetProperty("NativeHookHandle", BindingFlags.Public | BindingFlags.Static);
                if (prop?.GetValue(null) is IntPtr h && h != IntPtr.Zero)
                {
                    return h;
                }
            }
        }
        catch
        {
        }
        return IntPtr.Zero;
    }

    private unsafe string? CallLangJson(IntPtr fnPtr, byte langCode)
    {
        var fn = (delegate* unmanaged[Cdecl]<byte, IntPtr>)fnPtr;
        IntPtr ptr = fn(langCode);
        return ConsumeNativeString(ptr);
    }

    private unsafe string? CallApplyOp(IntPtr fnPtr, string json, byte langCode, uint timeoutMs)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(json);
        var fn = (delegate* unmanaged[Cdecl]<byte*, nuint, byte, uint, IntPtr>)fnPtr;
        fixed (byte* p = utf8)
        {
            IntPtr ptr = fn(p, (nuint)utf8.Length, langCode, timeoutMs);
            return ConsumeNativeString(ptr);
        }
    }

    private unsafe string? CallReplace(IntPtr fnPtr, ulong fpId, string json, byte langCode, uint timeoutMs)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(json);
        var fn = (delegate* unmanaged[Cdecl]<ulong, byte*, nuint, byte, uint, IntPtr>)fnPtr;
        fixed (byte* p = utf8)
        {
            IntPtr ptr = fn(fpId, p, (nuint)utf8.Length, langCode, timeoutMs);
            return ConsumeNativeString(ptr);
        }
    }

    private unsafe string? ConsumeNativeString(IntPtr ptr)
    {
        if (ptr == IntPtr.Zero) return null;
        try
        {
            return Marshal.PtrToStringUTF8(ptr);
        }
        finally
        {
            if (_fnFree != IntPtr.Zero)
            {
                var freeFn = (delegate* unmanaged[Cdecl]<IntPtr, void>)_fnFree;
                freeFn(ptr);
            }
        }
    }

    private static unsafe uint InvokeVersion(IntPtr fnPtr)
    {
        var fn = (delegate* unmanaged[Cdecl]<uint>)fnPtr;
        return fn();
    }

    private static unsafe int InvokeInstall(IntPtr fnPtr)
    {
        var fn = (delegate* unmanaged[Cdecl]<int>)fnPtr;
        return fn();
    }
}

#nullable enable

using System;
using System.Collections.Generic;
using FM.UI;
using Il2CppInterop.Runtime;
using SI.Bindable;
using SI.Core;
using UnityEngine;

namespace FM27EngineTuner.Panel;

internal sealed class MutablePlayerSlot
{
    public uint BareUid;
    public uint PersonUid;
    public string Name = string.Empty;
    public string ShirtName = string.Empty;
    public string SquadNumber = string.Empty;
    public string Position = string.Empty;

    public uint EffectiveUid => PersonUid != 0u ? PersonUid : BareUid;

    public SquadPlayerInfo? ToInfo(bool otherClub)
    {
        uint uid = EffectiveUid;
        if (!SquadBindingHelpers.IsValidPlayerUid(uid)) return null;
        string name = SquadBindingHelpers.SanitizeLabel(Name);
        string shirt = SquadBindingHelpers.SanitizeLabel(ShirtName);
        if (string.IsNullOrEmpty(name)) name = shirt;
        if (string.IsNullOrEmpty(name)) name = $"#{uid}";
        string pos = SquadBindingHelpers.SanitizeLabel(Position);
        return new SquadPlayerInfo
        {
            Uid = uid,
            Name = name,
            ShirtName = shirt,
            SquadNumber = SquadBindingHelpers.SanitizeLabel(SquadNumber),
            Position = pos,
            IsGoalkeeper = SquadBindingHelpers.IsGoalkeeperPosition(pos),
            IsOtherClub = otherClub,
        };
    }
}

internal readonly struct ActiveBindEntry
{
    public Bindings.Key ParentKey { get; init; }
    public string RelativePath { get; init; }
    public Bindings.ValueChangedCallback Callback { get; init; }
}

internal static class SquadBindingHelpers
{
    internal const uint ReservedSentinelUid = 0x44420001u;

    internal static bool IsValidPlayerUid(uint uid) =>
        uid != 0u && uid != uint.MaxValue && uid != ReservedSentinelUid;

    internal static string StripZeroWidth(string text)
    {
        if (string.IsNullOrEmpty(text)) return string.Empty;
        return text.Replace("\u200B", string.Empty, StringComparison.Ordinal);
    }

    internal static string SanitizeLabel(string? text)
    {
        if (string.IsNullOrEmpty(text)) return string.Empty;
        string stripped = StripZeroWidth(text);
        var buf = new char[stripped.Length];
        int len = 0;
        for (int i = 0; i < stripped.Length; i++)
        {
            char c = stripped[i];
            if (c == '\r' || c == '\n' || c == '\t') buf[len++] = ' ';
            else if (!char.IsControl(c)) buf[len++] = c;
        }
        return new string(buf, 0, len).Trim();
    }

    internal static bool IsGoalkeeperPosition(string pos)
    {
        if (string.IsNullOrEmpty(pos)) return false;
        string trimmed = pos.Trim();
        return trimmed.Equals("GK", StringComparison.OrdinalIgnoreCase)
            || trimmed.Equals("门将", StringComparison.Ordinal)
            || trimmed.Equals("門將", StringComparison.Ordinal)
            || trimmed.Equals("골키퍼", StringComparison.Ordinal)
            || trimmed.StartsWith("GK ", StringComparison.OrdinalIgnoreCase)
            || trimmed.StartsWith("GK/", StringComparison.OrdinalIgnoreCase);
    }

    internal static BindingSubsystem? FindBindingSubsystem()
    {
        try
        {
            var subs = GameSubsystems.s_subsystems;
            if (subs == null) return null;
            for (int i = 0; i < subs.Count; i++)
            {
                var item = subs[i];
                if (item == null) continue;
                var cast = item.TryCast<BindingSubsystem>();
                if (cast != null) return cast;
            }
        }
        catch
        {
        }
        return null;
    }

    internal static bool TryFindClubKey(BindingSubsystem bindings, out Bindings.Key clubKey, out string playersRelPath)
    {
        clubKey = default;
        playersRelPath = "MainTeam.Players";
        try
        {
            Bindings.Node? root = bindings.m_root;
            if (root != null)
            {
                Bindings.Node? cacheNode = FindChildPrefix(root, "GameStateCache");
                Bindings.Node? mgrNode = cacheNode != null ? FindChildExact(cacheNode, "Manager") : null;
                Bindings.Node? clubNode = mgrNode != null ? FindChildExact(mgrNode, "Club") : null;
                if (clubNode != null)
                {
                    clubKey = clubNode.Key;
                    playersRelPath = "MainTeam.Players";
                    return true;
                }
            }
        }
        catch
        {
        }
        try
        {
            var caches = Resources.FindObjectsOfTypeAll(Il2CppType.Of<GameStateCache>());
            if (caches != null)
            {
                for (int i = 0; i < caches.Length; i++)
                {
                    var cache = caches[i]?.TryCast<GameStateCache>();
                    if (cache == null) continue;
                    Bindings.Key rootKey = cache.m_rootKey;
                    if (rootKey.IsValid())
                    {
                        clubKey = rootKey;
                        playersRelPath = "Manager.Club.MainTeam.Players";
                        return true;
                    }
                }
            }
        }
        catch
        {
        }
        return false;
    }

    internal static bool TryExtractUid(TypedValue? tv, out uint uid)
    {
        uid = 0u;
        if (tv == null || tv.IsNull) return false;
        try
        {
            if (tv.TryGet(out uint u) && IsValidPlayerUid(u))
            {
                uid = u;
                return true;
            }
        }
        catch
        {
        }
        try
        {
            if (tv.TryGet(out int si) && si != 0 && si != -1)
            {
                uint converted = unchecked((uint)si);
                if (IsValidPlayerUid(converted))
                {
                    uid = converted;
                    return true;
                }
            }
        }
        catch
        {
        }
        try
        {
            if (tv.TryGet(out long sl) && sl > 0 && sl <= uint.MaxValue)
            {
                uint converted = (uint)sl;
                if (IsValidPlayerUid(converted))
                {
                    uid = converted;
                    return true;
                }
            }
        }
        catch
        {
        }
        try
        {
            if (tv.TryGet(out ulong ul) && ul > 0 && ul <= uint.MaxValue)
            {
                uint converted = (uint)ul;
                if (IsValidPlayerUid(converted))
                {
                    uid = converted;
                    return true;
                }
            }
        }
        catch
        {
        }
        try
        {
            string? text = tv.AsString();
            if (!string.IsNullOrEmpty(text) && TryParseUidString(text, out uint parsed) && IsValidPlayerUid(parsed))
            {
                uid = parsed;
                return true;
            }
        }
        catch
        {
        }
        return false;
    }

    internal static bool TryParseUidString(string raw, out uint uid)
    {
        uid = 0u;
        string s = StripZeroWidth(raw).Trim();
        if (string.IsNullOrEmpty(s)) return false;
        if (s.StartsWith("r-", StringComparison.OrdinalIgnoreCase)) s = s.Substring(2);
        else if (s.StartsWith("Person:", StringComparison.OrdinalIgnoreCase)) s = s.Substring(7);
        if (uint.TryParse(s, out uint u))
        {
            uid = u;
            return true;
        }
        if (int.TryParse(s, out int si) && si != 0 && si != -1)
        {
            uid = unchecked((uint)si);
            return true;
        }
        return false;
    }

    internal static string? TryReadStringValue(TypedValue? tv)
    {
        if (tv == null || tv.IsNull) return null;
        try
        {
            return tv.AsString();
        }
        catch
        {
            return null;
        }
    }

    internal static void ReleaseBindings(
        BindingSubsystem? bindings,
        List<ActiveBindEntry> activeBinds,
        List<Bindings.Key> tempNodeKeys)
    {
        if (bindings != null)
        {
            for (int i = activeBinds.Count - 1; i >= 0; i--)
            {
                try
                {
                    ActiveBindEntry e = activeBinds[i];
                    Bindings.Key pk = e.ParentKey;
                    Il2CppSystem.ReadOnlySpan<char> sp = Il2CppSystem.MemoryExtensions.AsSpan(e.RelativePath);
                    bindings.Unbind(ref pk, ref sp, e.Callback);
                }
                catch
                {
                }
            }
            for (int i = tempNodeKeys.Count - 1; i >= 0; i--)
            {
                try
                {
                    Bindings.Key tk = tempNodeKeys[i];
                    bindings.Remove(ref tk);
                }
                catch
                {
                }
            }
        }
        activeBinds.Clear();
        tempNodeKeys.Clear();
    }

    internal static void BindPlayerFields(
        BindingSubsystem b,
        Il2CppSystem.Object owner,
        Bindings.Key rootKey,
        MutablePlayerSlot slot,
        List<ActiveBindEntry> track,
        Func<bool> isCurrent,
        Action onFieldUpdated,
        string prefix = "")
    {
        BindField(b, owner, rootKey, prefix + "Person.UniqueId", track, isCurrent, tv =>
        {
            slot.PersonUid = TryExtractUid(tv, out uint uid) ? uid : 0u;
            onFieldUpdated();
        });
        BindField(b, owner, rootKey, prefix + "UniqueId", track, isCurrent, tv =>
        {
            slot.BareUid = TryExtractUid(tv, out uint uid) ? uid : 0u;
            onFieldUpdated();
        });
        BindField(b, owner, rootKey, prefix + "Name", track, isCurrent, tv =>
        {
            string? s = TryReadStringValue(tv);
            if (!string.IsNullOrEmpty(s)) { slot.Name = s; onFieldUpdated(); }
        });
        BindField(b, owner, rootKey, prefix + "ShirtName", track, isCurrent, tv =>
        {
            string? s = TryReadStringValue(tv);
            if (!string.IsNullOrEmpty(s)) { slot.ShirtName = s; onFieldUpdated(); }
        });
        BindField(b, owner, rootKey, prefix + "SquadNumber", track, isCurrent, tv =>
        {
            string? s = TryReadStringValue(tv);
            if (!string.IsNullOrEmpty(s)) { slot.SquadNumber = s; onFieldUpdated(); }
        });
        BindField(b, owner, rootKey, prefix + "PositionCombinedString", track, isCurrent, tv =>
        {
            string? s = TryReadStringValue(tv);
            if (!string.IsNullOrEmpty(s)) { slot.Position = s; onFieldUpdated(); }
        });
    }

    internal static void BindField(
        BindingSubsystem b,
        Il2CppSystem.Object owner,
        Bindings.Key parentKey,
        string relPath,
        List<ActiveBindEntry> track,
        Func<bool> isCurrent,
        Action<TypedValue?> apply)
    {
        try
        {
            Bindings.Key pk = parentKey;
            Il2CppSystem.ReadOnlySpan<char> sp = Il2CppSystem.MemoryExtensions.AsSpan(relPath);
            Bindings.ValueChangedCallback? cb = DelegateSupport.ConvertDelegate<Bindings.ValueChangedCallback>(
                (Action<Bindings.Key, TypedValue>)((_, tv) =>
                {
                    if (isCurrent()) apply(tv);
                }));
            if (cb == null) return;
            Bindings.Key bk = b.Bind(ref pk, ref sp, owner, cb);
            track.Add(new ActiveBindEntry { ParentKey = parentKey, RelativePath = relPath, Callback = cb });
            TypedValue? imm = b.Get(ref bk);
            if (imm != null && !imm.IsNull) apply(imm);
        }
        catch
        {
        }
    }

    internal static bool MatchesQuery(SquadPlayerInfo p, string q)
    {
        if (StripZeroWidth(p.Name).Contains(q, StringComparison.OrdinalIgnoreCase)) return true;
        if (StripZeroWidth(p.ShirtName).Contains(q, StringComparison.OrdinalIgnoreCase)) return true;
        if (!string.IsNullOrEmpty(p.SquadNumber) && p.SquadNumber.Equals(q, StringComparison.OrdinalIgnoreCase)) return true;
        if (p.Uid.ToString().Equals(q, StringComparison.Ordinal)) return true;
        return false;
    }

    private static Bindings.Node? FindChildPrefix(Bindings.Node parent, string prefix)
    {
        for (Bindings.Node? child = parent.FirstChild; child != null; child = child.NextSibling)
        {
            string? name = child.Name;
            if (!string.IsNullOrEmpty(name) && name.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            {
                return child;
            }
        }
        return null;
    }

    private static Bindings.Node? FindChildExact(Bindings.Node parent, string target)
    {
        for (Bindings.Node? child = parent.FirstChild; child != null; child = child.NextSibling)
        {
            string? name = child.Name;
            if (!string.IsNullOrEmpty(name) && name.Equals(target, StringComparison.OrdinalIgnoreCase))
            {
                return child;
            }
        }
        return null;
    }
}

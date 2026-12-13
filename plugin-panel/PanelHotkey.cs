#nullable enable

using System;
using System.Collections.Generic;
using UnityEngine.InputSystem;
using UnityEngine.InputSystem.Controls;

namespace FM27EngineTuner.Panel;

public readonly struct PanelHotkeyBinding
{
    public Key Key { get; init; }
    public bool Ctrl { get; init; }
    public bool Alt { get; init; }
    public bool Shift { get; init; }

    public static PanelHotkeyBinding Default => new() { Key = Key.F1 };

    public string Format()
    {
        var parts = new List<string>(4);
        if (Ctrl) parts.Add("Ctrl");
        if (Alt) parts.Add("Alt");
        if (Shift) parts.Add("Shift");
        parts.Add(FormatKeyName(Key));
        return string.Join("+", parts);
    }

    public bool WasPressedThisFrame(Keyboard kb)
    {
        if (Key == Key.None) return false;
        KeyControl? ctrl = kb[Key];
        if (ctrl == null || !ctrl.wasPressedThisFrame) return false;
        bool hasCtrl = kb.leftCtrlKey.isPressed || kb.rightCtrlKey.isPressed;
        bool hasAlt = kb.leftAltKey.isPressed || kb.rightAltKey.isPressed;
        bool hasShift = kb.leftShiftKey.isPressed || kb.rightShiftKey.isPressed;
        return hasCtrl == Ctrl && hasAlt == Alt && hasShift == Shift;
    }

    public bool IsTextInputKey() =>
        !Ctrl && !Alt && ((Key >= Key.A && Key <= Key.Z) || (Key >= Key.Digit0 && Key <= Key.Digit9) || Key == Key.Backquote);

    public bool IsKnownModConflict()
    {
        if (!Ctrl && !Alt && !Shift && (Key == Key.F8 || Key == Key.F9 || Key == Key.F10))
        {
            return true;
        }
        if (!Ctrl && Alt && !Shift)
        {
            if (Key == Key.S || Key == Key.T) return true;
            if (Key >= Key.Digit1 && Key <= Key.Digit9) return true;
        }
        if (Ctrl && !Alt && Shift && Key == Key.B)
        {
            return true;
        }
        return false;
    }

    public static PanelHotkeyBinding ParseOrDefault(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw)) return Default;
        bool ctrl = false;
        bool alt = false;
        bool shift = false;
        Key key = Key.None;

        foreach (string part in raw.Split('+', StringSplitOptions.RemoveEmptyEntries))
        {
            string tok = part.Trim();
            if (tok.Equals("ctrl", StringComparison.OrdinalIgnoreCase) || tok.Equals("control", StringComparison.OrdinalIgnoreCase))
            {
                ctrl = true;
            }
            else if (tok.Equals("alt", StringComparison.OrdinalIgnoreCase))
            {
                alt = true;
            }
            else if (tok.Equals("shift", StringComparison.OrdinalIgnoreCase))
            {
                shift = true;
            }
            else if (tok.Length == 1 && tok[0] >= '0' && tok[0] <= '9')
            {
                if (Enum.TryParse("Digit" + tok, true, out Key digitKey))
                {
                    key = digitKey;
                }
            }
            else if (!int.TryParse(tok, out _) && Enum.TryParse(tok, true, out Key parsed) && parsed != Key.None && parsed != Key.Escape)
            {
                key = parsed;
            }
        }
        return key == Key.None ? Default : new PanelHotkeyBinding { Key = key, Ctrl = ctrl, Alt = alt, Shift = shift };
    }

    public static bool TryCaptureFromKeyboard(Keyboard kb, out PanelHotkeyBinding captured, out bool cancelled)
    {
        captured = Default;
        cancelled = false;
        if (kb.escapeKey.wasPressedThisFrame)
        {
            cancelled = true;
            return false;
        }
        foreach (Key candidate in CapturableKeys)
        {
            KeyControl? kc = kb[candidate];
            if (kc != null && kc.wasPressedThisFrame)
            {
                captured = new PanelHotkeyBinding
                {
                    Key = candidate,
                    Ctrl = kb.leftCtrlKey.isPressed || kb.rightCtrlKey.isPressed,
                    Alt = kb.leftAltKey.isPressed || kb.rightAltKey.isPressed,
                    Shift = kb.leftShiftKey.isPressed || kb.rightShiftKey.isPressed,
                };
                return true;
            }
        }
        return false;
    }

    private static string FormatKeyName(Key k)
    {
        string s = k.ToString();
        if (s.StartsWith("Digit", StringComparison.Ordinal) && s.Length == 6)
        {
            return s.Substring(5);
        }
        return s;
    }

    private static readonly Key[] CapturableKeys =
    {
        Key.F1, Key.F2, Key.F3, Key.F4, Key.F5, Key.F6, Key.F7, Key.F8, Key.F9, Key.F10, Key.F11, Key.F12,
        Key.A, Key.B, Key.C, Key.D, Key.E, Key.F, Key.G, Key.H, Key.I, Key.J, Key.K, Key.L, Key.M,
        Key.N, Key.O, Key.P, Key.Q, Key.R, Key.S, Key.T, Key.U, Key.V, Key.W, Key.X, Key.Y, Key.Z,
        Key.Digit0, Key.Digit1, Key.Digit2, Key.Digit3, Key.Digit4, Key.Digit5, Key.Digit6, Key.Digit7, Key.Digit8, Key.Digit9,
        Key.Backquote, Key.Insert, Key.Home, Key.End, Key.PageUp, Key.PageDown,
    };
}

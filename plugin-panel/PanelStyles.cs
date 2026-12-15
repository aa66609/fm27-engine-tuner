#nullable enable

using System;
using UnityEngine;
using UnityEngine.UIElements;

namespace FM27EngineTuner.Panel;

public static class PanelStyles
{
    public static readonly Color Glass = new(11f / 255f, 21f / 255f, 16f / 255f, 1f);
    public static readonly Color Raised = new(1f, 1f, 1f, 0.055f);
    public static readonly Color RaisedOpen = new(1f, 1f, 1f, 0.09f);
    public static readonly Color Track = new(1f, 1f, 1f, 0.07f);
    public static readonly Color Line = new(1f, 1f, 1f, 0.10f);
    public static readonly Color LineStrong = new(1f, 1f, 1f, 0.20f);
    public static readonly Color Ink = new(238f / 255f, 244f / 255f, 240f / 255f, 1f);
    public static readonly Color Muted = new(238f / 255f, 244f / 255f, 240f / 255f, 0.70f);
    public static readonly Color Subtle = new(238f / 255f, 244f / 255f, 240f / 255f, 0.50f);
    public static readonly Color Ghost = new(238f / 255f, 244f / 255f, 240f / 255f, 0.30f);
    public static readonly Color Accent = new(82f / 255f, 196f / 255f, 139f / 255f, 1f);
    public static readonly Color AccentInk = new(5f / 255f, 36f / 255f, 26f / 255f, 1f);
    public static readonly Color AccentSoft = new(82f / 255f, 196f / 255f, 139f / 255f, 0.16f);
    public static readonly Color Roll = new(185f / 255f, 160f / 255f, 236f / 255f, 1f);
    public static readonly Color RollSoft = new(185f / 255f, 160f / 255f, 236f / 255f, 0.16f);
    public static readonly Color Boost = new(235f / 255f, 164f / 255f, 94f / 255f, 1f);
    public static readonly Color Warn = new(242f / 255f, 181f / 255f, 78f / 255f, 1f);
    public static readonly Color WarnSoft = new(242f / 255f, 181f / 255f, 78f / 255f, 0.15f);
    public static readonly Color Err = new(244f / 255f, 133f / 255f, 133f / 255f, 1f);
    public static readonly Color ErrSoft = new(244f / 255f, 133f / 255f, 133f / 255f, 0.15f);
    public static readonly Color SheetBg = new(26f / 255f, 42f / 255f, 33f / 255f, 1f);
    public static readonly Color ToastOkBg = new(242f / 255f, 246f / 255f, 243f / 255f, 1f);
    public static readonly Color ToastWarnBg = new(252f / 255f, 239f / 255f, 217f / 255f, 1f);
    public static readonly Color ToastErrBg = new(253f / 255f, 232f / 255f, 232f / 255f, 1f);
    public static readonly Color ToastInk = new(16f / 255f, 32f / 255f, 25f / 255f, 1f);

    public static void SetRadius(VisualElement el, float r)
    {
        el.style.borderTopLeftRadius = r;
        el.style.borderTopRightRadius = r;
        el.style.borderBottomLeftRadius = r;
        el.style.borderBottomRightRadius = r;
    }

    public static void SetBorder(VisualElement el, float width, Color color)
    {
        el.style.borderTopWidth = width;
        el.style.borderRightWidth = width;
        el.style.borderBottomWidth = width;
        el.style.borderLeftWidth = width;
        el.style.borderTopColor = color;
        el.style.borderRightColor = color;
        el.style.borderBottomColor = color;
        el.style.borderLeftColor = color;
    }

    public static void SetPadding(VisualElement el, float v, float h)
    {
        el.style.paddingTop = v;
        el.style.paddingBottom = v;
        el.style.paddingLeft = h;
        el.style.paddingRight = h;
    }

    public static void ResetButton(Button btn)
    {
        btn.style.marginTop = 0;
        btn.style.marginBottom = 0;
        btn.style.marginLeft = 0;
        btn.style.marginRight = 0;
        SetBorder(btn, 0, Color.clear);
        btn.style.backgroundColor = Color.clear;
    }

    public static Label MakeLabel(string text, float size, Color color, bool bold = false, bool wrap = false)
    {
        var lbl = new Label(text);
        PanelFonts.Apply(lbl);
        lbl.style.fontSize = size;
        lbl.style.color = color;
        lbl.style.unityFontStyleAndWeight = FontStyle.Normal;
        if (bold) PanelFonts.ApplyEmphasis(lbl);
        lbl.style.whiteSpace = wrap ? WhiteSpace.Normal : WhiteSpace.NoWrap;
        lbl.style.marginTop = 0;
        lbl.style.marginBottom = 0;
        lbl.style.marginLeft = 0;
        lbl.style.marginRight = 0;
        SetPadding(lbl, 0, 0);
        return lbl;
    }

    public static void ApplyEllipsis(Label lbl)
    {
        lbl.style.overflow = Overflow.Hidden;
        lbl.style.textOverflow = TextOverflow.Ellipsis;
        lbl.style.minWidth = 0;
    }

    public static VisualElement MakeIcon(string iconName, float size, Color tint)
    {
        var box = new VisualElement();
        box.style.width = size;
        box.style.height = size;
        box.style.flexShrink = 0;
        Texture2D? tex = PanelIcons.Get(iconName);
        if (tex != null)
        {
            box.style.backgroundImage = new StyleBackground(tex);
            box.style.unityBackgroundImageTintColor = tint;
        }
        return box;
    }

    public static void BindClick(Button btn, Action onClick)
    {
        btn.add_clicked((Il2CppSystem.Action)onClick);
    }

    public static Button MakePillButton(
        string text,
        Action onClick,
        bool primary = false,
        bool danger = false,
        bool small = false,
        bool enabled = true)
    {
        var btn = new Button();
        ResetButton(btn);
        PanelFonts.Apply(btn);
        btn.text = text;
        btn.SetEnabled(enabled);
        btn.style.flexShrink = 0;
        btn.style.whiteSpace = WhiteSpace.NoWrap;
        btn.style.height = small ? 26 : 32;
        SetPadding(btn, 0, small ? 10 : 14);
        SetRadius(btn, small ? 13 : 16);
        btn.style.fontSize = small ? 12 : 12.5f;
        PanelFonts.ApplyEmphasis(btn);
        btn.style.unityTextAlign = TextAnchor.MiddleCenter;
        if (primary)
        {
            btn.style.backgroundColor = Accent;
            SetBorder(btn, 1, Accent);
            btn.style.color = AccentInk;
        }
        else if (danger)
        {
            btn.style.backgroundColor = ErrSoft;
            SetBorder(btn, 1, Err);
            btn.style.color = Err;
        }
        else
        {
            btn.style.backgroundColor = Raised;
            SetBorder(btn, 1, LineStrong);
            btn.style.color = Ink;
        }
        if (!enabled) btn.style.opacity = 0.45f;
        BindClick(btn, onClick);
        return btn;
    }

    public static Button MakeIconButton(string glyph, Action onClick, bool small = true, bool enabled = true)
    {
        var btn = new Button();
        ResetButton(btn);
        PanelFonts.Apply(btn);
        btn.text = glyph;
        btn.SetEnabled(enabled);
        float sz = small ? 28 : 34;
        btn.style.width = sz;
        btn.style.height = sz;
        btn.style.flexShrink = 0;
        SetRadius(btn, sz * 0.5f);
        btn.style.backgroundColor = Raised;
        SetBorder(btn, 1, enabled ? LineStrong : Line);
        btn.style.color = enabled ? Ink : Subtle;
        btn.style.fontSize = small ? 14 : 15;
        PanelFonts.ApplyEmphasis(btn);
        btn.style.unityTextAlign = TextAnchor.MiddleCenter;
        BindClick(btn, onClick);
        return btn;
    }

    public static Button MakeIconBoxButton(string iconName, Action onClick, bool small = true, bool enabled = true)
    {
        var btn = new Button();
        ResetButton(btn);
        btn.SetEnabled(enabled);
        float sz = small ? 28 : 34;
        btn.style.width = sz;
        btn.style.height = sz;
        btn.style.flexShrink = 0;
        btn.style.alignItems = Align.Center;
        btn.style.justifyContent = Justify.Center;
        SetRadius(btn, sz * 0.5f);
        btn.style.backgroundColor = Raised;
        SetBorder(btn, 1, enabled ? LineStrong : Line);
        btn.Add(MakeIcon(iconName, small ? 13 : 15, enabled ? Ink : Subtle));
        BindClick(btn, onClick);
        return btn;
    }

    public static void StyleDarkTextField(TextField field)
    {
        PanelFonts.Apply(field);
        field.style.unityFontStyleAndWeight = FontStyle.Normal;
        field.style.marginTop = 0;
        field.style.marginBottom = 0;
        field.style.marginLeft = 0;
        field.style.marginRight = 0;
        VisualElement? input = UQueryExtensions.Q(field, (string?)null, "unity-text-field__input")
            ?? UQueryExtensions.Q(field, (string?)null, "unity-base-text-field__input");
        if (!DailySceneGate.IsIl2CppAlive(input)) return;
        PanelFonts.Apply(input);
        input!.style.unityFontStyleAndWeight = FontStyle.Normal;
        input.style.backgroundColor = RaisedOpen;
        input.style.color = Ink;
        input.style.fontSize = 12.5f;
        input.style.height = 30;
        input.style.unityTextAlign = TextAnchor.MiddleLeft;
        SetPadding(input, 4, 10);
        SetRadius(input, 8);
        SetBorder(input, 1, LineStrong);
    }

    public static void StyleDarkScrollView(ScrollView scroll)
    {
        scroll.horizontalScrollerVisibility = ScrollerVisibility.Hidden;
        Scroller? vs = scroll.verticalScroller;
        if (!DailySceneGate.IsIl2CppAlive(vs)) return;
        vs!.style.width = 8;
        vs.style.backgroundColor = Color.clear;
        SetBorder(vs, 0, Color.clear);
        if (DailySceneGate.IsIl2CppAlive(vs.lowButton)) vs.lowButton.style.display = DisplayStyle.None;
        if (DailySceneGate.IsIl2CppAlive(vs.highButton)) vs.highButton.style.display = DisplayStyle.None;
        if (DailySceneGate.IsIl2CppAlive(vs.slider))
        {
            vs.slider.style.width = 8;
            vs.slider.style.marginTop = 4;
            vs.slider.style.marginBottom = 4;
            VisualElement? tracker = UQueryExtensions.Q(vs.slider, (string?)null, "unity-base-slider__tracker");
            if (DailySceneGate.IsIl2CppAlive(tracker))
            {
                tracker!.style.backgroundColor = Track;
                SetBorder(tracker, 0, Color.clear);
                SetRadius(tracker, 3);
                tracker.style.left = 1;
                tracker.style.right = 1;
            }
            VisualElement? dragger = UQueryExtensions.Q(vs.slider, (string?)null, "unity-base-slider__dragger");
            if (DailySceneGate.IsIl2CppAlive(dragger))
            {
                dragger!.style.backgroundColor = LineStrong;
                SetBorder(dragger, 0, Color.clear);
                SetRadius(dragger, 3);
                dragger.style.width = 6;
                dragger.style.left = 1;
            }
        }
    }

    public static VisualElement MakeChip(string text, Color bg, Color fg)
    {
        var chip = new VisualElement();
        chip.style.flexDirection = FlexDirection.Row;
        chip.style.alignItems = Align.Center;
        chip.style.alignSelf = Align.FlexStart;
        chip.style.flexShrink = 0;
        chip.style.height = 20;
        SetPadding(chip, 0, 8);
        SetRadius(chip, 10);
        chip.style.backgroundColor = bg;
        chip.Add(MakeLabel(text, 11, fg, true));
        return chip;
    }

    public static VisualElement MakeSegmentedRow(
        (string Label, bool Active, bool Enabled, Action OnClick)[] items,
        bool small = false,
        bool accentActive = false)
    {
        var track = new VisualElement();
        track.style.flexDirection = FlexDirection.Row;
        track.style.flexGrow = 1;
        track.style.backgroundColor = Track;
        SetRadius(track, small ? 15 : 17);
        SetPadding(track, 3, 3);

        for (int i = 0; i < items.Length; i++)
        {
            var item = items[i];
            var btn = new Button();
            ResetButton(btn);
            PanelFonts.Apply(btn);
            btn.text = item.Label;
            btn.SetEnabled(item.Enabled);
            btn.style.flexGrow = 1;
            btn.style.flexBasis = 0;
            btn.style.height = small ? 24 : 28;
            SetPadding(btn, 0, 6);
            SetRadius(btn, small ? 12 : 14);
            btn.style.fontSize = small ? 12 : 12.5f;
            btn.style.unityTextAlign = TextAnchor.MiddleCenter;
            if (i > 0) btn.style.marginLeft = 2;
            if (item.Active)
            {
                btn.style.backgroundColor = accentActive ? Accent : Ink;
                btn.style.color = accentActive ? AccentInk : ToastInk;
                PanelFonts.ApplyEmphasis(btn);
            }
            else
            {
                btn.style.backgroundColor = Color.clear;
                btn.style.color = item.Enabled ? Muted : Subtle;
                btn.style.unityFontStyleAndWeight = FontStyle.Normal;
            }
            BindClick(btn, item.OnClick);
            track.Add(btn);
        }
        return track;
    }

    public static VisualElement MakeSectionHeader(string title, string? meta = null, Color? metaColor = null)
    {
        var row = new VisualElement();
        row.style.flexDirection = FlexDirection.Row;
        row.style.alignItems = Align.Center;
        row.style.marginTop = 12;
        row.style.marginBottom = 6;
        row.Add(MakeLabel(title, 13, Ink, true));
        if (!string.IsNullOrEmpty(meta))
        {
            var m = MakeLabel(meta, 11.5f, metaColor ?? Subtle);
            m.style.marginLeft = StyleKeyword.Auto;
            row.Add(m);
        }
        return row;
    }

    public static VisualElement MakeCard(bool open = false, bool armed = false)
    {
        var box = new VisualElement();
        box.style.backgroundColor = armed ? ErrSoft : (open ? RaisedOpen : Raised);
        SetRadius(box, 10);
        SetPadding(box, 9, 10);
        box.style.marginBottom = 6;
        if (open) SetBorder(box, 1, LineStrong);
        return box;
    }

    public static VisualElement MakeEmptyBox(
        string iconName,
        string title,
        string body,
        Button? primaryAction = null)
    {
        var box = new VisualElement();
        box.style.alignItems = Align.Center;
        SetPadding(box, 28, 16);

        var circle = new VisualElement();
        circle.style.width = 48;
        circle.style.height = 48;
        SetRadius(circle, 24);
        circle.style.backgroundColor = Raised;
        circle.style.alignItems = Align.Center;
        circle.style.justifyContent = Justify.Center;
        circle.style.marginBottom = 10;
        circle.Add(MakeIcon(iconName, 22, Muted));
        box.Add(circle);

        var t = MakeLabel(title, 15, Ink, true, true);
        t.style.unityTextAlign = TextAnchor.MiddleCenter;
        t.style.marginBottom = 6;
        box.Add(t);

        var p = MakeLabel(body, 12.5f, Muted, false, true);
        p.style.unityTextAlign = TextAnchor.MiddleCenter;
        p.style.maxWidth = 310;
        p.style.marginBottom = 14;
        box.Add(p);

        if (primaryAction != null) box.Add(primaryAction);
        return box;
    }
}

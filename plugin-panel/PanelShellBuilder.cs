#nullable enable

using System;
using UnityEngine;
using UnityEngine.UIElements;

namespace FM27EngineTuner.Panel;

public sealed class PanelShellRefs
{
    public VisualElement Root { get; init; } = null!;
    public VisualElement SyncDot { get; init; } = null!;
    public Label SyncStatusLabel { get; init; } = null!;
    public Label SyncDetailLabel { get; init; } = null!;
    public Label SyncTimingLabel { get; init; } = null!;
    public VisualElement TabsHost { get; init; } = null!;
    public ScrollView ScrollBody { get; init; } = null!;
    public VisualElement SheetSlot { get; init; } = null!;
    public VisualElement ToastSlot { get; init; } = null!;
    public Label MainTitleLabel { get; init; } = null!;
    public Label SubtitleLabel { get; init; } = null!;
    public Label HotkeyPillLabel { get; init; } = null!;
    public Button CloseButton { get; init; } = null!;
    public Label CloseHintLabel { get; init; } = null!;
    public int FontVersion { get; set; }
}

public static class PanelShellBuilder
{
    public const float PanelWidth = 410f;
    public const float PanelDefaultHeight = 680f;
    public const float PanelTop = 56f;
    public const float LeftNavSafeX = 136f;

    public static PanelShellRefs Build(Action onClose)
    {
        var root = new VisualElement();
        root.name = "ftet-hero-panel";
        PanelFonts.Apply(root);
        root.style.unityFontStyleAndWeight = FontStyle.Normal;
        root.style.position = Position.Absolute;
        root.style.width = PanelWidth;
        root.style.height = PanelDefaultHeight;
        root.style.top = PanelTop;
        root.style.right = 16;
        root.style.flexDirection = FlexDirection.Column;
        root.style.backgroundColor = PanelStyles.Glass;
        root.style.overflow = Overflow.Hidden;
        PanelStyles.SetBorder(root, 1, PanelStyles.LineStrong);
        PanelStyles.SetRadius(root, 16);

        var (head, mainTitle, subtitle, keyPill) = BuildHeader();
        head.style.flexShrink = 0;
        root.Add(head);

        var (sync, dot, syncStatus, syncDetail, syncTiming) = BuildSyncRail();
        sync.style.flexShrink = 0;
        root.Add(sync);

        var tabsHost = new VisualElement();
        tabsHost.style.flexDirection = FlexDirection.Row;
        tabsHost.style.alignItems = Align.Center;
        tabsHost.style.flexShrink = 0;
        PanelStyles.SetPadding(tabsHost, 8, 14);
        root.Add(tabsHost);

        var scroll = new ScrollView(ScrollViewMode.Vertical);
        scroll.style.flexGrow = 1;
        scroll.style.flexShrink = 1;
        scroll.style.flexBasis = 0;
        scroll.style.minHeight = 0;
        PanelStyles.SetPadding(scroll.contentContainer, 2, 12);
        PanelStyles.StyleDarkScrollView(scroll);
        root.Add(scroll);

        var sheetSlot = new VisualElement();
        sheetSlot.style.flexShrink = 0;
        root.Add(sheetSlot);

        var toastSlot = new VisualElement();
        toastSlot.style.flexShrink = 0;
        root.Add(toastSlot);

        var foot = new VisualElement();
        foot.style.flexDirection = FlexDirection.Row;
        foot.style.alignItems = Align.Center;
        foot.style.justifyContent = Justify.Center;
        foot.style.flexShrink = 0;
        foot.style.height = 54;
        foot.style.borderTopWidth = 1;
        foot.style.borderTopColor = PanelStyles.Line;
        PanelStyles.SetPadding(foot, 8, 14);

        var closeBtn = PanelStyles.MakePillButton("Close", onClose);
        var closeHint = PanelStyles.MakeLabel("or press F1", 11, PanelStyles.Subtle);
        closeHint.style.marginLeft = 10;
        foot.Add(closeBtn);
        foot.Add(closeHint);
        root.Add(foot);

        return new PanelShellRefs
        {
            Root = root,
            SyncDot = dot,
            SyncStatusLabel = syncStatus,
            SyncDetailLabel = syncDetail,
            SyncTimingLabel = syncTiming,
            TabsHost = tabsHost,
            ScrollBody = scroll,
            SheetSlot = sheetSlot,
            ToastSlot = toastSlot,
            MainTitleLabel = mainTitle,
            SubtitleLabel = subtitle,
            HotkeyPillLabel = keyPill,
            CloseButton = closeBtn,
            CloseHintLabel = closeHint,
            FontVersion = PanelFonts.Version,
        };
    }

    public static void RefreshChromeFonts(PanelShellRefs shell)
    {
        if (shell.FontVersion == PanelFonts.Version) return;
        PanelFonts.Apply(shell.Root);
        PanelFonts.ApplyEmphasis(shell.MainTitleLabel);
        PanelFonts.Apply(shell.SubtitleLabel);
        PanelFonts.Apply(shell.HotkeyPillLabel);
        PanelFonts.ApplyEmphasis(shell.SyncStatusLabel);
        PanelFonts.Apply(shell.SyncDetailLabel);
        PanelFonts.Apply(shell.SyncTimingLabel);
        PanelFonts.ApplyEmphasis(shell.CloseButton);
        PanelFonts.Apply(shell.CloseHintLabel);
        shell.FontVersion = PanelFonts.Version;
    }

    private static (VisualElement Head, Label MainTitle, Label Subtitle, Label KeyPill) BuildHeader()
    {
        var head = new VisualElement();
        head.style.flexDirection = FlexDirection.Row;
        head.style.alignItems = Align.Center;
        head.style.minHeight = 44;
        PanelStyles.SetPadding(head, 10, 14);

        var titleWrap = new VisualElement();
        titleWrap.style.flexDirection = FlexDirection.Row;
        titleWrap.style.alignItems = Align.Center;
        titleWrap.style.flexGrow = 1;
        var mainTitle = PanelStyles.MakeLabel("Engine Tuner", 15, PanelStyles.Ink, true);
        mainTitle.style.marginRight = 8;
        var subtitle = PanelStyles.MakeLabel("Hero Panel", 12, PanelStyles.Muted);
        titleWrap.Add(mainTitle);
        titleWrap.Add(subtitle);
        head.Add(titleWrap);

        var keyPill = PanelStyles.MakeLabel("F1", 11, PanelStyles.Muted);
        keyPill.style.flexShrink = 0;
        PanelStyles.SetBorder(keyPill, 1, PanelStyles.LineStrong);
        PanelStyles.SetRadius(keyPill, 6);
        PanelStyles.SetPadding(keyPill, 1, 6);
        head.Add(keyPill);
        return (head, mainTitle, subtitle, keyPill);
    }

    private static (VisualElement Sync, VisualElement Dot, Label Status, Label Detail, Label Timing) BuildSyncRail()
    {
        var sync = new VisualElement();
        sync.style.flexDirection = FlexDirection.Row;
        sync.style.alignItems = Align.Center;
        sync.style.marginLeft = 14;
        sync.style.marginRight = 14;
        sync.style.paddingTop = 4;
        sync.style.paddingBottom = 8;
        sync.style.borderBottomWidth = 1;
        sync.style.borderBottomColor = PanelStyles.Line;

        var dot = new VisualElement();
        dot.style.width = 7;
        dot.style.height = 7;
        dot.style.flexShrink = 0;
        dot.style.marginRight = 6;
        dot.style.backgroundColor = PanelStyles.Accent;
        PanelStyles.SetRadius(dot, 3.5f);
        sync.Add(dot);

        var syncStatus = PanelStyles.MakeLabel(string.Empty, 11.5f, PanelStyles.Ink, true);
        syncStatus.style.marginRight = 6;
        syncStatus.style.flexShrink = 0;
        var syncDetail = PanelStyles.MakeLabel(string.Empty, 11.5f, PanelStyles.Muted);
        syncDetail.style.flexGrow = 1;
        syncDetail.style.flexShrink = 1;
        PanelStyles.ApplyEllipsis(syncDetail);
        var syncTiming = PanelStyles.MakeLabel(string.Empty, 11, PanelStyles.Subtle);
        syncTiming.style.marginLeft = 6;
        syncTiming.style.flexShrink = 0;
        sync.Add(syncStatus);
        sync.Add(syncDetail);
        sync.Add(syncTiming);
        return (sync, dot, syncStatus, syncDetail, syncTiming);
    }

    public static void PositionAnchored(VisualElement panelRoot, Rect? entryBound, Rect viewport)
    {
        float vh = viewport.height > 200f ? viewport.height : Screen.height;
        float vw = viewport.width > 300f ? viewport.width : Screen.width;
        float height = vh < PanelDefaultHeight + PanelTop + 48f
            ? Math.Max(320f, vh - 104f)
            : PanelDefaultHeight;
        panelRoot.style.height = height;
        panelRoot.style.top = PanelTop;
        panelRoot.style.right = StyleKeyword.Null;

        if (entryBound.HasValue)
        {
            Rect eb = entryBound.Value;
            float left = eb.xMax - PanelWidth;
            if (left < LeftNavSafeX)
            {
                left = eb.xMin;
            }
            left = Math.Clamp(left, 8f, Math.Max(8f, vw - PanelWidth - 8f));
            panelRoot.style.left = left;
        }
        else
        {
            panelRoot.style.left = Math.Max(LeftNavSafeX, vw - PanelWidth - 16f);
        }
    }

    public static VisualElement BuildChangedSheet(
        PanelI18n i18n,
        PendingWriteConflict conflict,
        bool isSaving,
        Action onRetry,
        Action onCancel)
    {
        var box = new VisualElement();
        box.style.marginLeft = 14;
        box.style.marginRight = 14;
        box.style.marginBottom = 8;
        box.style.backgroundColor = PanelStyles.SheetBg;
        PanelStyles.SetBorder(box, 1, PanelStyles.Warn);
        PanelStyles.SetRadius(box, 12);
        PanelStyles.SetPadding(box, 10, 12);

        box.Add(PanelStyles.MakeLabel(i18n.T("heroes.changed_title"), 13, PanelStyles.Warn, true));
        string body = i18n.TF("heroes.changed_body", ("name", conflict.PlayerName), ("preset", conflict.PresetLabel));
        var p = PanelStyles.MakeLabel(body, 11.5f, PanelStyles.Muted, false, true);
        p.style.marginTop = 4;
        p.style.marginBottom = 8;
        box.Add(p);

        var acts = new VisualElement();
        acts.style.flexDirection = FlexDirection.Row;
        acts.style.justifyContent = Justify.FlexEnd;
        var cancel = PanelStyles.MakePillButton(i18n.T("common.cancel"), onCancel, false, false, true, !isSaving);
        cancel.style.marginRight = 6;
        acts.Add(cancel);
        acts.Add(PanelStyles.MakePillButton(i18n.T("heroes.changed_retry"), onRetry, true, false, true, !isSaving));
        box.Add(acts);
        return box;
    }

    public static VisualElement BuildEditSaveBar(PanelI18n i18n, int count, bool isSaving, Action onDiscard, Action onSave)
    {
        var bar = new VisualElement();
        bar.style.flexDirection = FlexDirection.Row;
        bar.style.alignItems = Align.Center;
        bar.style.justifyContent = Justify.FlexEnd;
        bar.style.marginLeft = 14;
        bar.style.marginRight = 14;
        bar.style.marginBottom = 8;
        bar.style.backgroundColor = PanelStyles.SheetBg;
        PanelStyles.SetBorder(bar, 1, PanelStyles.LineStrong);
        PanelStyles.SetRadius(bar, 10);
        PanelStyles.SetPadding(bar, 8, 10);

        var discard = PanelStyles.MakePillButton(i18n.T("edit.discard"), onDiscard, false, false, true, !isSaving);
        discard.style.marginRight = 8;
        bar.Add(discard);
        string saveLabel = i18n.TCount("edit.save_n", count, ("n", count.ToString()));
        bar.Add(PanelStyles.MakePillButton(saveLabel, onSave, true, false, true, !isSaving));
        return bar;
    }

    public static VisualElement BuildToast(PanelI18n i18n, PanelToast toast, Action onClose)
    {
        var box = new VisualElement();
        box.style.flexDirection = FlexDirection.Row;
        box.style.alignItems = Align.FlexStart;
        box.style.marginLeft = 14;
        box.style.marginRight = 14;
        box.style.marginBottom = 8;
        box.style.backgroundColor = toast.Kind switch
        {
            PanelToastKind.Warn => PanelStyles.ToastWarnBg,
            PanelToastKind.Err => PanelStyles.ToastErrBg,
            _ => PanelStyles.ToastOkBg,
        };
        PanelStyles.SetRadius(box, 12);
        PanelStyles.SetPadding(box, 9, 10);

        var body = new VisualElement();
        body.style.flexGrow = 1;
        body.style.minWidth = 0;
        body.Add(PanelStyles.MakeLabel(toast.Title, 12.5f, PanelStyles.ToastInk, true, true));
        if (!string.IsNullOrEmpty(toast.Body))
        {
            var b = PanelStyles.MakeLabel(toast.Body, 11.5f, PanelStyles.ToastInk, false, true);
            b.style.marginTop = 2;
            body.Add(b);
        }
        if (!string.IsNullOrEmpty(toast.ActionLabel) && toast.OnAction != null)
        {
            var actRow = new VisualElement();
            actRow.style.flexDirection = FlexDirection.Row;
            actRow.style.marginTop = 6;
            var btn = PanelStyles.MakePillButton(toast.ActionLabel, toast.OnAction, false, false, true);
            btn.style.color = PanelStyles.ToastInk;
            PanelStyles.SetBorder(btn, 1, new Color(16f / 255f, 32f / 255f, 25f / 255f, 0.30f));
            actRow.Add(btn);
            body.Add(actRow);
        }
        box.Add(body);

        var x = PanelStyles.MakeIconButton("×", onClose, true, true);
        x.style.color = PanelStyles.ToastInk;
        x.style.backgroundColor = Color.clear;
        PanelStyles.SetBorder(x, 0, Color.clear);
        x.tooltip = i18n.T("toast.close");
        box.Add(x);
        return box;
    }
}

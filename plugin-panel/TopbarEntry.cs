#nullable enable

using System;
using UnityEngine;
using UnityEngine.UIElements;

namespace FM27EngineTuner.Panel;

public enum TopbarEntryState
{
    Synced,
    Warn,
    Saving,
    Inactive,
    NeedsUpdate,
}

public sealed class TopbarEntry
{
    public const string EntryElementName = "ftet-topbar-entry";

    private static readonly Color DarkOk = new(107f / 255f, 227f / 255f, 164f / 255f, 1f);
    private static readonly Color DarkWarn = new(255f / 255f, 200f / 255f, 97f / 255f, 1f);
    private static readonly Color DarkOff = new(1f, 1f, 1f, 0.45f);
    private static readonly Color DarkPress = new(1f, 1f, 1f, 0.16f);

    private static readonly Color LightOk = new(19f / 255f, 122f / 255f, 71f / 255f, 1f);
    private static readonly Color LightWarn = new(162f / 255f, 86f / 255f, 10f / 255f, 1f);
    private static readonly Color LightOff = new(21f / 255f, 25f / 255f, 30f / 255f, 0.40f);
    private static readonly Color LightPress = new(0f, 0f, 0f, 0.09f);

    private readonly Action _onClick;
    private IntPtr _mountedMenuPtr;
    private Button? _button;
    private VisualElement? _icon;
    private Label? _label;
    private Label? _countLabel;
    private VisualElement? _dot;
    private bool _isLight;
    private int _fontVersion = -1;
    private int _menuChildCount = -1;
    private (TopbarEntryState, int?, bool, string, bool, byte, bool, int)? _visualKey;

    public bool IsMounted
    {
        get
        {
            try
            {
                return DailySceneGate.IsIl2CppAlive(_button)
                    && DailySceneGate.IsIl2CppAlive(_button!.parent)
                    && _button.panel != null
                    && DailySceneGate.IsUnityAlive(MountedDocument)
                    && MountedDocument!.isActiveAndEnabled;
            }
            catch
            {
                return false;
            }
        }
    }
    public UIDocument? MountedDocument { get; private set; }

    public TopbarEntry(Action onClick)
    {
        _onClick = onClick;
    }

    public bool EnsureMounted(TopbarMountTarget target, byte langCode)
    {
        _isLight = target.IsLightTheme;
        VisualElement menu = target.Menu;
        PanelFonts.ResolveFromHost(target.Document.rootVisualElement, langCode);

        DeduplicateIfChanged(menu);
        if (DailySceneGate.IsIl2CppAlive(_button)
            && _mountedMenuPtr == menu.Pointer
            && DailySceneGate.IsIl2CppAlive(_button!.parent)
            && _button.parent.Pointer == menu.Pointer
            && _button.panel != null)
        {
            MountedDocument = target.Document;
            if (_fontVersion != PanelFonts.Version) ApplyFonts();
            _button.style.display = DisplayStyle.Flex;
            return true;
        }

        Detach();
        _button = BuildButton();
        int idx = menu.IndexOf(target.SearchAnchor);
        menu.Insert(idx >= 0 ? idx : 0, _button);
        _mountedMenuPtr = menu.Pointer;
        _menuChildCount = menu.childCount;
        MountedDocument = target.Document;
        return true;
    }

    public void Hide()
    {
        if (!DailySceneGate.IsIl2CppAlive(_button)) return;
        try
        {
            _button!.style.display = DisplayStyle.None;
        }
        catch
        {
        }
    }

    public void Detach()
    {
        if (_button != null)
        {
            try
            {
                if (DailySceneGate.IsIl2CppAlive(_button))
                {
                    _button.RemoveFromHierarchy();
                }
            }
            catch
            {
            }
            _button = null;
        }
        _icon = null;
        _label = null;
        _countLabel = null;
        _dot = null;
        _mountedMenuPtr = IntPtr.Zero;
        _menuChildCount = -1;
        _visualKey = null;
        MountedDocument = null;
    }

    public Rect? GetWorldBound()
    {
        if (!IsMounted || _button == null) return null;
        Rect r = _button.worldBound;
        if (float.IsNaN(r.x) || r.width <= 0f) return null;
        return r;
    }

    public void UpdateVisual(PanelI18n i18n, TopbarEntryState state, int? count, bool panelOpen, string hotkey)
    {
        if (!IsMounted
            || !DailySceneGate.IsIl2CppAlive(_button)
            || !DailySceneGate.IsIl2CppAlive(_icon)
            || !DailySceneGate.IsIl2CppAlive(_label)
            || !DailySceneGate.IsIl2CppAlive(_countLabel)
            || !DailySceneGate.IsIl2CppAlive(_dot))
        {
            return;
        }

        var key = (state, count, panelOpen, hotkey, _isLight, i18n.ActiveLangCode, i18n.LoadedFromNative, PanelFonts.Version);
        if (key.Equals(_visualKey)) return;
        try
        {
            if (_fontVersion != PanelFonts.Version) ApplyFonts();
            Color okCol = _isLight ? LightOk : DarkOk;
            Color warnCol = _isLight ? LightWarn : DarkWarn;
            Color offCol = _isLight ? LightOff : DarkOff;
            Color pressBg = _isLight ? LightPress : DarkPress;

            string iconName = state switch
            {
                TopbarEntryState.Saving => "sync",
                TopbarEntryState.NeedsUpdate => "unplug",
                _ => "bolt",
            };
            Texture2D? tex = PanelIcons.Get(iconName);
            if (tex != null) _icon!.style.backgroundImage = new StyleBackground(tex);

            _label!.text = state == TopbarEntryState.Saving ? i18n.T("entry.saving") : i18n.T("entry.heroes");

            if (state == TopbarEntryState.NeedsUpdate)
            {
                _countLabel!.text = i18n.T("entry.needs_update");
                _countLabel.style.display = DisplayStyle.Flex;
            }
            else if (count.HasValue)
            {
                _countLabel!.text = i18n.TF("entry.count", ("n", count.Value.ToString()));
                _countLabel.style.display = DisplayStyle.Flex;
            }
            else
            {
                _countLabel!.style.display = DisplayStyle.None;
            }

            if (state == TopbarEntryState.Saving)
            {
                _dot!.style.display = DisplayStyle.None;
            }
            else
            {
                _dot!.style.display = DisplayStyle.Flex;
                _dot.style.backgroundColor = state switch
                {
                    TopbarEntryState.Warn => warnCol,
                    TopbarEntryState.Inactive => offCol,
                    TopbarEntryState.NeedsUpdate => offCol,
                    _ => okCol,
                };
            }

            _icon!.style.unityBackgroundImageTintColor = state switch
            {
                TopbarEntryState.Warn => warnCol,
                TopbarEntryState.Inactive => offCol,
                TopbarEntryState.NeedsUpdate => offCol,
                _ => StyleKeyword.Null,
            };

            _button!.style.backgroundColor = panelOpen ? pressBg : Color.clear;
            _button.style.borderBottomWidth = 2;
            _button.style.borderBottomColor = panelOpen ? okCol : Color.clear;
            _button.tooltip = i18n.TF(panelOpen ? "entry.close_aria" : "entry.open_aria", ("hotkey", hotkey));
            _visualKey = key;
        }
        catch
        {
        }
    }

    private Button BuildButton()
    {
        var btn = new Button();
        btn.name = EntryElementName;
        btn.AddToClassList("nonDiegeticButton");
        btn.AddToClassList("nd-flat-black");
        PanelStyles.ResetButton(btn);
        PanelFonts.Apply(btn);
        btn.style.flexDirection = FlexDirection.Row;
        btn.style.alignItems = Align.Center;
        btn.style.flexShrink = 0;
        btn.style.height = 32;
        PanelStyles.SetPadding(btn, 0, 10);
        PanelStyles.SetRadius(btn, 3);
        btn.style.borderTopWidth = 2;
        btn.style.borderTopColor = Color.clear;
        btn.style.borderBottomWidth = 2;
        btn.style.borderBottomColor = Color.clear;
        PanelStyles.BindClick(btn, _onClick);

        _icon = new VisualElement();
        _icon.AddToClassList("nd-flat-black");
        _icon.style.width = 14;
        _icon.style.height = 14;
        _icon.style.marginRight = 5;
        _icon.style.flexShrink = 0;
        btn.Add(_icon);

        _label = new Label("Heroes");
        _label.AddToClassList("nd-flat-black");
        PanelFonts.Apply(_label);
        _label.style.fontSize = 13.5f;
        PanelFonts.ApplyEmphasis(_label);
        _label.style.whiteSpace = WhiteSpace.NoWrap;
        _label.style.marginRight = 5;
        PanelStyles.SetPadding(_label, 0, 0);
        btn.Add(_label);

        _countLabel = new Label("0");
        _countLabel.AddToClassList("nd-flat-black");
        PanelFonts.Apply(_countLabel);
        _countLabel.style.fontSize = 12.5f;
        PanelFonts.ApplyEmphasis(_countLabel);
        _countLabel.style.opacity = 0.78f;
        _countLabel.style.whiteSpace = WhiteSpace.NoWrap;
        _countLabel.style.marginRight = 6;
        PanelStyles.SetPadding(_countLabel, 0, 0);
        btn.Add(_countLabel);

        _dot = new VisualElement();
        _dot.style.width = 6;
        _dot.style.height = 6;
        _dot.style.flexShrink = 0;
        PanelStyles.SetRadius(_dot, 3);
        btn.Add(_dot);

        _visualKey = null;
        _fontVersion = PanelFonts.Version;
        return btn;
    }

    private void ApplyFonts()
    {
        PanelFonts.Apply(_button);
        PanelFonts.ApplyEmphasis(_label);
        PanelFonts.ApplyEmphasis(_countLabel);
        _fontVersion = PanelFonts.Version;
    }

    private void DeduplicateIfChanged(VisualElement menu)
    {
        int count = menu.childCount;
        if (menu.Pointer == _mountedMenuPtr && count == _menuChildCount) return;
        DeduplicateExisting(menu);
        _menuChildCount = menu.childCount;
    }

    private void DeduplicateExisting(VisualElement menu)
    {
        IntPtr ownPtr = DailySceneGate.IsIl2CppAlive(_button) ? _button!.Pointer : IntPtr.Zero;
        for (int i = menu.childCount - 1; i >= 0; i--)
        {
            VisualElement child = menu[i];
            if (!DailySceneGate.IsIl2CppAlive(child)) continue;
            if (child.name == EntryElementName && (ownPtr == IntPtr.Zero || child.Pointer != ownPtr))
            {
                try { child.RemoveFromHierarchy(); } catch { }
            }
        }
    }
}

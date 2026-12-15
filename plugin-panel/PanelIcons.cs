#nullable enable

using System;
using System.Collections.Generic;
using UnityEngine;

namespace FM27EngineTuner.Panel;

public static class PanelIcons
{
    private static readonly Dictionary<string, Texture2D?> Cache = new(StringComparer.Ordinal);

    private static readonly Dictionary<string, string> RawBase64 = new(StringComparer.Ordinal)
    {
        ["bolt"] = "iVBORw0KGgoAAAANSUhEUgAAABgAAAAYCAYAAADgdz34AAAAt0lEQVR42mP4//8/Ay0xuRqLaWlBPhA/oZUF5v8h4AStLDgLtWANLSyY+h8BJlDbgpj/qKCEmhaoAPEnNAvCqWnBrv+YwJpaFjT9xw7kqWGB13/coBgHJtoCQSB+8J80sJwUC5aTaPgDqKOItgBXEOACXtTIaPI4DG+iVk62xmL4LmoWFeFYLFChpgUlaIbHULuwm4Bk+FRalKZroIafpVWVeQJqgTmtLHgCrS5pVukX07NVQTQGAKb4HQMgazzyAAAAAElFTkSuQmCC",
        ["sync"] = "iVBORw0KGgoAAAANSUhEUgAAABgAAAAYCAYAAADgdz34AAAA4ElEQVR42mP4//8/Ay0xw4ixgAuIXYE4CYpdoWIUW6AOxPOB+N9/TPAPKqdOrgVJOAzGZlESqRYkoRnSBcTGQMwGxcZQMWSQRKwF6kguvwM1DJdDjKFqYD7xIcaC+UiuMiYiIo2R1M+nZjJ1AWIVKHsyki+4CFkgD9VMyHAYOAjElVD2bmJ8cA2q+BEQ9wGxFQ5HXMOSoq4SY8FVLBqvQQ1FV2sFdcQjJHUELdgNVVwJ9T4MEBNs8oQs4EJKopOhYipEGE5STqZ5MvWhIKOpD4qigi6FHV2Ka7pUOKOVPgMAs9QthHjdXloAAAAASUVORK5CYII=",
        ["search"] = "iVBORw0KGgoAAAANSUhEUgAAABgAAAAYCAYAAADgdz34AAAApklEQVR42t2VwQ3AIAgAncUt3MwVGIYZuoZzdAFrEx7EVKFF+tCEmKBygAqh1ho8JWwPiE1yE2xy0JxJbwZAnQ+wALAzViiC0unxC4B7fhtN3XoivSqSp5xz4zPvOCRqAZkdSgIgsb1ZC0CWc80rKdJdjMI+lABx/+8RuN+B+yty/wdvf7IIsdYiEWKtpiJkRc2fQlY1liFkZffikNOrZQIZh32a/gWuDC4o2PFs+AAAAABJRU5ErkJggg==",
        ["reset"] = "iVBORw0KGgoAAAANSUhEUgAAABgAAAAYCAYAAADgdz34AAAAuElEQVR42u2VwQ2AIAxFGcCFSByJgWABZ3AVtuDuodakTRoCSrV6kuSFA8LLp4AOANybuF9wRzAjC/X12EZkJCL+juBYHKivx1otWgoOApKQIiSrpYCZSHSa5ImAkRKvFdTMnSSll6IlyNBvy0WKPCLYlAm48EBzhwVBcaFUAt6ipBCotijSx4UK6AaOq6rIXhQ1vXFMZQqWTJYXjVnF5EKLBYunopcErB67Vk0inRCT5/r/ZX4r2AECySQF22ojkwAAAABJRU5ErkJggg==",
        ["warn"] = "iVBORw0KGgoAAAANSUhEUgAAABgAAAAYCAYAAADgdz34AAABKElEQVR42r2WrxMBQRzFN2iSJpEukSg06ZJRJKNokiZpkuYfuKRplzRJkzRJu6RpkvlaM+/Gm7V349adN/NmzvfH++yFu6NERBXprAsNuBBAS95qFQEICRDmDejLp/p5Ao4IvcOCWi6AKZ16Acea/gooaUcIu2jX4AtqEWacAUs67UT7AU+ovnQF1BH20kG7TaFt1AQzdRdAQIG+BeDT7yAroEvLW9RMgEIvVjcLYEeLzRRAk2q7bwFDWlpT3QZQmIk1/AZwwvBNu2K86GLxC6+CWcFuKmBGIXMLfACb9TntzZIAZe0rhs6WkCoerAjXZv+M3SuyPgArOsXIEtChfsfSH1F/ZQI8au61ewkew0n9PeV4DNhI/tr8FaBSbtvVTh/9wv9VZPYTc7ZceqX6zZwAAAAASUVORK5CYII=",
        ["unplug"] = "iVBORw0KGgoAAAANSUhEUgAAABgAAAAYCAYAAADgdz34AAAAmElEQVR42uVV0QrAIAjsf/qf+10/zW3QIMxmGg7GBOnF7jJPLcxcMr18jaA2nxLgdGqnF/y6c1udEVAXhCD4I4EMRAAcVg08JGas56Ksz9JDPKnL+ixl6f1fzbDTBxAvZ68ILAJ6IwPLaHdUwABPzyBMoElRk2xIpjOd980WbrTUUZE67GoAXCOhFYLowiFrXA8r73dLf/ADVmNDrFFBF7QAAAAASUVORK5CYII=",
        ["folder"] = "iVBORw0KGgoAAAANSUhEUgAAABgAAAAYCAYAAADgdz34AAAAcklEQVR42mP4//8/Ay0xw6gFpFggB8TGeDBFFoAM//sfP5hNiQXG/4kDxdSwAFvwHEaS30wEnkLIAnSXKAPxq/+kAWNSLABhTyJdT7YFxGDjUQtGLaCfBZRgghZQCxiTWpqSAv5CzSSpPiAFy43WyURjAC8QSV2i9Ay/AAAAAElFTkSuQmCC",
    };

    public static Texture2D? Get(string name)
    {
        if (Cache.TryGetValue(name, out Texture2D? cached))
        {
            return cached;
        }
        if (!RawBase64.TryGetValue(name, out string? b64))
        {
            return null;
        }
        try
        {
            byte[] png = Convert.FromBase64String(b64);
            var tex = new Texture2D(2, 2, TextureFormat.RGBA32, false);
            tex.hideFlags = HideFlags.HideAndDontSave;
            tex.filterMode = FilterMode.Bilinear;
            if (ImageConversion.LoadImage(tex, png, false))
            {
                Cache[name] = tex;
                return tex;
            }
            UnityEngine.Object.Destroy(tex);
        }
        catch
        {
        }
        Cache[name] = null;
        return null;
    }

    public static void DisposeAll()
    {
        foreach (var kv in Cache)
        {
            if (kv.Value != null)
            {
                UnityEngine.Object.Destroy(kv.Value);
            }
        }
        Cache.Clear();
    }
}

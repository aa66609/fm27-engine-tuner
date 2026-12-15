#nullable enable

using System;
using System.Text;
using SI.Translation;

namespace FM27EngineTuner.Panel;

internal static class SquadTextClean
{
    internal static string StripZeroWidth(string text)
    {
        if (string.IsNullOrEmpty(text)) return string.Empty;
        return text.Replace("\u200B", string.Empty, StringComparison.Ordinal);
    }

    internal static string StripEmbeddedData(string text)
    {
        try
        {
            if (EmbeddedDataUtilities.ContainsEmbeddedData(text))
            {
                string? removed = EmbeddedDataUtilities.RemoveEmbeddedData(text);
                if (removed != null) return removed;
            }
        }
        catch
        {
        }
        return text;
    }

    internal static string SanitizeLabel(string? text)
    {
        if (string.IsNullOrEmpty(text)) return string.Empty;
        string cleaned = StripResidualEmbeddedTokens(StripEmbeddedData(text));
        string stripped = StripZeroWidth(cleaned);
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

    internal static string StripResidualEmbeddedTokens(string text)
    {
        if (text.IndexOf("AAAC", StringComparison.Ordinal) < 0) return text;
        var sb = new StringBuilder(text.Length);
        int i = 0;
        while (i < text.Length)
        {
            int skip = ResidualTokenLength(text, i);
            if (skip > 0)
            {
                i += skip;
                continue;
            }
            sb.Append(text[i]);
            i++;
        }
        return sb.ToString();
    }

    private static bool IsBinaryDelimiter(char c) =>
        char.IsControl(c) && c != '\r' && c != '\n' && c != '\t';

    private static int Base64Val(char c) =>
        c >= 'A' && c <= 'Z' ? c - 'A' :
        c >= 'a' && c <= 'z' ? c - 'a' + 26 :
        c >= '0' && c <= '9' ? c - '0' + 52 :
        c == '+' ? 62 : c == '/' ? 63 : -1;

    private static bool TailIsEmbeddedBlob(string text, int start, int exactLen, int end)
    {
        if (exactLen == 12 && start + 12 <= end)
        {
            int v10 = Base64Val(text[start + 10]);
            int v11 = Base64Val(text[start + 11]);
            if (v10 >= 0 && v11 >= 0 && (((v10 & 3) << 6) | v11) < 0x20) return true;
        }
        int runA = 0;
        for (int k = start + exactLen; k < end; k++)
        {
            char c = text[k];
            if ((c >= '0' && c <= '9') || c == '+' || c == '/') return true;
            runA = c == 'A' ? runA + 1 : 0;
            if (runA >= 3) return true;
        }
        return false;
    }

    private static int ResidualTokenLength(string text, int i)
    {
        if (i + 12 > text.Length || (i > 0 && IsBase64Char(text[i - 1]))) return 0;
        char c0 = text[i];
        char c1 = text[i + 1];
        int hi = c1 == 'A' ? 0 : c1 == 'Q' ? 1 : c1 == 'g' ? 2 : c1 == 'w' ? 3 : -1;
        if (c0 < 'A' || c0 > 'J' || hi < 0 || string.CompareOrdinal(text, i + 2, "AAAC", 0, 4) != 0) return 0;
        int j = i + 6;
        while (j < text.Length && IsBase64Char(text[j])) j++;
        int eq = 0;
        while (j < text.Length && eq < 2 && text[j] == '=') { j++; eq++; }
        int total = j - i;
        if (total < 12) return 0;
        int payloadLen = ((c0 - 'A') << 2) | hi;
        int exactLen = ((4 + payloadLen + 2) / 3) * 4;
        if (eq > 0 || (j < text.Length && IsBinaryDelimiter(text[j]))) return total;
        if (exactLen >= 8 && exactLen <= total)
        {
            if (total > exactLen && total % 4 == 0 && TailIsEmbeddedBlob(text, i, exactLen, j)) return total;
            return exactLen;
        }
        return total % 4 == 0 ? total : 0;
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

    internal static bool MatchesQuery(SquadPlayerInfo p, string q)
    {
        if (StripZeroWidth(p.Name).Contains(q, StringComparison.OrdinalIgnoreCase)) return true;
        if (StripZeroWidth(p.ShirtName).Contains(q, StringComparison.OrdinalIgnoreCase)) return true;
        if (!string.IsNullOrEmpty(p.SquadNumber) && p.SquadNumber.Equals(q, StringComparison.OrdinalIgnoreCase)) return true;
        if (p.Uid.ToString().Equals(q, StringComparison.Ordinal)) return true;
        return false;
    }

    private static bool IsBase64Char(char c) =>
        (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '+' || c == '/';
}

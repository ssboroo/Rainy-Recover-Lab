using System.Globalization;

namespace RainyRecoverLab;

public partial class Studio
{
    // Keep the picker in sync with src/carve.rs. Metadata recovery uses a
    // separate path and does not need a recognized file signature.
    static readonly HashSet<string> ExportKinds = new(StringComparer.Ordinal)
    {
        "JPEG", "PNG", "ZIP", "WAV", "WEBP", "AVI", "PDF", "MP4", "MOV", "SQLITE", "DOCX", "XLSX", "PPTX",
        "GIF", "GIF87a", "GIF89a", "BMP", "TIFF", "TIFF-LE", "TIFF-BE", "MP3", "FLAC", "MP4-ISOM", "MP4-MP42",
        "MP4-MP41", "M4A", "M4V", "CR2", "CR3", "NEF", "ARW", "DNG", "RAF", "MKV", "WEBM", "EBML", "7Z",
        "RAR", "RAR4", "RAR5",
    };

    internal static bool SupportsExport(string kind) => ExportKinds.Contains(Canonical(kind));

    static bool CanReassemble(string kind) => Canonical(kind) is
        "PNG" or "JPEG" or "ZIP" or "DOCX" or "XLSX" or "PPTX" or "PDF" or "MP4" or "MOV";

    // A session can be edited outside the app. Validate every part, preserve
    // logical order, and let the engine check the assembled bytes again.
    static bool ValidParts(string map, long start, long length, long limit)
    {
        if (map.Length is 0 or > 1344 || length is <= 0 or > 33554432 || start < 0 || limit <= start)
            return false;
        var ranges = new List<(long Start, long End)>();
        long remaining = length;
        foreach (string part in map.Split(','))
        {
            var pair = part.Split(':');
            if (ranges.Count >= 32 || pair.Length != 2 ||
                !long.TryParse(pair[0], NumberStyles.None, CultureInfo.InvariantCulture, out long offset) ||
                !long.TryParse(pair[1], NumberStyles.None, CultureInfo.InvariantCulture, out long count) ||
                count <= 0 || count > remaining || offset > limit - count ||
                (ranges.Count == 0 && offset != start) ||
                ranges.Any(r => r.Start < offset + count && offset < r.End))
                return false;
            ranges.Add((offset, offset + count));
            remaining -= count;
        }
        return remaining == 0 && ranges.Count >= 2;
    }

    void ReceiveAssembly(string[] fields)
    {
        if (source == null || fields.Length != 7 || !CanReassemble(fields[2]) ||
            !long.TryParse(fields[1], out long start) || start < 0 ||
            !long.TryParse(fields[4], out long length) || length <= 0 || start > source.SizeBytes - length)
            return;
        string map = fields[6];
        if (fields[5] == "contiguous" && map == $"{start}:{length}")
            map = "";
        else if (fields[5] != "reassembled" || !ValidParts(map, start, length, source.SizeBytes))
            return;

        bool exists = byOffset.TryGetValue(start, out var h);
        h ??= new Hit { Offset = start, Kind = fields[2], Name = CarveName(fields[2]) };
        if (Canonical(h.Kind) != Canonical(fields[2])) return;
        h.FragmentMap = map;
        h.SizeBytes = length;
        h.Size = FormatBytes(length);
        h.CheckedExtent = true;
        h.State = h.IsFragmented ? "Нэгтгэсэн" : "Шалгасан";
        if (!exists) Add(h);
        else
        {
            h.Notify();
            if (Table.SelectedItem == h) _ = Describe();
        }
    }
}

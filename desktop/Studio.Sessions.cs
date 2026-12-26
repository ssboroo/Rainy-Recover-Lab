using System.IO;
using System.Text.Json;
using Microsoft.Win32;

namespace RainyRecoverLab;

public partial class Studio
{
    // Persist metadata only. Never use the path in a session to open a device.
    const int MaxSessionBytes = 32 << 20;

    static byte[] SessionBytes(SourceState src, IEnumerable<Hit> hits)
    {
        var payload = new
        {
            version = 2, source = src.Path, length = src.SizeBytes, timestamp = DateTimeOffset.UtcNow.ToUnixTimeSeconds(),
            items = hits.Select(h => new
            {
                name = h.Name, folder = h.Folder, kind = h.Kind, size = h.SizeBytes,
                offset = h.Offset, fs = h.FsKind, record = h.Record, entry = h.Entry, partition = h.Partition, map = h.FragmentMap
            })
        };
        var data = JsonSerializer.SerializeToUtf8Bytes(payload);
        if (data.Length > MaxSessionBytes) throw new InvalidDataException("Бүртгэл 32 MiB-аас хэтэрсэн байна.");
        return data;
    }

    static List<Hit> ReadSession(SourceState src, byte[] bytes)
    {
        static InvalidDataException Invalid() => new("Хайлтын бүртгэл буруу эсвэл дутуу байна.");
        static string Field(JsonElement row, string key)
        {
            var text = row.GetProperty(key).GetString();
            if (text == null || text.Length > 32768 || text.Any(char.IsControl)) throw Invalid();
            return text;
        }
        if (bytes.Length > MaxSessionBytes) throw Invalid();
        using var doc = JsonDocument.Parse(bytes, new JsonDocumentOptions { MaxDepth = 8 });
        var root = doc.RootElement;
        int version = root.GetProperty("version").GetInt32();
        if (version is not (1 or 2)) throw Invalid();
        if (!src.Path.Equals(Field(root, "source"), StringComparison.OrdinalIgnoreCase) ||
            (version == 2 && root.GetProperty("length").GetInt64() != src.SizeBytes))
            throw new InvalidDataException("Эх үүсвэр таарахгүй байна. Анх хайсан диск эсвэл дүрсээ сонгоно уу.");

        var entries = root.GetProperty("items");
        if (entries.GetArrayLength() is 0 or > MaxRows) throw Invalid();
        var rows = new List<Hit>();
        var seen = new HashSet<long>();
        foreach (var row in entries.EnumerateArray())
        {
            string kind = Field(row, "kind");
            long offset = row.GetProperty("offset").GetInt64();
            long size = row.GetProperty("size").GetInt64();
            string name = version == 2 ? Field(row, "name") : $"{CategoryOfKind(kind)}_{rows.Count + 1:0000}.{ExtensionOf(kind)}";
            string parent = version == 2 ? Field(row, "folder") : "Зам тодорхойгүй";
            string fs = version == 2 ? Field(row, "fs") : "";
            long rec = version == 2 ? row.GetProperty("record").GetInt64() : -1;
            long entry = version == 2 ? row.GetProperty("entry").GetInt64() : -1;
            int part = version == 2 ? row.GetProperty("partition").GetInt32() : -1;
            if (size < 0 || part < -1 || string.IsNullOrWhiteSpace(name)) throw Invalid();
            bool valid = fs switch
            {
                "" => offset >= 0 && offset < src.SizeBytes && seen.Add(offset) && rec == -1 && entry == -1 && part == -1 &&
                      kind.Length is > 0 and <= 64 && kind.All(c => char.IsAsciiLetterOrDigit(c) || c == '-'),
                "FAT32" => offset == -1 && rec == -1 && entry >= 0 && entry < src.SizeBytes,
                "NTFS" or "exFAT" or "ext4" => offset == -1 && entry == -1 && rec >= 0,
                _ => false
            };
            string map = version == 2 && row.TryGetProperty("map", out _) ? Field(row, "map") : "";
            if (!valid || (map.Length > 0 && (fs != "" || !CanReassemble(kind) ||
                    !ValidParts(map, offset, size, src.SizeBytes)))) throw Invalid();
            rows.Add(new Hit
            {
                Name = name, Folder = parent, Kind = kind, FsKind = fs, Offset = offset, Entry = entry, Record = rec,
                Partition = part, SizeBytes = size, Size = size == 0 ? "—" : FormatBytes(size),
                FragmentMap = map, State = fs != "" ? "Устгасан" : map.Length > 0 ? "Дахин шалгах" :
                    SupportsExport(kind) ? "Илэрсэн" : "Зөвхөн үзэх", Deleted = fs != ""
            });
        }
        return rows;
    }

    async Task SaveScanSession()
    {
        if (source == null || items.Count == 0 || !Idle) return;
        var dlg = new SaveFileDialog { Filter = "Хайлтын бүртгэл|*.json", FileName = "rainy-scan.json" };
        if (dlg.ShowDialog() != true) return;
        try
        {
            string? dir = Path.GetDirectoryName(dlg.FileName);
            if (dir == null) return;
            if (!DestinationSafe(dir, out var why)) { Status.Text = why; return; }
            if (source.DiskNumber == null || DiskMap.NumberForPath(dir) == null)
            {
                Status.Text = "Дискний дугаарыг шалгаж чадсангүй. Өөр диск сонгоно уу.";
                return;
            }
            refreshing = true;
            Update();
            var data = SessionBytes(source, items);
            await using var file = new FileStream(dlg.FileName, FileMode.CreateNew, FileAccess.Write, FileShare.None);
            await file.WriteAsync(data);
            Status.Text = "Хайлтын үр дүнг хадгаллаа.";
        }
        catch (Exception e) { Status.Text = "Хадгалж чадсангүй. Шинэ нэр сонгоно уу. " + Explain(e.Message); }
        finally { refreshing = false; Update(); }
    }

    async Task LoadScanSession()
    {
        if (source == null || !Idle) return;
        var dlg = new OpenFileDialog { Filter = "Хайлтын бүртгэл|*.json" };
        if (dlg.ShowDialog() != true) return;
        try
        {
            refreshing = true;
            Update();
            using var file = File.OpenRead(dlg.FileName);
            if (file.Length is 0 or > MaxSessionBytes) throw new InvalidDataException("Бүртгэлийн хэмжээ тохирохгүй байна.");
            var data = new byte[(int)file.Length];
            await file.ReadExactlyAsync(data);
            var rows = ReadSession(source, data);
            ClearResults();
            foreach (var row in rows)
            {
                if (row.HasOffset) _ = CarveName(row.Kind);
                Add(row);
            }
            ShowPage(1);
            Status.Text = $"{items.Count:N0} илэрц нээлээ. Сэргээхийн өмнө эх дискээ шалгана уу.";
        }
        catch (Exception e) { Status.Text = "Бүртгэл нээгдсэнгүй. " + Explain(e.Message); }
        finally { refreshing = false; Update(); }
    }
}

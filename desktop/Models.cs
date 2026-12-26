using System.ComponentModel;
using System.Windows.Media;

namespace RainyRecoverLab;

public sealed class Hit : INotifyPropertyChanged
{
    public required string Kind { get; init; }
    public required string Name { get; init; }
    public string Folder { get; init; } = "Зам тодорхойгүй";
    public long Entry { get; init; } = -1;
    public long Offset { get; init; } = -1;
    public long Record { get; init; } = -1;
    public int Partition { get; init; } = -1;
    public string Integrity { get; set; } = "";
    public bool CheckedExtent { get; set; }
    public string Category => Studio.CategoryOfKind(Kind);
    public bool Deleted { get; init; }
    public string Size { get; set; } = "—";
    public long SizeBytes { get; set; }
    public string State { get; set; } = "Илэрсэн";
    public string FsKind { get; init; } = "";
    public bool HasOffset => Offset >= 0;
    public bool CanSave => HasOffset && Studio.SupportsExport(Kind);
    public string FragmentMap { get; set; } = "";
    public bool IsFragmented => FragmentMap.Length > 0;
    public bool CanRecover => Record >= 0 || (Entry >= 0 && Kind.ToUpperInvariant() is "JPG" or "JPE" or "PNG" or "ZIP" or "WAV" or "AVI" or "PDF" or "BMP" or "GIF" or "MP4" or "MOV");
    public bool CanSelect => CanSave || CanRecover;
    public string OffsetText => Offset >= 0 ? $"0x{Offset:X8}" : Entry >= 0 ? Entry.ToString() : Record >= 0 ? Record.ToString() : "—";
    public Geometry Icon => Icons.ForKind(Kind);
    bool chosen;
    public bool Chosen
    {
        get => chosen;
        set { if (chosen == value || !CanSelect) return; chosen = value; Notify(); }
    }
    public event PropertyChangedEventHandler? PropertyChanged;
    public void Notify() => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(null));
}

public sealed class DiskInfo
{
    public required int Number { get; init; }
    public required string DevicePath { get; init; }
    public required long SizeBytes { get; init; }
    public required int SectorBytes { get; init; }
    public required string BusType { get; init; }
    public required bool Removable { get; init; }
    public required bool ReadOnly { get; init; }
    public required bool Offline { get; init; }
    public required string Model { get; init; }
    public required string DriveLetters { get; init; }
    public string HealthStatus { get; set; } = "unknown";
    public string HealthLabel => HealthStatus switch
    {
        "healthy" => "Хэвийн",
        "warning" => "Анхаарал",
        "critical" => "Эрсдэлтэй",
        _ => "Тодорхойгүй"
    };
    public string MediaKind => Icons.MediaKind(BusType, Removable, Model);
    public Geometry Icon => Icons.ForMedia(MediaKind);
    public string Title => $"Диск № {Number}";
    public string Capacity => Studio.FormatBytes(SizeBytes);
    public string SectorLabel => $"{SectorBytes} байт";
    public string Letters => string.IsNullOrWhiteSpace(DriveLetters) || DriveLetters == "-" ? "Үсэггүй" : DriveLetters;
}

public sealed class PartitionInfo
{
    public required int Index { get; init; }
    public required string Scheme { get; init; }
    public required string Type { get; init; }
    public required string Name { get; init; }
    public required long StartBytes { get; init; }
    public required long LengthBytes { get; init; }
    public string Label => $"{Index}  ·  {Scheme}  ·  {(string.IsNullOrWhiteSpace(Name) || Name == "-" ? Type : Name)}  ·  {Studio.FormatBytes(LengthBytes)}";
}

public sealed class VolumeInfo
{
    public required string Letter { get; init; }
    public required string Label { get; init; }
    public int? DiskNumber { get; init; }
    public required string Status { get; init; }
    public required bool Selectable { get; init; }
    public string DiskLabel => DiskNumber is int n ? n.ToString() : "—";
}

public sealed class LogicalDrive
{
    public required string Letter { get; init; }
    public required string Root { get; init; }
    public required string DevicePath { get; init; }
    public required string Label { get; init; }
    public required string FileSystem { get; init; }
    public required string DriveType { get; init; }
    public required long TotalBytes { get; init; }
    public required long FreeBytes { get; init; }
    public required bool Ready { get; init; }
    public int? DiskNumber { get; init; }
    public string MediaKind { get; init; } = "DISK";
    public Geometry Icon => Icons.ForMedia(MediaKind);
    public string Title
    {
        get
        {
            var tag = Label == "Шошгогүй" && DriveType == "USB" ? "USB" : Label;
            return string.IsNullOrWhiteSpace(tag) ? Letter : $"{Letter} — {tag}";
        }
    }
    public string FsBadge => string.IsNullOrWhiteSpace(FileSystem) ? "Тодорхойгүй" : FileSystem;
    public long UsedBytes => Math.Max(0, TotalBytes - FreeBytes);
    public double UsedPercent => TotalBytes <= 0 ? 0 : Math.Clamp(100.0 * UsedBytes / TotalBytes, 0, 100);
    public string CapacityText => TotalBytes <= 0 ? "Хэмжээ тодорхойгүй" : $"{Studio.FormatBytes(UsedBytes)} / {Studio.FormatBytes(TotalBytes)}";
}

public sealed class LogEntry
{
    public required string Event { get; init; }
    public required string Time { get; init; }
    public required string Status { get; init; }
    public required string Tone { get; init; }
}

public sealed class BadRegion
{
    public required long Start { get; init; }
    public required long Length { get; init; }
    public string StartText => Start.ToString("N0");
    public string LengthText => Studio.FormatBytes(Length);
    public string State { get; init; } = "Уншаагүй";
}

public sealed class SourceState
{
    public required string Path { get; init; }
    public required string DisplayName { get; init; }
    public required bool Physical { get; init; }
    public int? DiskNumber { get; init; }
    public required long SizeBytes { get; init; }
    public required int SectorBytes { get; set; }
    public required string MediaKind { get; init; }
    public bool LogicalVolume { get; init; }
    public string FileSystem { get; init; } = "";
    public Geometry Icon => LogicalVolume ? Icons.ForMedia(MediaKind) : Physical ? Icons.ForMedia(MediaKind) : Icons.ImageFile;
}

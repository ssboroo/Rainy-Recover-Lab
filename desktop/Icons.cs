using System.Windows.Media;

namespace RainyRecoverLab;

public static class Icons
{
    public static readonly Geometry RainDisk = Parse("F0 M202 20 C154 86 69 178 69 247 C69 319.4 127.6 379 200 379 C272.4 379 331 319.4 331 247 C331 178 251 85 202 20 Z M294 249 A74 74 0 1 1 146 249 A74 74 0 1 1 294 249 Z M235 249 A15 15 0 1 1 205 249 A15 15 0 1 1 235 249 Z");
    public static readonly Geometry Home = Parse("M4,15 L16,4 28,15 V28 H20 V19 H12 V28 H4 Z");
    public static readonly Geometry Stack = Parse("M3,10 L16,4 29,10 16,16Z M3,16 L16,22 29,16 M3,22 L16,28 29,22");
    public static readonly Geometry Moon = Parse("M24,19 A11,11 0 0 1 12,5 A12,12 0 1 0 24,19Z");
    public static readonly Geometry Disk = Parse("M4,19 L8,7 H24 L28,19 V25 H4 Z M4,19 H28 M9,22 H10 M14,22 H15");
    public static readonly Geometry Nvme = Parse("M5,11 H27 V21 H5 Z M8,14 H12 V18 H8 Z M14,14 H18 V18 H14 Z M20,14 H24 V18 H20 Z M7,8 H11 V11 H7 Z M21,8 H25 V11 H21 Z");
    public static readonly Geometry Hdd = Parse("M16,5 A11,11 0 1 1 15.9,5 Z M16,12 A4,4 0 1 1 15.9,12 Z M16,16 H24");
    public static readonly Geometry Usb = Parse("M12,4 H20 V10 H22 V20 C22,23 20,26 16,26 C12,26 10,23 10,20 V10 H12 Z M14,6 H18 V9 H14 Z");
    public static readonly Geometry Sd = Parse("M9,4 H20 L24,8 V28 H9 Z M12,8 H15 V13 H12 Z M17,8 H20 V13 H17 Z");
    public static readonly Geometry ImageFile = Parse("M7,5 H20 L25,10 V27 H7 Z M20,5 V10 H25 M10,22 L14,16 L17,19 L20,15 L23,22 Z");
    public static readonly Geometry Search = Parse("M14,6 A8,8 0 1 1 13.9,6 Z M20,20 L26,26");
    public static readonly Geometry Folder = Parse("M4,9 H13 L15,12 H28 V25 H4 Z");
    public static readonly Geometry Tools = Parse("M6,10 H26 M6,16 H26 M6,22 H26 M11,8 V12 M20,14 V18 M14,20 V24");
    public static readonly Geometry Log = Parse("M8,4 H20 L24,8 V28 H8 Z M20,4 V8 H24 M11,13 H21 M11,17 H21 M11,21 H18");
    public static readonly Geometry Settings = Parse("M16,11 A5,5 0 1 1 15.9,11 Z M16,4 V8 M16,24 V28 M4,16 H8 M24,16 H28 M7.5,7.5 L10.2,10.2 M21.8,21.8 L24.5,24.5 M24.5,7.5 L21.8,10.2 M10.2,21.8 L7.5,24.5");
    public static readonly Geometry Shield = Parse("M16,4 L26,8 V16 C26,22 21.5,26.5 16,28 C10.5,26.5 6,22 6,16 V8 Z M12,16 L15,19 L21,13");
    public static readonly Geometry Photo = Parse("M5,8 H27 V24 H5 Z M9,20 L13,14 L16,18 L19,15 L23,20 Z M11,12 A1.6,1.6 0 1 1 10.9,12 Z");
    public static readonly Geometry Pdf = Parse("M8,4 H19 L24,9 V28 H8 Z M19,4 V9 H24 M11,16 H21 M11,20 H18");
    public static readonly Geometry Zip = Parse("M8,4 H24 V28 H8 Z M14,4 V8 H18 V12 H14 V16 H18 V20 H14 V24 H18");
    public static readonly Geometry Audio = Parse("M12,10 V22 C12,24 10,25 8.5,24 C7,23 7,21 8.5,20 C10,19 12,20 12,20 V12 L22,9 V19 C22,21 20,22 18.5,21 C17,20 17,18 18.5,17 C20,16 22,17 22,17");
    public static readonly Geometry Video = Parse("M5,9 H20 V23 H5 Z M20,13 L27,9 V23 L20,19 Z");
    public static readonly Geometry Office = Parse("M8,4 H20 L24,8 V28 H8 Z M20,4 V8 H24 M11,13 H21 M11,17 H21 M11,21 H17");
    public static readonly Geometry Database = Parse("M16,5 C21,5 25,6.6 25,8.5 C25,10.4 21,12 16,12 C11,12 7,10.4 7,8.5 C7,6.6 11,5 16,5 Z M7,8.5 V23.5 C7,25.4 11,27 16,27 C21,27 25,25.4 25,23.5 V8.5 M7,16 C7,17.9 11,19.5 16,19.5 C21,19.5 25,17.9 25,16");
    public static readonly Geometry File = Parse("M8,4 H19 L24,9 V28 H8 Z M19,4 V9 H24");
    public static readonly Geometry Check = Parse("M7,16 L13,22 L25,9");
    public static readonly Geometry Warning = Parse("M16,5 L28,26 H4 Z M16,13 V19 M16,22 V24");
    public static readonly Geometry Refresh = Parse("M27,14 A11,11 0 1 0 25,23 M27,6 V14 H19");
    public static readonly Geometry Clone = Parse("M8,8 H20 V20 H8 Z M12,12 H24 V24 H12 Z");
    public static readonly Geometry Mail = Parse("M4,8 H28 V24 H4 Z M4,8 L16,17.5 L28,8 L28,11 L16,20.5 L4,11 Z");
    public static readonly Geometry Phone = Parse("M9.2,4.8 C10.4,4.2 12.2,4.8 12.8,6.1 L14.4,9.4 C14.9,10.4 14.6,11.6 13.7,12.3 L12.4,13.3 C13.6,16.1 15.9,18.4 18.7,19.6 L19.7,18.3 C20.4,17.4 21.6,17.1 22.6,17.6 L25.9,19.2 C27.2,19.8 27.8,21.6 27.2,22.8 L26.1,25.1 C25.5,26.3 24.1,27 22.8,26.7 C14.6,24.8 7.2,17.4 5.3,9.2 C5,7.9 5.7,6.5 6.9,5.9 Z");

    public static Geometry ForMedia(string kind) => kind switch
    {
        "NVMe" or "SSD" => Nvme,
        "HDD" => Hdd,
        "USB" => Usb,
        "SD" => Sd,
        _ => Disk
    };

    public static string MediaKind(string bus, bool removable, string model)
    {
        var text = (bus + " " + model).ToUpperInvariant();
        if (text.Contains("NVME") || bus.Equals("NVMe", StringComparison.OrdinalIgnoreCase)) return "NVMe";
        if (text.Contains("MMC") || text.Contains(" SD") || bus.Equals("SD", StringComparison.OrdinalIgnoreCase)) return "SD";
        if (bus.Equals("USB", StringComparison.OrdinalIgnoreCase) || removable) return "USB";
        if (text.Contains("SSD")) return "SSD";
        if (bus.Equals("SATA", StringComparison.OrdinalIgnoreCase) || bus.Equals("ATA", StringComparison.OrdinalIgnoreCase)) return "HDD";
        return "DISK";
    }

    public static Geometry ForKind(string kind)
    {
        var k = kind.ToUpperInvariant();
        if (k is "JPEG" or "JPG" or "JPE" or "PNG" or "GIF" or "GIF87A" or "GIF89A" or "BMP" or "TIFF" or "TIFF-LE" or "TIFF-BE" or "WEBP" or "HEIC" or "HEIX" or "AVIF" or "CR2" or "CR3" or "NEF" or "ARW" or "DNG" or "RAF" or "PSD" or "ICO") return Photo;
        if (k is "PDF" or "RTF" or "OLE") return Pdf;
        if (k is "ZIP" or "7Z" or "RAR" or "RAR4" or "RAR5" or "GZIP" or "CAB") return Zip;
        if (k is "WAV" or "MP3" or "FLAC" or "M4A" or "OGG" or "AIFF" or "AIFC" or "AMR") return Audio;
        if (k is "MP4" or "MOV" or "AVI" or "M4V" or "MP4-ISOM" or "MP4-MP42" or "MP4-MP41" or "MKV" or "WEBM" or "EBML" or "3GP" or "3G2" or "FLV") return Video;
        if (k is "DOCX" or "XLSX" or "PPTX" or "DOC" or "XLS" or "PPT") return Office;
        if (k is "SQLITE") return Database;
        return File;
    }

    static Geometry Parse(string data)
    {
        var g = Geometry.Parse(data);
        g.Freeze();
        return g;
    }
}

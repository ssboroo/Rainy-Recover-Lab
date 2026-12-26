using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace RainyRecoverLab;

// The engine publishes to the root of a verified volume. Never enumerate or
// move other files in that root, including sessions and previously reused files.
internal sealed class ExportReceipts
{
    readonly HashSet<long> reused = new();
    readonly HashSet<string> created = new(StringComparer.OrdinalIgnoreCase);

    public int Count => created.Count;
    public int ReusedCount => reused.Count;

    public void Reused(long offset) => reused.Add(offset);

    public void Created(string path, long? offset = null)
    {
        if (offset.HasValue && reused.Contains(offset.Value)) return;
        var file = Path.GetFileName(path);
        if (file.StartsWith("Rainy-", StringComparison.Ordinal) &&
            Path.IsPathFullyQualified(path) && Path.GetPathRoot(path)?.TrimEnd('\\') + "\\" + file == path &&
            !file.EndsWith(".partial", StringComparison.OrdinalIgnoreCase) &&
            !file.EndsWith(".rrsession", StringComparison.OrdinalIgnoreCase) &&
            file.IndexOfAny(Path.GetInvalidFileNameChars()) < 0)
            created.Add(path);
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool GetVolumeNameForVolumeMountPoint(string root, StringBuilder guid, int capacity);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool MoveFileEx(string from, string to, uint flags);

    internal static bool LocalFolder(string folder)
    {
        try
        {
            var dir = new DirectoryInfo(folder);
            if (dir.Root.FullName.Length != 3 || dir.Root.FullName[1] != ':') return false;
            if (new DriveInfo(dir.Root.FullName).DriveType is not (DriveType.Fixed or DriveType.Removable)) return false;
            for (DirectoryInfo? current = dir; current != null; current = current.Parent)
                if (!current.Exists || (current.Attributes & FileAttributes.ReparsePoint) != 0) return false;
            return true;
        }
        catch (Exception) { return false; }
    }

    public int PlaceIn(string folder)
    {
        if (!LocalFolder(folder)) return 0;
        var root = Path.GetPathRoot(folder)!;
        var guid = new StringBuilder(64);
        if (!GetVolumeNameForVolumeMountPoint(root, guid, guid.Capacity)) return 0;
        var prefix = guid.ToString();
        var relative = Path.GetRelativePath(root, folder);
        int placed = 0;
        foreach (var file in created)
        {
            if (!file.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) continue;
            if (relative == ".") { placed++; continue; }
            var dest = Path.Combine(prefix, relative, Path.GetFileName(file));
            // Neither replace existing files nor copy across volumes.
            if (MoveFileEx(file, dest, 0)) placed++;
        }
        return placed;
    }
}

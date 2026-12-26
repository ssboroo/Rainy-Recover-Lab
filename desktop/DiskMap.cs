using System.IO;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace RainyRecoverLab;

static class DiskMap
{
    const uint IoctlStorageGetDeviceNumber = 0x002D1080;

    [StructLayout(LayoutKind.Sequential)]
    struct StorageDeviceNumber
    {
        public uint DeviceType;
        public uint DeviceNumber;
        public uint PartitionNumber;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool DeviceIoControl(SafeFileHandle hDevice, uint dwIoControlCode,
        IntPtr lpInBuffer, uint nInBufferSize, out StorageDeviceNumber lpOutBuffer,
        uint nOutBufferSize, out uint lpBytesReturned, IntPtr lpOverlapped);

    public static int? NumberForLetter(string letter)
    {
        if (letter.Length < 1) return null;
        char c = char.ToUpperInvariant(letter[0]);
        if (c is < 'A' or > 'Z') return null;
        try
        {
            using var handle = File.OpenHandle($@"\\.\{c}:", FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            if (!DeviceIoControl(handle, IoctlStorageGetDeviceNumber, IntPtr.Zero, 0, out var info,
                    (uint)Marshal.SizeOf<StorageDeviceNumber>(), out _, IntPtr.Zero))
                return null;
            return (int)info.DeviceNumber;
        }
        catch
        {
            return null;
        }
    }

    public static int? NumberForPath(string path)
    {
        if (string.IsNullOrWhiteSpace(path)) return null;
        var trimmed = path.Trim();
        var lower = trimmed.ToLowerInvariant();
        if (lower.StartsWith(@"\\.\physicaldrive") && int.TryParse(lower["\\\\.\\physicaldrive".Length..], out var n))
            return n;
        if (lower.StartsWith(@"\\.\") && trimmed.Length >= 6 && trimmed[5] == ':')
            return NumberForLetter(trimmed[4..5]);
        if (trimmed.Length >= 2 && trimmed[1] == ':')
            return NumberForLetter(trimmed[..1]);
        try
        {
            var root = Path.GetPathRoot(Path.GetFullPath(trimmed));
            if (!string.IsNullOrEmpty(root) && root.Length >= 1)
                return NumberForLetter(root[..1]);
        }
        catch { }
        return null;
    }
}

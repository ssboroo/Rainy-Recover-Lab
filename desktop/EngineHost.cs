using System.IO;
using System.Reflection;
using System.Security.Cryptography;

namespace RainyRecoverLab;

static class EngineHost
{
    public static string ExePath { get; private set; } = "";
    static string? extractDir;
    static bool createdEngine;
    static FileStream? engineLock;

    public static int Prepare(string[] args, out string error)
    {
        error = "";
        try
        {
            string? overridePath = EngineOverride(args);
            Stream? stream = null;
            if (!string.IsNullOrWhiteSpace(overridePath))
            {
                stream = File.Open(overridePath, FileMode.Open, FileAccess.Read, FileShare.Read);
            }
            else
            {
                stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("rainy-recover.exe");
                if (stream == null)
                {
                    var beside = Path.Combine(AppContext.BaseDirectory, "rainy-recover.exe");
                    if (File.Exists(beside))
                    {
                        stream = File.Open(beside, FileMode.Open, FileAccess.Read, FileShare.Read);
                    }
                }
            }
            if (stream == null)
            {
                error = "Хөдөлгүүр олдсонгүй. RainyRecoverLab-Portable.exe файлыг дахин татна уу.";
                return 23;
            }
            using (stream)
            {
                var digest = CustomAttributeExtensions
                    .GetCustomAttributes<AssemblyMetadataAttribute>(typeof(Program).Assembly)
                    .SingleOrDefault(a => a.Key == "EngineSha256")?.Value;
                using var copy = new MemoryStream();
                stream.CopyTo(copy);
                var bytes = copy.ToArray();
                var actual = Convert.ToHexString(SHA256.HashData(bytes));
#if DEBUG
                digest = string.IsNullOrEmpty(digest) ? actual : digest;
#endif
                if (string.IsNullOrEmpty(digest) || !actual.Equals(digest, StringComparison.OrdinalIgnoreCase))
                {
                    error = "Хөдөлгүүр таарахгүй байна. RainyRecoverLab-Portable.exe файлыг албан ёсны багцаас дахин авна уу.";
                    return 23;
                }
                // Run only the verified bytes, even when given a separate engine path.
                var root = Directory.CreateDirectory(Path.Combine(Path.GetTempPath(), "RainyRecoverLab"));
                if ((root.Attributes & FileAttributes.ReparsePoint) != 0)
                    throw new IOException("Хөдөлгүүрийн түр хавтас холбоос байж болохгүй.");
                extractDir = Path.Combine(root.FullName, $"run-{Guid.NewGuid():N}");
                Directory.CreateDirectory(extractDir);
                ExePath = Path.Combine(extractDir, "rainy-recover.exe");
                using (var output = new FileStream(ExePath, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                {
                    createdEngine = true;
                    output.Write(bytes);
                }
                engineLock = new FileStream(ExePath, FileMode.Open, FileAccess.Read, FileShare.Read);
                if (!Convert.ToHexString(SHA256.HashData(engineLock)).Equals(actual, StringComparison.Ordinal))
                {
                    error = "Дискэнд задалсан хөдөлгүүрийн өгөгдөл таарахгүй байна.";
                    return 23;
                }
                return 0;
            }
        }
        catch (Exception e)
        {
            error = e.Message;
            return 1;
        }
    }

    public static void Cleanup()
    {
        if (string.IsNullOrEmpty(extractDir)) return;
        try
        {
            engineLock?.Dispose();
            engineLock = null;
            if (createdEngine) File.Delete(ExePath);
            createdEngine = false;
            // Do not recursively delete anything another process may have created.
            if (Directory.Exists(extractDir))
                Directory.Delete(extractDir, false);
            var root = Path.Combine(Path.GetTempPath(), "RainyRecoverLab");
            if (Directory.Exists(root) && !Directory.EnumerateFileSystemEntries(root).Any())
                Directory.Delete(root, false);
        }
        catch { }
        extractDir = null;
    }

    public static string? EngineOverride(string[] args)
    {
        for (int i = 0; i < args.Length - 1; i++)
        {
            if (args[i] == "--engine") return args[i + 1];
        }
        return null;
    }

    public static bool HasSmoke(string[] args) => args.Contains("--smoke");
}

using System.IO;
using System.Reflection;
using System.Security.Cryptography;

namespace RainyRecoverLab;

static class EngineHost
{
    public static string ExePath { get; private set; } = "";
    static string? extractDir;

    public static int Prepare(string[] args, bool smoke, out string error)
    {
        error = "";
        try
        {
            string? overridePath = EngineOverride(args);
            Stream? stream = null;
            string? sourcePath = null;
            if (!string.IsNullOrWhiteSpace(overridePath))
            {
                sourcePath = overridePath;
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
                        sourcePath = beside;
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
                if (sourcePath != null && overridePath != null)
                {
                    ExePath = Path.GetFullPath(sourcePath);
                    return 0;
                }
                extractDir = Path.Combine(Path.GetTempPath(), "RainyRecoverLab", $"run-{Environment.ProcessId}");
                Directory.CreateDirectory(extractDir);
                ExePath = Path.Combine(extractDir, "rainy-recover.exe");
                File.WriteAllBytes(ExePath, bytes);
                return 0;
            }
        }
        catch (Exception e)
        {
            error = e.Message;
            _ = smoke;
            return 1;
        }
    }

    public static void Cleanup()
    {
        if (string.IsNullOrEmpty(extractDir)) return;
        try
        {
            if (Directory.Exists(extractDir))
                Directory.Delete(extractDir, true);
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

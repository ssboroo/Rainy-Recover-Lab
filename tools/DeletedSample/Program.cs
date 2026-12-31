using System.Buffers.Binary;
using System.Security.Cryptography;
using DiscUtils.Fat;

// Build a disposable volume entirely in memory. The filesystem driver creates
// and deletes a regular file. No host disk or mounted volume is a test target.
if (args.Length != 2) throw new ArgumentException("Expected application icon and new sample image path");
var icon = File.ReadAllBytes(args[0]);
var pos = 6 + (BitConverter.ToUInt16(icon, 4) - 1) * 16;
var original = icon.AsSpan(BitConverter.ToInt32(icon, pos + 12), BitConverter.ToInt32(icon, pos + 8)).ToArray();
if (original.Length <= 512 || !original.AsSpan(1, 3).SequenceEqual("PNG"u8))
    throw new InvalidDataException("Expected a multi-cluster PNG");

const int sectors = 70000, reserved = 32, fatSectors = 600;
var bytes = new byte[sectors * 512];
void U16(int p, ushort v) => BinaryPrimitives.WriteUInt16LittleEndian(bytes.AsSpan(p), v);
void U32(int p, uint v) => BinaryPrimitives.WriteUInt32LittleEndian(bytes.AsSpan(p), v);
bytes[0] = 0xEB; bytes[1] = 0x58; bytes[2] = 0x90;
"MSWIN4.1"u8.CopyTo(bytes.AsSpan(3));
U16(11,512); bytes[13] = 1; U16(14,reserved); bytes[16] = 2; bytes[21] = 0xF8;
U16(24,63); U16(26,255); U32(32,sectors); U32(36,fatSectors);
U32(44,2); U16(48,1); U16(50,6); bytes[64]=0x80; bytes[66]=0x29;
U32(67,0x5241494E); "RAINY LAB  "u8.CopyTo(bytes.AsSpan(71)); "FAT32   "u8.CopyTo(bytes.AsSpan(82));
U16(510,0xAA55);
U32(512,0x41615252); U32(512+484,0x61417272); U32(512+488,uint.MaxValue);
U32(512+492,3); U32(512+508,0xAA550000);
Array.Copy(bytes,0,bytes,6*512,1024);
foreach (int copy in new[]{reserved, reserved + fatSectors})
{
    U32(copy*512,0x0FFFFFF8); U32(copy*512+4,0x0FFFFFFF); U32(copy*512+8,0x0FFFFFFF);
}
using (var memory = new MemoryStream(bytes))
using (var volume = new FatFileSystem(memory))
{
    const string file = @"PHOTOS\RAINY.PNG";
    volume.CreateDirectory("PHOTOS");
    using (var output = volume.OpenFile(file, FileMode.CreateNew, FileAccess.Write))
        output.Write(original, 0, original.Length);
    using (var reopened = volume.OpenFile(file, FileMode.Open, FileAccess.Read))
    {
        var check = new byte[original.Length];
        reopened.ReadExactly(check);
        if (!check.SequenceEqual(original)) throw new IOException("Fixture write mismatch");
    }
    volume.DeleteFile(file);
    if (volume.FileExists(file)) throw new IOException("File was not deleted");
}
using var image = new FileStream(args[1], FileMode.CreateNew, FileAccess.Write, FileShare.None);
image.Write(bytes);
Console.WriteLine($"Rainy sample - deleted PHOTOS/RAINY.PNG {original.Length} bytes SHA256={Convert.ToHexString(SHA256.HashData(original))}");

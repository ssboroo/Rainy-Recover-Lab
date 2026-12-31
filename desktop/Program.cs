using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.IO;

namespace RainyRecoverLab;

static class Program
{
    [STAThread]
    static int Main(string[] args)
    {
        if (args is ["--thumbnail-stream", string length, string format])
        {
            // No shell, codecs chosen explicitly. Only emit a bounded pixel buffer.
            try
            {
                if (!int.TryParse(length, out int n) || n is <= 0 or > 4194304) return 1;
                byte[] data = new byte[n];
                using (var input = Console.OpenStandardInput()) input.ReadExactly(data);
                using var stream = new MemoryStream(data, false);
                const BitmapCreateOptions options = BitmapCreateOptions.IgnoreColorProfile;
                BitmapDecoder decoder = format switch
                {
                    "JPEG" => new JpegBitmapDecoder(stream, options, BitmapCacheOption.None),
                    "PNG" => new PngBitmapDecoder(stream, options, BitmapCacheOption.None),
                    "GIF" => new GifBitmapDecoder(stream, options, BitmapCacheOption.None),
                    "BMP" => new BmpBitmapDecoder(stream, options, BitmapCacheOption.None),
                    _ => throw new InvalidDataException()
                };
                var frame = decoder.Frames[0];
                int w = frame.PixelWidth, h = frame.PixelHeight;
                if (w <= 0 || h <= 0 || (long)w * h > 24000000 || Math.Max(w, h) > 16000) return 1;
                double scale = Math.Min(1, 480.0 / Math.Max(w, h));
                var scaled = new TransformedBitmap(frame, new ScaleTransform(scale, scale));
                var pixels = new FormatConvertedBitmap(scaled, PixelFormats.Bgra32, null, 0);
                int width = pixels.PixelWidth, height = pixels.PixelHeight;
                if (width is < 1 or > 481 || height is < 1 or > 481) return 1;
                var bytes = new byte[width * height * 4];
                pixels.CopyPixels(bytes, width * 4, 0);
                using var writer = new BinaryWriter(Console.OpenStandardOutput());
                writer.Write(width); writer.Write(height); writer.Write(w); writer.Write(h); writer.Write(bytes);
                return 0;
            }
            catch { return 1; }
        }
        bool smoke = EngineHost.HasSmoke(args);
        try
        {
            int prep = EngineHost.Prepare(args, out var error);
            if (prep != 0)
            {
                if (!smoke) MessageBox.Show(error, "Rainy Recover Lab");
                EngineHost.Cleanup();
                return prep;
            }
            var app = new Application();
            app.Exit += (_, _) => EngineHost.Cleanup();
            var window = new Studio(smoke);
            if (smoke) window.Loaded += async (_, _) =>
            {
                try { await window.Smoke(); app.Shutdown(0); }
                catch (Exception e) { Console.Error.WriteLine(e); app.Shutdown(1); }
            };
            int rc = app.Run(window);
            EngineHost.Cleanup();
            return rc;
        }
        catch (Exception e)
        {
            Console.Error.WriteLine(e);
            if (!smoke) MessageBox.Show(e.Message, "Rainy Recover Lab");
            EngineHost.Cleanup();
            return 1;
        }
    }
}

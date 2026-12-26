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
        if (args is ["--thumbnail",string path,string pos,string format])
        {
            // No shell, codecs chosen explicitly. Only emit a bounded pixel buffer.
            try {
                if (format is not ("JPEG" or "PNG")) return 1;
                using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
                file.Position = long.Parse(pos);
                int n = (int)Math.Min(file.Length-file.Position,16L<<20);
                if (n<=0) return 1;
                byte[] data = new byte[n];
                file.ReadExactly(data);
                using var stream = new MemoryStream(data,false);
                BitmapDecoder decoder = format=="JPEG"
                    ? new JpegBitmapDecoder(stream,BitmapCreateOptions.IgnoreColorProfile,BitmapCacheOption.None)
                    : new PngBitmapDecoder(stream,BitmapCreateOptions.IgnoreColorProfile,BitmapCacheOption.None);
                var frame = decoder.Frames[0];
                int w=frame.PixelWidth,h=frame.PixelHeight;
                if(w<=0 || h<=0 || (long)w*h>24000000 || Math.Max(w,h)>16000) return 1;
                double scale=Math.Min(1,480.0/Math.Max(w,h));
                var scaled=new TransformedBitmap(frame,new ScaleTransform(scale,scale));
                var pixels=new FormatConvertedBitmap(scaled,PixelFormats.Bgra32,null,0);
                int width=pixels.PixelWidth,height=pixels.PixelHeight;
                if(width is <1 or >481 || height is <1 or >481) return 1;
                var bytes=new byte[width*height*4];
                pixels.CopyPixels(bytes,width*4,0);
                using var writer=new BinaryWriter(Console.OpenStandardOutput());
                writer.Write(width); writer.Write(height); writer.Write(w); writer.Write(h); writer.Write(bytes);
                return 0;
            } catch { return 1; }
        }
        bool smoke=args is ["--smoke"];
        try {
            using var engine=File.Open(Path.Combine(AppContext.BaseDirectory,"rainy-recover.exe"),
                FileMode.Open,FileAccess.Read,FileShare.Read);
            var digest=System.Reflection.CustomAttributeExtensions
                .GetCustomAttributes<System.Reflection.AssemblyMetadataAttribute>(typeof(Program).Assembly)
                .SingleOrDefault(a=>a.Key=="EngineSha256")?.Value;
            var actual=Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(engine));
#if DEBUG
            digest=string.IsNullOrEmpty(digest) ? actual : digest;
#endif
            if(!actual.Equals(digest,StringComparison.OrdinalIgnoreCase)) {
                if(!smoke) MessageBox.Show("Хөдөлгүүр таарахгүй байна — RainyRecoverLab.exe болон rainy-recover.exe файлыг нэг багцаас дахин задална уу.","Rainy Recover Lab");
                return 23;
            }
            var app = new Application();
            var window = new Studio();
            if(smoke) window.Loaded+=async (_,_)=>{
                try { await window.Smoke(); app.Shutdown(0); }
                catch(Exception e) {Console.Error.WriteLine(e);app.Shutdown(1);}
            };
            return app.Run(window);
        } catch(Exception e) {
            Console.Error.WriteLine(e);
            if(!smoke) MessageBox.Show(e.Message,"Rainy Recover Lab");
            return 1;
        }
    }
}
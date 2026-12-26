using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.IO;
using System.Windows.Threading;
namespace RainyRecoverLab;
public partial class Studio
{
    async Task LayoutCheck()
    {
        // Only artificial device descriptions, names and paths are rendered here.
        async Task Draw(string label)
        {
            await System.Windows.Threading.Dispatcher.Yield(DispatcherPriority.ApplicationIdle);
            var root = (FrameworkElement)Content;
            root.UpdateLayout();
            var bitmap = new RenderTargetBitmap((int)root.ActualWidth,(int)root.ActualHeight,96,96,PixelFormats.Pbgra32);
            bitmap.Render(root);
            var encoder = new JpegBitmapEncoder { QualityLevel = 80 };
            encoder.Frames.Add(BitmapFrame.Create(bitmap));
            using var stream = new MemoryStream();
            encoder.Save(stream);
            var bytes = Convert.ToBase64String(stream.ToArray());
            for(int i=0; i<bytes.Length; i+=3000)
                Console.Error.WriteLine($"UI-{label}-{i:D6}:" + bytes.Substring(i,Math.Min(3000,bytes.Length-i)));
        }
        AdminNotice.Visibility = DiskEmpty.Visibility = VolumeEmpty.Visibility = SourceBar.Visibility = Visibility.Collapsed;
        var index=0;
        foreach(var v in new[]{("C:","Windows","NVMe","NTFS",465,153),("D:","Архив","HDD","NTFS",931,325),("E:","Камер","USB","exFAT",64,18)})
        {
            var volume = new LogicalDrive { Letter=v.Item1, Root="", DevicePath="", Label=v.Item2, FileSystem=v.Item4,
                DriveType=v.Item3, TotalBytes=v.Item5*1073741824L,FreeBytes=v.Item6*1073741824L, Ready=true, MediaKind=v.Item3 };
            volumes.Add(volume);
            VolumeList.Children.Add(VolumeCard(volume));
            var disk = new DiskInfo { Number=index,Model=new[]{"Samsung SSD 980 PRO","WDC WD10EZEX","SanDisk Ultra"}[index],DevicePath="",
                SizeBytes=volume.TotalBytes,SectorBytes=512,BusType=v.Item3=="HDD"?"SATA":v.Item3, Removable=index==2,ReadOnly=false,
                Offline=false, DriveLetters=v.Item1, HealthStatus=index==2?"unknown":"healthy" };
            DiskList.Children.Add(DiskCard(disk));
            index++;
        }
        ResizeVolumes();
        VolumeCount.Text="(3)";
        Status.Text="3 логик диск, 3 физик диск олдлоо.";
        ShowPage(0);
        await Draw("home");
        ShowPage(1);
        ClearResults();
        for(int i=0;i<36;i++) {
            var name=new[]{"Алтайн нуруу.jpg","Төлөвлөгөө.docx","Тал нутаг.png","Цэнхэр нуур.jpg","Цомог.zip","Бичлэг.mp4","Аялал.mp3"}[i%7];
            var h=new Hit { Name=name, Folder=i%3==0 ? "Pictures / Altai" : "Documents / Архив", Kind=Path.GetExtension(name)[1..].ToUpperInvariant(),
                Record=i+1, Deleted=true, State="Устгасан", FsKind="NTFS", SizeBytes=3850000+i*12345, Size=FormatBytes(3850000+i*12345) };
            Add(h);
        }
        items[0].Chosen=true;
        Table.SelectedItem=items[0];
        ResultSource.Text="D: — Архив  ·  NTFS";
        Status.Text="Хурдан хайлт дууслаа   ·   36 файл";
        await Draw("results");
        Theme(true);
        ShowTiles(true);
        ShowFolders(true);
        ResultSource.Text="D: — Архив  ·  NTFS";
        Width=970; Height=660;
        await Draw("night");
    }
}

using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Microsoft.Win32;

namespace RainyRecoverLab;

public sealed class Hit : INotifyPropertyChanged
{
    public required string Kind {get;init;}
    public required string Name {get;init;}
    public string Folder {get;init;}="Зам тодорхойгүй";
    public long Entry {get;init;}=-1;
    public long Offset {get;init;}=-1;
    public string Size {get;set;}="—";
    public string State {get;set;}="Илэрсэн";
    public bool CanSave => Offset>=0;
    bool chosen;
    public bool Chosen {
        get=>chosen;
        set { if(chosen==value || !CanSave)return; chosen=value; Notify(); }
    }
    public event PropertyChangedEventHandler? PropertyChanged;
    public void Notify()=>PropertyChanged?.Invoke(this,new PropertyChangedEventArgs(null));
}

public partial class Studio : Window
{
    readonly ObservableCollection<Hit> items=new();
    readonly HashSet<long> offsets=new();
    readonly List<Button> nav=new();
    readonly ICollectionView view;
    readonly UIElement[] pages;
    FileStream? guard;
    CancellationTokenSource? job,preview;
    bool dark,folders,grouping,closing,selecting;
    int sector=512,bad,saved,selected,page;
    bool capped;
    const int MaxRows=4096;
    string? operation;
    static string Bytes(long n)=>n>=1048576?$"{n/1048576.0:N2} MiB":$"{n:N0} B";
    static string[] kinds={"JPEG","PNG","ZIP","WAV","WEBP","AVI","PDF","SQLITE","GIF87a","GIF89a","BMP","TIFF-LE","TIFF-BE","MP3","FLAC","MP4-ISOM","MP4-MP42","MP4-MP41","MOV","M4A","M4V","DOCX","XLSX","PPTX"};
    static string[] titles={"Нүүр хуудас","Олдсон файлууд","Хэрэгслүүд","Тохиргоо","Тусламж"};
    public Studio()
    {
        InitializeComponent();
        var drawing=new DrawingGroup();
        using(var dc=drawing.Open()){
            dc.DrawRoundedRectangle(new SolidColorBrush(Color.FromRgb(23,85,219)),null,new Rect(0,0,44,44),12,12);
            dc.DrawGeometry(null,new Pen(Brushes.White,3.5),System.Windows.Media.Geometry.Parse("M10,20 A13,13 0 1 1 14,32 M10,11 L10,21 L20,21"));
            dc.DrawEllipse(Brushes.Orange,null,new Point(23,22),3.6,3.6);
        }
        Icon=new DrawingImage(drawing);
        pages=new UIElement[]{Home,Explorer,Tools,Settings,Settings};
        view=CollectionViewSource.GetDefaultView(items);
        Table.ItemsSource=view;
        view.Filter=Match;
        string[] glyphs={"\uE80F","\uE8B7","\uE90F","\uE713","\uE897"};
        for(int i=0;i<titles.Length;i++){
            int index=i;
            var line=new StackPanel{Orientation=Orientation.Horizontal};
            line.Children.Add(new TextBlock{Text=glyphs[i],FontFamily=new FontFamily("Segoe MDL2 Assets"),Margin=new Thickness(0,2,12,0)});
            line.Children.Add(new TextBlock{Text=titles[i]});
            var b=new Button{Content=line,HorizontalContentAlignment=HorizontalAlignment.Left};
            b.Click+=(_,_)=>ShowPage(index);
            nav.Add(b);Menu.Children.Add(b);
        }
        for(int i=0;i<14;i++){
            var ring=new System.Windows.Shapes.Ellipse{Width=60+i*20,Height=40+i*14,Stroke=Brushes.LightBlue,Opacity=.35};
            Canvas.SetLeft(ring,98-i*10);Canvas.SetTop(ring,40-i*7);Rings.Children.Add(ring);
        }
        Light.Click+=(_,_)=>Theme(false);Dark.Click+=(_,_)=>Theme(true);
        SetTheme.Click+=(_,_)=>Theme(!dark);
        Sector.Click+=(_,_)=>ToggleSector();SetSector.Click+=(_,_)=>ToggleSector();
        Refresh.Click+=(_,_)=>Drives();
        Drive.SelectionChanged+=(_,_)=>Update();
        Open.Click+=(_,_)=>{var d=new OpenFileDialog{Filter="Дискний дүрс|*.img;*.raw;*.dd;*.bin|Бүх файл|*.*"};
            if(d.ShowDialog()==true)try{SelectImage(d.FileName);}catch(Exception e){Status.Text=e.Message;}};
        ResumeBatch.Click+=async (_,_)=>{
            if(guard==null || job!=null)return;
            var dlg=new OpenFileDialog{Filter="Хадгалсан ажиллагаа|*.rrsession"};
            if(dlg.ShowDialog()!=true)return;
            try {
                using var f=File.OpenRead(dlg.FileName);
                if(f.Length is <1 or >131072 || !Path.IsPathFullyQualified(dlg.FileName) || dlg.FileName[1]!=':')
                    throw new InvalidDataException("Хадгалсан ажиллагааны файл буруу байна.");
                var data=new byte[(int)f.Length];f.ReadExactly(data);
                var session=Encoding.UTF8.GetString(data);
                if(!(session.StartsWith("RAINY1 ") || session.StartsWith("RAINY2 ")) || !session.EndsWith('\n'))throw new InvalidDataException("Ажиллагааны файл дутуу байна.");
                var dest=dlg.FileName[..2];
                if(MessageBox.Show($"{guard.Name}\n{dest} дискэнд сэргээх үү? Өмнөх файлуудыг байт бүрээр тулгаж шалгана. Зөвхөн өөрийн үүсгэсэн ажиллагааг нээнэ үү.",
                   Title,MessageBoxButton.YesNo,MessageBoxImage.Question)!=MessageBoxResult.Yes)return;
                saved=0;ShowPage(2);
                await Run(["--export-batch",dest,guard.Name],session.TrimEnd('\r','\n'));
            } catch(Exception ex){Status.Text=ex.Message;}
        };
        Scan.Click+=async (_,_)=>await StartScan("--scan-resilient");
        Nt.Click+=async (_,_)=>await StartScan("--deleted");
        Fat.Click+=async (_,_)=>await StartScan("--fat32-deleted");
        Probe.Click+=async (_,_)=>{
            if(!ushort.TryParse(Disk.Text,out var number)){Status.Text="Дискний дугаарыг шалгана уу.";return;}
            ShowPage(2);await Run(["--disk-info",number.ToString()]);
        };
        Geometry.Click+=async (_,_)=>{if(guard!=null){ShowPage(2);await Run(["--geometry",guard.Name]);}};
        Diagnose.Click+=async (_,_)=>await Inspect(false);
        Repair.Click+=async (_,_)=>await Inspect(true);
        Copy.Click+=(_,_)=>{try{Clipboard.SetText(Log.Text);}catch(Exception e){Status.Text=e.Message;}};
        Stop.Click+=(_,_)=>job?.Cancel();
        Types.Click+=(_,_)=>Group(false);Folders.Click+=(_,_)=>Group(true);
        Groups.SelectionChanged+=(_,_)=>{if(!grouping)view.Refresh();};
        Search.TextChanged+=(_,_)=>view.Refresh();
        Reset.Click+=(_,_)=>{Search.Clear();Groups.SelectedIndex=0;};
        All.Click+=(_,_)=>{
            var rows=view.Cast<Hit>().Where(h=>h.CanSave).ToList();
            bool value=rows.Any(h=>!h.Chosen);
            selecting=true;foreach(var h in rows)h.Chosen=value;selecting=false;Update();
        };
        Table.SelectionChanged+=async (_,_)=>await Describe();
        ChainCheck.Click+=async (_,_)=>await RecoverChain(false);
        ChainSave.Click+=async (_,_)=>await RecoverChain(true);
        Verify.Click+=async (_,_)=>{
            if(guard==null || Table.SelectedItem is not Hit h || !h.CanSave)return;
            int rc=await Run(["--verify",h.Kind,h.Offset.ToString(),guard.Name],null,h);
            if(rc!=0){h.State="Батлаагүй";h.Notify();}
        };
        Export.Click+=async (_,_)=>{
            if(guard==null || Drive.SelectedItem is not string dest || selected==0)return;
            var requested=Selection();
            if(MessageBox.Show($"Нийт {selected} файлыг {dest} дискэнд хадгалах уу?\nШүүлтээр далдлагдсан сонголт мөн багтана.",
                Title,MessageBoxButton.YesNo,MessageBoxImage.Question)!=MessageBoxResult.Yes)return;
            saved=0;await Run(["--export-batch",dest,guard.Name],requested);
        };
        Closing+=(_,e)=>{if(job!=null){closing=true;job.Cancel();e.Cancel=true;}else{preview?.Cancel();guard?.Dispose();}};
        Drives();Theme(false);Group(false);ShowPage(0);Update();
    }

    void Drives(){ Drive.ItemsSource=Directory.GetLogicalDrives().Select(d=>d[..2]).ToArray();Drive.SelectedIndex=-1; }
    void ToggleSector(){sector=sector==512?4096:512;Sector.Content=$"Сектор  {sector} B";ShowPage(page);}
    void Theme(bool night){
        dark=night;
        var keys=new[]{"Canvas","Surface","Ink","Muted","Accent","Soft","Edge"};
        var colors=dark?new[]{"#0A101C","#131E30","#EFF5FF","#A7B8D1","#89B9FF","#203B65","#293952"}
            :new[]{"#F2F5FA","#FFFFFF","#102039","#52647C","#144DD4","#E5EFFF","#DCE4EF"};
        for(int i=0;i<keys.Length;i++) Resources[keys[i]]=new SolidColorBrush((Color)ColorConverter.ConvertFromString(colors[i]));
        Mark(Light,!dark);Mark(Dark,dark);ShowPage(page);
    }
    static void Mark(Button b,bool on){
        b.SetResourceReference(BackgroundProperty,on?"Soft":"Surface");
        b.SetResourceReference(ForegroundProperty,on?"Accent":"Muted");
    }
    void ShowPage(int index){
        page=index;TitleText.Text=titles[index];
        foreach(var el in pages)el.Visibility=Visibility.Collapsed;
        pages[index].Visibility=Visibility.Visible;
        for(int i=0;i<nav.Count;i++)Mark(nav[i],i==index);
        Guide.Text=index==4?
            "1. Дүрс файл нээж хайлтын горим сонгоно.\n\n2. Гүн хайлт JPEG, PNG, ZIP, WAV, WEBP, AVI, PDF, MP4, SQLite, Office, GIF, BMP, TIFF, MP3, FLAC илрүүлнэ. Бүртгэлийн хайлт файлын нэр, хавтсыг харуулна. Бүртгэлийн дугаарыг файлын байт хаяг гэж ашиглахгүй.\n\n3. Файлуудаа чагталж тусдаа диск сонгоно. Хадгалах хязгаар нэг файлд 4 GiB. Тасарсан файл .partial өргөтгөлтэй үлдэж болно.\n\n4. Хэрэгслүүд цэснээс ажиллагааны бүртгэлийг үзнэ. Физик дискний шууд уншилт, RAID, NAND одоогоор идэвхгүй.":
            $"Харагдац     {(dark?"Бараан":"Цайвар")}\n\nСекторын хэмжээ     {sector} байт\n\nЭх файл     Зөвхөн унших\n\nЗураг үзэх хязгаар     16 MiB, 24 мегапиксел\n\nСонголтууд зөвхөн энэ удаагийн ажиллагаанд хадгалагдана.";
    }
    async Task RecoverChain(bool save){
        if(guard==null || job!=null || Table.SelectedItem is not Hit {Entry:>=0} item)return;
        var dest="CHECK";
        if(save){
            if(Drive.SelectedItem is not string drive)return;
            dest=drive;
            if(MessageBox.Show($"{item.Name}\n{dest} дискэнд нэгтгэж хадгалах уу? Хуучин холбоос өөр файлын өгөгдлийг зааж болзошгүй.",
                Title,MessageBoxButton.YesNo,MessageBoxImage.Warning)!=MessageBoxResult.Yes)return;
        }
        int rc=await Run(["--fat-chain",item.Entry.ToString(),dest,guard.Name]);
        if(rc==0){
            item.State=save?"Хадгалсан":"Холбоос олдсон";
            item.Notify();
            Status.Text=save?"Нэгтгэсэн файлыг хадгаллаа. Агуулгыг шалгана уу.":"Холбоос болон файлын урт таарлаа. Агуулга баталгаажаагүй.";
        }else Status.Text="Нэгтгэж чадсангүй. Хэрэгслүүд цэснээс бүртгэлийг шалгана уу.";
    }
    void Update(){
        bool idle=job==null;
        Stop.IsEnabled=!idle;
        Open.IsEnabled=Sector.IsEnabled=SetSector.IsEnabled=Probe.IsEnabled=Diagnose.IsEnabled=Repair.IsEnabled=idle;
        ResumeBatch.IsEnabled=Nt.IsEnabled=Fat.IsEnabled=Scan.IsEnabled=Geometry.IsEnabled=idle && guard!=null;
        bool chain=Table.SelectedItem is Hit {Entry:>=0};
        ChainSave.Visibility=ChainCheck.Visibility=chain?Visibility.Visible:Visibility.Collapsed;
        ChainCheck.IsEnabled=idle && chain;
        ChainSave.IsEnabled=idle && chain && Drive.SelectedIndex>=0;
        Verify.IsEnabled=idle && Table.SelectedItem is Hit { CanSave:true };
        Export.IsEnabled=idle && selected>0 && Drive.SelectedIndex>=0;
        Table.IsEnabled=All.IsEnabled=idle;
        Count.Text=$"{selected} / {items.Count} сонгосон";
    }
    string Selection()=>string.Join("\n",items.Where(h=>h.Chosen).Select(h=>h.Kind+" "+h.Offset));
    void Group(bool byFolder){
        folders=byFolder;grouping=true;
        Mark(Folders,folders);Mark(Types,!folders);
        Groups.ItemsSource=new[]{"Бүгд"}.Concat(items.Select(h=>folders?h.Folder:h.Kind).Distinct().OrderBy(s=>s)).ToList();
        Groups.SelectedIndex=0;grouping=false;view.Refresh();
    }
    bool Match(object obj){
        var h=(Hit)obj;
        if(Groups.SelectedIndex>0 && (folders?h.Folder:h.Kind)!=(string)Groups.SelectedItem)return false;
        return (h.Name+" "+h.Folder+" "+h.Kind+" "+h.Offset).Contains(Search.Text.Trim(),StringComparison.OrdinalIgnoreCase);
    }
    void Clear(){
        preview?.Cancel();Photo.Source=null;Hex.Text=Detail.Text="";
        items.Clear();offsets.Clear();selected=0;bad=0;capped=false;Search.Clear();Group(false);Progress.Value=0;
    }
    void SelectImage(string path){
        if(!File.Exists(path) || path.StartsWith(@"\\.\") || path.StartsWith(@"\\?\"))throw new IOException("Энгийн дүрс файл сонгоно уу.");
        var next=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read);
        guard?.Dispose(); guard=next;Clear();Log.Clear();
        SourceName.Text=guard.Name+"    ·    "+Bytes(guard.Length);
        Status.Text="Зөвхөн унших горимоор нээлээ";Update();
    }
    async Task StartScan(string cmd){
        if(guard==null || job!=null)return;
        Clear();ShowPage(1);
        await Run(cmd=="--scan-resilient"?new[]{cmd,sector.ToString(),guard.Name}:new[]{cmd,guard.Name});
        Group(cmd!="--scan-resilient");Update();
    }
    async Task Inspect(bool repair){
        var dlg=new OpenFileDialog{Filter=repair?"Засварлах файл|*.jpeg;*.jpg;*.png;*.zip;*.docx;*.xlsx;*.pptx;*.pdf;*.sqlite;*.db;*.mp4;*.mov":"Баримт, зураг, видео|*.pdf;*.png;*.sqlite;*.db;*.mp4;*.mov;*.zip;*.docx;*.xlsx;*.pptx"};
        if(dlg.ShowDialog()!=true)return;
        var kind=Path.GetExtension(dlg.FileName).ToLowerInvariant() switch {
            ".jpg" or ".jpeg"=>"jpeg",".png"=>"png",".pdf"=>"pdf",".sqlite" or ".db"=>"sqlite",
            ".mov" or ".mp4"=>"video",".docx" or ".xlsx" or ".pptx" or ".zip"=>"zip",_=>""};
        if(kind.Length!=0)await Run([repair?"--repair-preview":"--diagnose",kind,dlg.FileName]);
    }
    async Task Describe(){
        preview?.Cancel();Photo.Source=null;Hex.Text="";Detail.Text="";Update();
        if(Table.SelectedItem is not Hit h || guard==null)return;
        Detail.Text=h.Name+"\n"+h.Kind+"   ·   "+h.Size+"\n\n"+h.Folder;
        if(h.Entry>=0){Detail.Text+="\n\nFAT32 · Хоёр буюу түүнээс олон кластертай файлын холбоосыг шалгана. Доороос өөр диск сонгоно уу.";return;}
        if(!h.CanSave){Detail.Text+="\n\nФайлын бүртгэл. Өгөгдлийн байрлал батлагдаагүй.";return;}
        Detail.Text+=$"\n\nБайт хаяг   {h.Offset:N0}";
        var token=new CancellationTokenSource(TimeSpan.FromSeconds(6));
        preview=token;
        try {
            var data=new byte[64];
            int n=await RandomAccess.ReadAsync(guard.SafeFileHandle,data,h.Offset,token.Token);
            if(token.IsCancellationRequested)return;
            Hex.Text=string.Join("\n",data.Take(n).Chunk(8).Select(a=>BitConverter.ToString(a).Replace('-',' ')));
            if(h.Kind is not ("JPEG" or "PNG"))return;
            await Task.Delay(180,token.Token);
            using var p=new Process{StartInfo=new ProcessStartInfo(Environment.ProcessPath!){
                UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true}};
            foreach(var a in new[]{"--thumbnail",guard.Name,h.Offset.ToString(),h.Kind})p.StartInfo.ArgumentList.Add(a);
            p.Start();
            using var callback=token.Token.Register(()=>Terminate(p));
            using var result=new MemoryStream();
            await p.StandardOutput.BaseStream.CopyToAsync(result,token.Token);
            await p.WaitForExitAsync(token.Token);
            if(token.IsCancellationRequested)return;
            if(p.ExitCode!=0){Detail.Text+="\nЗургийг нээж чадсангүй.";return;}
            result.Position=0;
            using var reader=new BinaryReader(result);
            int w=reader.ReadInt32(),height=reader.ReadInt32(),ow=reader.ReadInt32(),oh=reader.ReadInt32();
            if(w is <1 or >481 || height is <1 or >481 || result.Length!=16+w*height*4)return;
            Photo.Source=BitmapSource.Create(w,height,96,96,PixelFormats.Bgra32,null,reader.ReadBytes(w*height*4),w*4);
            Detail.Text+=$"\n{ow} × {oh} px";
        } catch(Exception){if(!token.IsCancellationRequested)Detail.Text+="\nУрьдчилан харах боломжгүй.";}
        finally{if(preview==token)preview=null;token.Dispose();}
    }
    void Append(string line){
        if(Log.Text.Length>60000)Log.Clear();
        Log.AppendText(line+Environment.NewLine);Log.ScrollToEnd();
    }
    void Add(Hit h){
        if(items.Count>=MaxRows){capped=true;return;}
        bool was=false;
        h.PropertyChanged+=(_,_)=>{
            if(was!=h.Chosen)selected+=h.Chosen?1:-1;
            was=h.Chosen;
            if(!selecting)Update();
        };
        items.Add(h);
    }
    void Receive(string line,Hit? check){
        var f=line.Split('\t');
        if(operation=="--deleted" && f.Length==5 && f[0] is "exFAT" or "NTFS"){
            Add(new Hit{Name=f[3],Folder=f[2]=="?"?"Зам тодорхойгүй":f[2],Kind=f[1],State=f[0]});return;
        }
        if(operation=="--fat32-deleted" && f.Length==6 && f[0]!="extension"){
            Add(new Hit{Name=f[2],Folder=f[1],Kind=f[0],Size=long.TryParse(f[3],out var len)?Bytes(len):"—",State="FAT32",Entry=(f[0].ToUpperInvariant() is "JPG" or "JPE" or "PNG" or "ZIP" or "WAV" or "AVI") && long.TryParse(f[4],out var entry)?entry:-1});return;
        }
        switch(f[0]){
            case "found" when f.Length==3:
                if(items.Count>=MaxRows){capped=true;return;}
                if(kinds.Contains(f[2]) && long.TryParse(f[1],out var at) && offsets.Add(at))
                    Add(new Hit{Offset=at,Kind=f[2],Name=$"0x{at:X8}"});
                return;
            case "bad":bad++;break;
            case "progress":
                if(f.Length==3 && double.TryParse(f[1],out var pos) && double.TryParse(f[2],out var total) && total>0)
                    Progress.Value=1000*pos/total;
                Status.Text=$"Хайж байна   {Progress.Value/10:F1}%   /   {items.Count} файл   /   Уншаагүй {bad}";Update();return;
            case "exported-candidate" when operation=="--export-batch" && f.Length==4:
                saved++;
                var stem=Path.GetFileNameWithoutExtension(f[1]);
                if(stem.StartsWith("Rainy-",StringComparison.Ordinal) &&
                   long.TryParse(stem.AsSpan(6),System.Globalization.NumberStyles.HexNumber,
                       System.Globalization.CultureInfo.InvariantCulture,out var written) &&
                   items.FirstOrDefault(h=>h.Offset==written && h.Chosen) is Hit done){
                    done.State="Хадгалсан";
                    if(long.TryParse(f[2],out var bytes))done.Size=Bytes(bytes);
                    done.Chosen=false;
                }
                break;
            case "failed" when operation=="--export-batch" && f.Length==4:
                if(long.TryParse(f[1],out var failedAt) &&
                   items.FirstOrDefault(h=>h.Offset==failedAt && h.Kind==f[2]) is Hit failed){
                    failed.State=f[3] switch {
                        "AlreadyExists"=>"Файл байна",
                        "PermissionDenied"=>"Хориглосон",
                        "InvalidData"=>"Бүтэц дутуу",
                        _=>"Хадгалаагүй"
                    };
                    failed.Notify();
                }
                break;
            case "readable" when check!=null && f.Length==4 && long.TryParse(f[3],out var size):
                check.Size=Bytes(size);check.State="Шалгасан";check.Notify();
                if(Table.SelectedItem==check)Detail.Text=check.Name+"\n"+check.Kind+"   ·   "+check.Size+"\n\n"+check.Folder;
                break;
            case "disk" when f.Length==6:
                line=$"Диск №{f[1]}   /   {f[2]} B   /   Сектор {f[3]} B   /   Офлайн {f[4]}   /   Зөвхөн унших {f[5]}";break;
        }
        Append(line);
    }
    static void Terminate(Process p){try{if(!p.HasExited)p.Kill();}catch(Exception){}}
    async Task<int> Run(string[] args,string? input=null,Hit? check=null){
        if(job!=null)return -1;
        using var cancel=new CancellationTokenSource();
        job=cancel;operation=args[0];Update();Status.Text="Ажиллаж байна…";Append("› "+args[0]);
        using var p=new Process{StartInfo=new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory,"rainy-recover.exe")){
            CreateNoWindow=true,UseShellExecute=false,RedirectStandardOutput=true,RedirectStandardError=true,
            RedirectStandardInput=input!=null,StandardOutputEncoding=Encoding.UTF8,StandardErrorEncoding=Encoding.UTF8
        }};
        foreach(var arg in args)p.StartInfo.ArgumentList.Add(arg);
        try {
            p.Start();
            using var binding=cancel.Token.Register(()=>Terminate(p));
            async Task Drain(StreamReader reader,bool errors){
                var rows=new List<string>(128);
                async Task Flush(){
                    if(rows.Count==0)return;
                    await Dispatcher.InvokeAsync(()=>{foreach(var row in rows)Receive(row,check);});
                    rows.Clear();
                }
                while(await reader.ReadLineAsync().ConfigureAwait(false) is string row){
                    if(row.StartsWith("found\t",StringComparison.Ordinal) && !kinds.Contains(row[(row.LastIndexOf('\t')+1)..]))continue;
                    rows.Add(row);
                    if(errors || rows.Count>=128 || input!=null)await Flush();
                }
                await Flush();
            }
            var output=Task.Run(()=>Drain(p.StandardOutput,false));
            var errors=Task.Run(()=>Drain(p.StandardError,true));
            if(input!=null){
                try{await p.StandardInput.WriteLineAsync(input);p.StandardInput.Close();}
                catch(IOException){Terminate(p);}
            }
            await Task.WhenAll(output,errors,p.WaitForExitAsync());
            if(cancel.IsCancellationRequested)Status.Text="Зогсоосон · үр дүн дутуу";
            else if(p.ExitCode!=0)Status.Text=$"Алдаа гарлаа. Хэрэгслүүд цэснээс бүртгэлийг шалгана уу. "+(input!=null?$"Хадгалсан {saved}":"");
            else if(input!=null)Status.Text=$"Хадгалсан {saved} файл";
            else if(args[0] is "--scan-resilient" or "--deleted" or "--fat32-deleted"){
                Progress.Value=1000;
                Status.Text=$"{(bad==0?"Хайлт дууслаа":"Хэсэгчлэн дууслаа")}   ·   {items.Count} илэрц   ·   Уншаагүй {bad}"+(capped?"   ·   Эхний 4096 илэрц":"");
            } else Status.Text=check!=null?"Байршил, уртыг шалгалаа. Агуулга бүрэн эсэхийг батлаагүй.":"Шалгалт дууслаа";
            return p.ExitCode;
        } catch(Exception e){Terminate(p);Append(e.Message);Status.Text="Ажиллагаа дууссангүй";return -1;}
        finally{job=null;Update();if(closing)_=Dispatcher.InvokeAsync(Close);}
    }

    internal async Task Smoke(){
        var path=Path.Combine(Path.GetTempPath(),Guid.NewGuid()+".img");
        try{
            byte[] jpeg=[1,255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,217];
            File.WriteAllBytes(path,jpeg.Concat(jpeg).ToArray());
            SelectImage(path);await StartScan("--scan-resilient");
            if(items.Count!=2 || Progress.Value!=1000)throw new Exception("scan "+Log.Text);
            Search.Text="0x00000001";
            if(view.Cast<Hit>().Count()!=1)throw new Exception("filter");
            Search.Clear();Group(true);Group(false);Theme(true);
            if(!dark)throw new Exception("theme");
            if(await Run(["--verify","JPEG","1",path],null,items[0])!=0 || items[0].Size!="28 B")throw new Exception("verify "+Log.Text);
            items[0].Chosen=items[1].Chosen=true;
            Drive.SelectedItem=path[..2];Update();
            if(!Export.IsEnabled || Selection()!="JPEG 1\nJPEG 30")throw new Exception("selection");
            if(await Run(["--export-batch",path[..2],path],Selection())==0 || !Log.Text.Contains("PermissionDenied"))
                throw new Exception("same volume "+Log.Text);
            if(items[0].State!="Хориглосон" || selected!=2)throw new Exception("failure receipt");
            operation="--export-batch";
            Receive("exported-candidate\tD:\\Rainy-000000000000001E.jpeg\t28\tdisk=2",null);
            if(saved!=1 || selected!=1 || items[1].State!="Хадгалсан" || Selection()!="JPEG 1")
                throw new Exception("retry selection");
            guard?.Dispose();guard=null;
            var png = new PngBitmapEncoder();
            png.Frames.Add(BitmapFrame.Create(BitmapSource.Create(2,2,96,96,PixelFormats.Bgra32,
                null,Enumerable.Repeat((byte)255,16).ToArray(),8)));
            using(var stream=File.Create(path))png.Save(stream);
            SelectImage(path);
            await StartScan("--scan-resilient");
            Table.SelectedItem=items.First(h=>h.Kind=="PNG");
            await Describe();
            if(Photo.Source==null)throw new Exception("Thumbnail failed: "+Detail.Text);
            Clear();operation="--fat32-deleted";
            Receive("JPG\t/DCIM/\t?HOTO.JPG\t600\t630784\t8",null);
            Table.SelectedItem=items.Single();Update();
            if(!ChainCheck.IsEnabled || items[0].Entry!=630784 || items[0].CanSave)throw new Exception("FAT32 UI");
            Theme(false);ShowPage(2);ShowPage(3);ShowPage(4);ShowPage(0);
            if(dark || Home.Visibility!=Visibility.Visible)throw new Exception("navigation failed");
        } finally{guard?.Dispose();guard=null;File.Delete(path);}
    }
}

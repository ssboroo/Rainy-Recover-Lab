using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Security.Principal;
using System.Text;
using System.Text.Json;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Microsoft.Win32;

namespace RainyRecoverLab;

public partial class Studio : Window
{
    readonly ObservableCollection<Hit> items = new();
    readonly ObservableCollection<LogEntry> logs = new();
    readonly ObservableCollection<BadRegion> badRegions = new();
    readonly HashSet<long> offsets = new();
    readonly Dictionary<string, int> carveNames = new();
    readonly List<Button> nav = new();
    readonly ICollectionView view;
    readonly UIElement[] pages;
    readonly List<DiskInfo> disks = new();
    readonly List<LogicalDrive> volumes = new();
    readonly bool smokeMode;
    FileStream? guard;
    SourceState? source;
    CancellationTokenSource? job, preview;
    bool dark, closing, intactOnly, deletedOnly, selecting;
    int sector = 512, bad, saved, selected, page, failed, partitionIndex = -1, threads;
    string category = "Бүгд";
    string lastExportFolder = "";
    string lastError = "";
    bool capped, progressKnown;
    long readBytes, sourceSize;
    const int MaxRows = 25000;
    string? operation;
    string destLetter = "";
    static readonly string[] titles = ["Диск сонгох", "Хайлтын үр дүн", "Дэвшилтэт хэрэгслүүд", "Тохиргоо ба Бүртгэл"];
    static readonly Geometry[] navIcons = [Icons.Disk, Icons.Search, Icons.Tools, Icons.Settings];

    public static string FormatBytes(long n) =>
        n >= 1L << 30 ? $"{n / (double)(1L << 30):N2} GiB" :
        n >= 1L << 20 ? $"{n / (double)(1L << 20):N2} MiB" :
        n >= 1024 ? $"{n / 1024.0:N1} KiB" : $"{n:N0} B";

    public Studio() : this(false) { }

    public Studio(bool smoke)
    {
        smokeMode = smoke;
        InitializeComponent();
        Icon = MakeWindowIcon();
        pages = [Home, ResultsPage, Tools, Settings];
        view = CollectionViewSource.GetDefaultView(items);
        Table.ItemsSource = view;
        LogTable.ItemsSource = logs;
        BadTable.ItemsSource = badRegions;
        view.Filter = Match;
        BuildNav();
        Wire();
        BuildCategoryChips();
        Theme(false);
        ShowPage(0);
        Update();
        if (!smokeMode)
            Loaded += async (_, _) => await RefreshSources();
        else
            Loaded += (_, _) => ShowAdminBanner();
    }

    static DrawingImage MakeWindowIcon()
    {
        var drawing = new DrawingGroup();
        using (var dc = drawing.Open())
        {
            dc.DrawGeometry(new SolidColorBrush(Color.FromRgb(0x12, 0x57, 0xDB)), null, Icons.Droplet);
            dc.DrawGeometry(null, new Pen(Brushes.White, 2.2) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round }, Icons.DropletArc);
        }
        var image = new DrawingImage(drawing);
        image.Freeze();
        return image;
    }

    void BuildNav()
    {
        for (int i = 0; i < titles.Length; i++)
        {
            int index = i;
            var line = new StackPanel { Orientation = Orientation.Horizontal };
            var icon = new System.Windows.Shapes.Path
            {
                Data = navIcons[i], Width = 18, Height = 18, Stretch = Stretch.Uniform,
                Margin = new Thickness(0, 0, 12, 0), VerticalAlignment = VerticalAlignment.Center
            };
            icon.SetResourceReference(System.Windows.Shapes.Shape.FillProperty, "Mute");
            var label = new TextBlock { Text = titles[i], VerticalAlignment = VerticalAlignment.Center, FontSize = 14 };
            line.Children.Add(icon);
            line.Children.Add(label);
            var b = new Button { Content = line, Style = (Style)FindResource("Nav"), Tag = index };
            b.Click += (_, _) => ShowPage(index);
            nav.Add(b);
            Menu.Children.Add(b);
        }
    }

    void Wire()
    {
        RefreshDisks.Click += async (_, _) => await RefreshSources();
        Elevate.Click += (_, _) => RelaunchAdministrator();
        Open.Click += (_, _) =>
        {
            var d = new OpenFileDialog { Filter = "Дискний дүрс|*.img;*.raw;*.dd|Бүх файл|*.*" };
            if (d.ShowDialog() == true) try { SelectImage(d.FileName); _ = StartFastScan(); } catch (Exception e) { Status.Text = Explain(e.Message); }
        };
        DeepScan.Click += async (_, _) => await StartDeepScan();
        Stop.Click += (_, _) => job?.Cancel();
        Search.TextChanged += (_, _) => view.Refresh();
        IntactOnly.Checked += (_, _) => { intactOnly = true; view.Refresh(); };
        IntactOnly.Unchecked += (_, _) => { intactOnly = false; view.Refresh(); };
        DeletedOnly.Checked += (_, _) => { deletedOnly = true; view.Refresh(); };
        DeletedOnly.Unchecked += (_, _) => { deletedOnly = false; view.Refresh(); };
        OpenRecovered.Click += (_, _) => OpenRecoveredFolder();
        Table.SelectionChanged += async (_, _) => await Describe();
        Table.PreviewKeyDown += TableSpace;
        Verify.Click += async (_, _) => await VerifySelected();
        Export.Click += async (_, _) => await RecoverSelected();
        All.Click += (_, _) =>
        {
            var rows = view.Cast<Hit>().Where(h => h.CanSelect).ToList();
            bool value = rows.Any(h => !h.Chosen);
            selecting = true;
            foreach (var h in rows) h.Chosen = value;
            selecting = false;
            Update();
        };
        Repair.Click += async (_, _) => await Inspect(true);
        RepairExport.Click += async (_, _) => await RepairExportFile();
        ToolVerify.Click += async (_, _) => await VerifySelected();
        Reassemble.Click += async (_, _) => await ReassembleSelected();
        ImageDisk.Click += async (_, _) => await CloneDisk();
        Ext4Scan.Click += async (_, _) => await RunManualFs("--ext4-deleted");
        ToolJournal.Click += async (_, _) => await RunJournal();
        Geometry.Click += async (_, _) => { if (source != null) { ShowPage(2); await Run(["--geometry", source.Path]); } };
        SaveScan.Click += async (_, _) => await SaveScanSession();
        LoadScan.Click += async (_, _) => await LoadScanSession();
        Copy.Click += (_, _) => { try { Clipboard.SetText(Log.Text); } catch (Exception e) { Status.Text = e.Message; } };
        LightCard.Click += (_, _) => Theme(false);
        DarkCard.Click += (_, _) => Theme(true);
        ThreadsAuto.Click += (_, _) => SetThreads(0);
        Threads1.Click += (_, _) => SetThreads(1);
        Threads2.Click += (_, _) => SetThreads(2);
        Threads4.Click += (_, _) => SetThreads(4);
        Threads8.Click += (_, _) => SetThreads(8);
        Sector512.Click += (_, _) => SetSector(512);
        Sector4096.Click += (_, _) => SetSector(4096);
        PartitionBox.SelectionChanged += (_, _) =>
        {
            partitionIndex = PartitionBox.SelectedItem is PartitionInfo p ? p.Index : -1;
        };
        SetThreads(0);
        Closing += (_, e) => { if (job != null) { closing = true; job.Cancel(); e.Cancel = true; } else { preview?.Cancel(); guard?.Dispose(); EngineHost.Cleanup(); } };
    }

    void TableSpace(object sender, KeyEventArgs e)
    {
        if (e.Key != Key.Space || Table.SelectedItem is not Hit h || !h.CanSelect) return;
        h.Chosen = !h.Chosen;
        e.Handled = true;
    }

    async Task RefreshSources()
    {
        ShowAdminBanner();
        LoadLogicalDrives();
        await RefreshDiskList();
    }

    void ShowAdminBanner()
    {
        bool admin = IsAdministrator();
        AdminNotice.Visibility = admin ? Visibility.Collapsed : Visibility.Visible;
        Elevate.Visibility = admin ? Visibility.Collapsed : Visibility.Visible;
        Elevate.IsEnabled = job == null;
    }

    void LoadLogicalDrives()
    {
        VolumeList.Children.Clear();
        volumes.Clear();
        foreach (var drive in DriveInfo.GetDrives().Where(d => d.Name.Length >= 2))
        {
            if (drive.DriveType is DriveType.CDRom or DriveType.NoRootDirectory) continue;
            var letter = drive.Name[..2];
            long total = 0, free = 0;
            string label = "", fs = "";
            bool ready = false;
            try
            {
                ready = drive.IsReady;
                if (ready)
                {
                    total = drive.TotalSize;
                    free = drive.TotalFreeSpace;
                    label = drive.VolumeLabel;
                    fs = drive.DriveFormat;
                }
            }
            catch { }
            var media = drive.DriveType == DriveType.Removable ? "USB" : "DISK";
            int? diskNo = DiskMap.NumberForLetter(letter);
            if (diskNo is int n)
            {
                var match = disks.FirstOrDefault(d => d.Number == n);
                if (match != null) media = match.MediaKind;
            }
            if (drive.DriveType == DriveType.Removable && media == "DISK") media = "USB";
            var info = new LogicalDrive
            {
                Letter = letter,
                Root = drive.Name,
                DevicePath = $@"\\.\{letter}",
                Label = string.IsNullOrWhiteSpace(label) ? (letter.StartsWith("C", StringComparison.OrdinalIgnoreCase) ? "Windows" : "Шошгогүй") : label,
                FileSystem = string.IsNullOrWhiteSpace(fs) ? "Тодорхойгүй" : fs,
                DriveType = drive.DriveType == DriveType.Removable ? "USB" : drive.DriveType.ToString(),
                TotalBytes = total,
                FreeBytes = free,
                Ready = ready,
                DiskNumber = diskNo,
                MediaKind = media
            };
            volumes.Add(info);
            VolumeList.Children.Add(VolumeCard(info));
        }
        VolumeEmpty.Visibility = volumes.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    Border VolumeCard(LogicalDrive drive)
    {
        var card = CardShell();
        var row = new DockPanel();
        row.Children.Add(MediaIcon(drive.Icon));
        var scan = new Button { Content = "Хайлт эхлүүлэх", Style = (Style)FindResource("Primary"), MinWidth = 150, IsEnabled = drive.Ready };
        DockPanel.SetDock(scan, Dock.Right);
        scan.Click += async (_, _) => { await SelectLogical(drive); if (source != null) await StartFastScan(); };
        row.Children.Add(scan);
        var text = new StackPanel();
        text.Children.Add(new TextBlock { Text = drive.Title, FontWeight = FontWeights.Bold, FontSize = 16 });
        var meta = new WrapPanel { Margin = new Thickness(0, 6, 0, 6) };
        meta.Children.Add(Pill(drive.FsBadge));
        meta.Children.Add(Pill(drive.DriveType == "USB" ? "USB" : drive.Letter.StartsWith("C") ? "Windows" : "Дотоод диск"));
        meta.Children.Add(Pill(drive.CapacityText));
        text.Children.Add(meta);
        var bar = new ProgressBar { Height = 8, Maximum = 100, Value = drive.UsedPercent, Background = (Brush)FindResource("Mist"), Foreground = (Brush)FindResource("Blue"), BorderThickness = new Thickness(0) };
        text.Children.Add(bar);
        row.Children.Add(text);
        card.Child = row;
        return card;
    }

    async Task RefreshDiskList()
    {
        DiskList.Children.Clear();
        disks.Clear();
        var (code, stdout, stderr) = await Capture(["--list-disks"]);
        Note("Физик диск жагсаалт", code == 0 ? "Дууссан" : "Алдаа", code == 0 ? "ok" : "err");
        foreach (var line in stdout.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            if (line.StartsWith("disk_number", StringComparison.Ordinal)) continue;
            var f = line.Split('\t');
            if (f.Length < 10 || !int.TryParse(f[0], out var n)) continue;
            var disk = new DiskInfo
            {
                Number = n,
                DevicePath = f[1],
                SizeBytes = long.TryParse(f[2], out var size) ? size : 0,
                SectorBytes = int.TryParse(f[3], out var sec) && sec is 512 or 4096 ? sec : 512,
                BusType = f[4],
                Removable = f[5] is "true" or "True",
                ReadOnly = f[6] is "true" or "True",
                Offline = f[7] is "true" or "True",
                Model = f[8],
                DriveLetters = f[9]
            };
            disks.Add(disk);
            DiskList.Children.Add(DiskCard(disk));
            _ = FillHealth(disk);
        }
        DiskEmpty.Visibility = disks.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        if (stderr.Contains("Administrator", StringComparison.OrdinalIgnoreCase) ||
            stderr.Contains("access_denied", StringComparison.OrdinalIgnoreCase) ||
            stderr.Contains("эрх", StringComparison.OrdinalIgnoreCase) ||
            disks.Any(d => d.Model == "access_denied") ||
            (disks.Count == 0 && code != 0) ||
            !IsAdministrator())
            ShowAdminBanner();
        if (!IsAdministrator()) ShowAdminBanner();
        LoadLogicalDrives();
        Status.Text = volumes.Count == 0 && disks.Count == 0
            ? "Диск олдсонгүй. Администратор эрхээр нээгээд шинэчилнэ үү."
            : $"{volumes.Count} логик диск, {disks.Count} физик диск олдлоо.";
        Update();
    }

    Border DiskCard(DiskInfo disk)
    {
        var card = CardShell();
        var row = new DockPanel();
        row.Children.Add(MediaIcon(disk.Icon));
        var scan = new Button { Content = "Хайлт эхлүүлэх", Style = (Style)FindResource("Primary"), MinWidth = 150 };
        DockPanel.SetDock(scan, Dock.Right);
        scan.Click += async (_, _) => { await SelectPhysical(disk); if (source?.Physical == true) await StartFastScan(); };
        row.Children.Add(scan);
        var text = new StackPanel();
        text.Children.Add(new TextBlock { Text = $"{disk.Title}   ·   {disk.Model}", FontWeight = FontWeights.SemiBold, FontSize = 15 });
        var meta = new WrapPanel { Margin = new Thickness(0, 6, 0, 0) };
        meta.Children.Add(Pill(disk.Capacity));
        meta.Children.Add(Pill(disk.Letters));
        meta.Children.Add(Pill(disk.BusType));
        meta.Children.Add(Pill(disk.MediaKind));
        meta.Children.Add(HealthPill(disk));
        text.Children.Add(meta);
        row.Children.Add(text);
        card.Child = row;
        return card;
    }

    Border CardShell() => new()
    {
        Background = (Brush)FindResource("Paper"),
        BorderBrush = (Brush)FindResource("Mist"),
        BorderThickness = new Thickness(1),
        CornerRadius = new CornerRadius(10),
        Padding = new Thickness(14),
        Margin = new Thickness(0, 0, 0, 8)
    };

    System.Windows.Shapes.Path MediaIcon(Geometry data) => new()
    {
        Data = data, Width = 28, Height = 28, Stretch = Stretch.Uniform,
        Fill = (Brush)FindResource("Blue"), Margin = new Thickness(0, 0, 14, 0)
    };

    Border Pill(string text)
    {
        var pill = new Border { Style = (Style)FindResource("Pill") };
        pill.Child = new TextBlock { Text = text, Foreground = (Brush)FindResource("Blue"), FontSize = 13 };
        return pill;
    }

    Border HealthPill(DiskInfo disk)
    {
        var pill = new Border { CornerRadius = new CornerRadius(10), Padding = new Thickness(10, 4, 10, 4), Margin = new Thickness(0, 0, 8, 0) };
        var label = new TextBlock { Text = disk.HealthLabel, FontSize = 13 };
        if (disk.HealthStatus is "warning" or "critical")
        {
            pill.Background = (Brush)FindResource("WarnBg");
            label.Foreground = (Brush)FindResource("WarnInk");
        }
        else if (disk.HealthStatus == "healthy")
        {
            pill.SetResourceReference(Border.BackgroundProperty, "SoftBlue");
            label.Foreground = (Brush)FindResource("Blue");
        }
        else
        {
            pill.SetResourceReference(Border.BackgroundProperty, "Ice");
            label.Foreground = (Brush)FindResource("Mute");
        }
        pill.Child = label;
        return pill;
    }

    async Task FillHealth(DiskInfo disk)
    {
        var (code, stdout, _) = await Capture(["--disk-health", disk.DevicePath, "--json"]);
        if (code != 0 || string.IsNullOrWhiteSpace(stdout)) return;
        try
        {
            using var doc = JsonDocument.Parse(stdout);
            disk.HealthStatus = doc.RootElement.TryGetProperty("status", out var st) ? st.GetString() ?? "unknown" : "unknown";
            var rec = doc.RootElement.TryGetProperty("recommendation_mn", out var r) ? r.GetString() ?? "" : "";
            await Dispatcher.InvokeAsync(() =>
            {
                var idx = disks.FindIndex(d => d.Number == disk.Number);
                if (idx >= 0 && idx < DiskList.Children.Count)
                    DiskList.Children[idx] = DiskCard(disk);
                if (disk.HealthStatus is "warning" or "critical")
                {
                    HealthBanner.Visibility = Visibility.Visible;
                    HealthBannerText.Text = string.IsNullOrWhiteSpace(rec)
                        ? "Дискний эрүүл мэнд муу байна. Эхлээд «Диск хуулбарлах» ашиглана уу."
                        : rec;
                }
            });
        }
        catch { }
    }

    string[] EngineArgs(string[] command)
    {
        var args = new List<string> { "--progress-jsonl" };
        if (threads > 0) { args.Add("--threads"); args.Add(threads.ToString()); }
        args.AddRange(command);
        return args.ToArray();
    }

    void SetThreads(int value)
    {
        threads = value;
        Mark(ThreadsAuto, threads == 0);
        Mark(Threads1, threads == 1);
        Mark(Threads2, threads == 2);
        Mark(Threads4, threads == 4);
        Mark(Threads8, threads == 8);
    }

    async Task SaveScanSession()
    {
        if (source == null || items.Count == 0) { Status.Text = "Хадгалах хайлтын илэрц алга."; return; }
        var dlg = new SaveFileDialog { Filter = "Хайлтын бүртгэл|*.json", FileName = "rainy-scan.json" };
        if (dlg.ShowDialog() != true) return;
        var payload = new
        {
            version = 1,
            source = source.Path,
            fingerprint = source.Path,
            mode = "deep-scan",
            timestamp = DateTimeOffset.UtcNow.ToUnixTimeSeconds(),
            items = items.Select(h => new { offset = h.Offset, kind = h.Kind, size = h.SizeBytes, integrity = h.State }).ToArray()
        };
        await File.WriteAllTextAsync(dlg.FileName, JsonSerializer.Serialize(payload));
        Status.Text = "Хайлтын үр дүнг хадгаллаа.";
    }

    async Task LoadScanSession()
    {
        var dlg = new OpenFileDialog { Filter = "Хайлтын бүртгэл|*.json" };
        if (dlg.ShowDialog() != true) return;
        var (code, stdout, stderr) = await Capture(["--load-session", dlg.FileName]);
        if (code != 0) { Status.Text = Explain(stderr); return; }
        ClearResults();
        ShowPage(1);
        operation = "--scan-resilient";
        foreach (var line in stdout.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
            Receive(line, null);
        Status.Text = $"{items.Count} илэрцийг хадгалсан хайлтаас нээлээ.";
        Update();
    }

    static bool IsAdministrator()
    {
        try
        {
            using var identity = WindowsIdentity.GetCurrent();
            return new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator);
        }
        catch { return false; }
    }

    void RelaunchAdministrator()
    {
        try
        {
            var start = new ProcessStartInfo(Environment.ProcessPath ?? "")
            {
                UseShellExecute = true,
                Verb = "runas",
                WorkingDirectory = AppContext.BaseDirectory
            };
            Process.Start(start);
            Application.Current.Shutdown();
        }
        catch (Exception e)
        {
            Status.Text = "Администратор эрхээр нээж чадсангүй. " + e.Message;
        }
    }

    async Task SelectLogical(LogicalDrive drive)
    {
        try
        {
            var next = new FileStream(drive.DevicePath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            AttachSource(next, new SourceState
            {
                Path = drive.DevicePath,
                DisplayName = $"{drive.Title}  ·  {drive.FsBadge}",
                Physical = false,
                LogicalVolume = true,
                DiskNumber = drive.DiskNumber ?? DiskMap.NumberForPath(drive.DevicePath),
                SizeBytes = drive.TotalBytes > 0 ? drive.TotalBytes : SafeLength(next),
                SectorBytes = 512,
                MediaKind = drive.MediaKind,
                FileSystem = drive.FileSystem
            });
        }
        catch (Exception e)
        {
            ShowAdminBanner();
            Status.Text = "Хандах эрх хүрэлцсэнгүй — Администратор эрхээр ажиллуулна уу. " + e.Message;
            Note("Логик диск нээх", "Хориглосон", "err");
            return;
        }
        await Task.CompletedTask;
    }

    async Task SelectPhysical(DiskInfo disk)
    {
        try
        {
            var path = $@"\\.\PhysicalDrive{disk.Number}";
            var next = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            AttachSource(next, new SourceState
            {
                Path = path,
                DisplayName = $"{disk.Title}  ·  {disk.Model}",
                Physical = true,
                DiskNumber = disk.Number,
                SizeBytes = disk.SizeBytes > 0 ? disk.SizeBytes : SafeLength(next),
                SectorBytes = disk.SectorBytes,
                MediaKind = disk.MediaKind
            });
            SetSector(disk.SectorBytes);
            await LoadPartitions();
        }
        catch (Exception e)
        {
            ShowAdminBanner();
            Status.Text = "Хандах эрх хүрэлцсэнгүй — Администратор эрхээр ажиллуулна уу";
            Note("Физик диск нээх", "Хориглосон", "err");
            Append(e.Message);
        }
    }

    internal void SelectImage(string path)
    {
        if (!File.Exists(path) || path.StartsWith(@"\\.\") || path.StartsWith(@"\\?\"))
            throw new IOException("Энгийн дүрс файл сонгоно уу.");
        var next = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
        AttachSource(next, new SourceState
        {
            Path = next.Name,
            DisplayName = next.Name,
            Physical = false,
            DiskNumber = DiskMap.NumberForPath(next.Name),
            SizeBytes = next.Length,
            SectorBytes = sector,
            MediaKind = "IMAGE"
        });
        _ = LoadPartitions();
    }

    static long SafeLength(FileStream stream)
    {
        try { return stream.Length; } catch { return 0; }
    }

    void AttachSource(FileStream next, SourceState state)
    {
        guard?.Dispose();
        guard = next;
        source = state;
        sourceSize = state.SizeBytes;
        ClearResults();
        SourceBar.Visibility = Visibility.Visible;
        SourceName.Text = state.DisplayName;
        SourceCap.Text = FormatBytes(state.SizeBytes);
        SourceIcon.Data = state.Icon;
        Status.Text = "Зөвхөн унших горим — эх дискэд өөрчлөлт оруулахгүй";
        Note("Эх үүсвэр сонгосон", "Бэлэн", "ok");
        Update();
    }

    async Task LoadPartitions()
    {
        if (source == null) return;
        var (code, stdout, _) = await Capture(["--partitions", source.Path]);
        var list = new List<PartitionInfo> { new() { Index = -1, Scheme = "", Type = "", Name = "Бүх диск", StartBytes = 0, LengthBytes = source.SizeBytes } };
        if (code == 0)
        {
            foreach (var line in stdout.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
            {
                if (line.StartsWith("index", StringComparison.Ordinal)) continue;
                var f = line.Split('\t');
                if (f.Length < 8 || !int.TryParse(f[0], out var idx)) continue;
                list.Add(new PartitionInfo
                {
                    Index = idx, Scheme = f[1], Type = f[2], Name = f[3],
                    StartBytes = long.TryParse(f[6], out var s) ? s : 0,
                    LengthBytes = long.TryParse(f[7], out var len) ? len : 0
                });
            }
        }
        PartitionBox.ItemsSource = list;
        PartitionBox.SelectedIndex = 0;
        partitionIndex = -1;
    }

    string[] SourceArgs(string[] command, bool allowPartition, int part = -2)
    {
        var args = new List<string>();
        int use = part == -2 ? partitionIndex : part;
        if (allowPartition && use >= 0)
        {
            args.Add("--partition");
            args.Add(use.ToString());
        }
        args.AddRange(command);
        args.Add(source?.Path ?? guard?.Name ?? "");
        return args.ToArray();
    }

    void SetSector(int value)
    {
        sector = value is 4096 ? 4096 : 512;
        if (source != null) source.SectorBytes = sector;
        Mark(Sector512, sector == 512);
        Mark(Sector4096, sector == 4096);
    }

    async Task StartFastScan()
    {
        if (guard == null || source == null || job != null) return;
        ClearResults();
        ShowPage(1);
        DeepHint.Visibility = Visibility.Collapsed;
        RecoverBanner.Visibility = Visibility.Collapsed;
        Progress.IsIndeterminate = true;
        Status.Text = "Хурдан хайлт эхэллээ. Устгасан файлын нэр хэдхэн секундэд гарна.";
        try
        {
            if (source.LogicalVolume)
            {
                await ScanVolumeFilesystem(source.FileSystem, -1);
            }
            else
            {
                var parts = await DiscoverPartitions();
                if (parts.Count > 0)
                {
                    foreach (var part in parts)
                    {
                        partitionIndex = part;
                        Status.Text = $"Хуваалт {part} шалгаж байна…   {items.Count} файл";
                        var kind = await DetectFilesystem(part);
                        if (kind != null) await ScanVolumeFilesystem(kind, part);
                    }
                }
                else
                {
                    var kind = await DetectFilesystem(-1);
                    if (kind != null) await ScanVolumeFilesystem(kind, -1);
                    else Status.Text = "Энэ дүрс хуваалтгүй, файлын систем танигдсангүй. «Гүн хайлт» ашиглана уу.";
                }
            }
        }
        catch (Exception e)
        {
            Status.Text = Explain(e.Message);
        }
        Progress.IsIndeterminate = false;
        Progress.Value = 1000;
        int deleted = items.Count(h => h.Deleted || h.CanRecover);
        if (deleted == 0)
        {
            DeepHint.Visibility = Visibility.Visible;
            DeepScan.Style = (Style)FindResource("Primary");
            Status.Text = items.Count == 0
                ? "Хурдан хайлтаар файл олдсонгүй. «Гүн хайлт хийх» дарж бүх сектороос хайна уу."
                : Status.Text;
        }
        else
        {
            DeepScan.Style = (Style)FindResource(typeof(Button));
            Status.Text = $"Хурдан хайлт дууслаа   ·   {items.Count} файл";
        }
        Update();
    }

    async Task<List<int>> DiscoverPartitions()
    {
        var list = new List<int>();
        if (source == null) return list;
        var (code, stdout, _) = await Capture(["--partitions", source.Path]);
        if (code != 0) return list;
        foreach (var line in stdout.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            if (line.StartsWith("index", StringComparison.Ordinal)) continue;
            var f = line.Split('\t');
            if (f.Length >= 1 && int.TryParse(f[0], out var idx)) list.Add(idx);
        }
        return list;
    }

    async Task<string?> DetectFilesystem(int part)
    {
        if (source == null) return null;
        var args = part >= 0 ? new[] { "--partition", part.ToString(), "--geometry", source.Path } : new[] { "--geometry", source.Path };
        var (code, stdout, _) = await Capture(args);
        if (code != 0) return null;
        bool some(string prefix) => stdout.Split('\n').Any(l => l.StartsWith(prefix + " Some", StringComparison.Ordinal));
        if (some("NTFS") || some("exFAT")) return "NTFS";
        if (some("FAT32")) return "FAT32";
        if (some("ext4")) return "ext4";
        return null;
    }

    async Task ScanVolumeFilesystem(string fs, int part)
    {
        var hint = fs.ToUpperInvariant();
        if (hint.Contains("FAT32") || hint == "FAT")
            await Run(EngineArgs(SourceArgs(["--fat32-deleted"], part >= 0, part)), null, null, true);
        else if (hint.Contains("EXT"))
            await Run(EngineArgs(SourceArgs(["--ext4-deleted"], part >= 0, part)), null, null, true);
        else if (hint.Contains("NTFS") || hint.Contains("EXFAT"))
            await Run(EngineArgs(SourceArgs(["--deleted"], part >= 0, part)), null, null, true);
        else
        {
            var detected = await DetectFilesystem(part);
            if (detected != null) await ScanVolumeFilesystem(detected, part);
        }
    }

    async Task StartDeepScan()
    {
        if (guard == null || source == null || job != null) return;
        ShowPage(1);
        DeepHint.Visibility = Visibility.Collapsed;
        progressKnown = false;
        readBytes = 0;
        Progress.IsIndeterminate = true;
        if (SmartCarve.IsChecked == true)
            await Run(EngineArgs(["--smart-carve", sector.ToString(), source.Path]), null, null, true);
        else
            await Run(EngineArgs(["--scan-resilient", sector.ToString(), source.Path]), null, null, true);
        Progress.IsIndeterminate = false;
        if (Progress.Value < 1000) Progress.Value = 1000;
        Update();
    }

    internal async Task StartScan(string cmd)
    {
        if (guard == null || source == null || job != null) return;
        ClearResults();
        ShowPage(1);
        if (cmd == "--scan-resilient")
            await Run(EngineArgs(["--scan-resilient", sector.ToString(), source.Path]));
        else if (cmd == "--deleted")
            await Run(EngineArgs(SourceArgs(["--deleted"], true)));
        else if (cmd == "--fat32-deleted")
            await Run(EngineArgs(SourceArgs(["--fat32-deleted"], true)));
        Update();
    }

    async Task RunManualFs(string cmd)
    {
        if (source == null) { Status.Text = "Эхлээд диск эсвэл имиж сонгоно уу."; return; }
        ShowPage(1);
        await Run(EngineArgs(SourceArgs([cmd], partitionIndex >= 0)));
    }

    async Task RunJournal()
    {
        if (source == null) return;
        ShowPage(2);
        await Run(SourceArgs(["--ntfs-journal"], partitionIndex >= 0));
    }

    async Task RecoverSelected()
    {
        if (guard == null || source == null || selected == 0) return;
        var dlg = new OpenFolderDialog { Title = "Сэргээх хавтсыг сонгоно уу — эх дискээс тусдаа диск эсвэл USB" };
        if (dlg.ShowDialog() != true) return;
        var folder = dlg.FolderName;
        if (!DestinationSafe(folder, out var why))
        {
            MessageBox.Show(why, Title, MessageBoxButton.OK, MessageBoxImage.Warning);
            Status.Text = why;
            return;
        }
        destLetter = Path.GetPathRoot(folder)?[..2] ?? "";
        if (destLetter.Length != 2)
        {
            Status.Text = "Хадгалах хавтасны дискний үсгийг тогтоож чадсангүй.";
            return;
        }
        saved = 0; failed = 0;
        var carved = items.Where(h => h.Chosen && h.CanSave).ToList();
        for (int i = 0; i < carved.Count; i += 4096)
        {
            var chunk = carved.Skip(i).Take(4096);
            var payload = string.Join("\n", chunk.Select(h => Canonical(h.Kind) + " " + h.Offset));
            await Run(["--export-batch", destLetter, source.Path], payload);
        }
        foreach (var h in items.Where(x => x.Chosen && x.CanRecover).ToList())
        {
            int part = h.Partition;
            string[] args = h.FsKind == "NTFS" ? SourceArgs(["--ntfs-recover", h.Record.ToString(), destLetter], part >= 0, part)
                : h.FsKind == "exFAT" ? SourceArgs(["--exfat-recover", h.Record.ToString(), destLetter], part >= 0, part)
                : h.FsKind == "ext4" ? SourceArgs(["--ext4-recover", h.Record.ToString(), destLetter], part >= 0, part)
                : SourceArgs(["--fat-chain", h.Entry.ToString(), destLetter], part >= 0, part);
            int rc = await Run(args);
            if (rc == 0) { h.State = "Хадгалсан"; h.Chosen = false; h.Notify(); saved++; }
            else failed++;
        }
        try { MoveRecovered(folder); } catch (Exception e) { Append(e.Message); }
        lastExportFolder = folder;
        RecoverBanner.Visibility = Visibility.Visible;
        RecoverBannerTitle.Text = saved > 0 ? "Сэргээлт дууслаа" : "Сэргээлт дутуу дууслаа";
        RecoverBannerDetail.Text = $"{saved} файл сэргээлээ. Хадгалсан хавтас: {folder}";
        Status.Text = RecoverBannerDetail.Text;
        ShowPage(1);
    }

    bool DestinationSafe(string folder, out string why)
    {
        why = "";
        int? sourceDisk = source?.DiskNumber ?? (source != null ? DiskMap.NumberForPath(source.Path) : null);
        int? destDisk = DiskMap.NumberForPath(folder);
        if (sourceDisk != null && destDisk != null && sourceDisk == destDisk)
        {
            why = "Өөр диск эсвэл USB флаш сонгоно уу — эх диск рүү бичвэл устсан өгөгдөл дарагдана";
            return false;
        }
        if (sourceDisk == null || destDisk == null)
        {
            string? srcRoot = source?.LogicalVolume == true && source.Path.Length >= 6 ? source.Path[4].ToString() + ":"
                : source?.Path.Length >= 2 && source.Path[1] == ':' ? source.Path[..2] : null;
            string? dstRoot = Path.GetPathRoot(folder);
            if (!string.IsNullOrEmpty(srcRoot) && !string.IsNullOrEmpty(dstRoot) &&
                dstRoot.StartsWith(srcRoot, StringComparison.OrdinalIgnoreCase))
            {
                why = "Өөр диск эсвэл USB флаш сонгоно уу — эх диск рүү бичвэл устсан өгөгдөл дарагдана";
                return false;
            }
        }
        return true;
    }

    void MoveRecovered(string folder)
    {
        if (destLetter.Length != 2) return;
        var root = destLetter + "\\";
        if (string.Equals(Path.GetFullPath(folder).TrimEnd('\\'), Path.GetFullPath(root).TrimEnd('\\'), StringComparison.OrdinalIgnoreCase))
            return;
        Directory.CreateDirectory(folder);
        foreach (var file in Directory.GetFiles(root, "Rainy-*"))
        {
            var dest = Path.Combine(folder, Path.GetFileName(file));
            if (!File.Exists(dest)) File.Move(file, dest);
        }
    }

    async Task VerifySelected()
    {
        var h = Table.SelectedItem as Hit ?? items.FirstOrDefault(x => x.Chosen);
        if (guard == null || source == null || h == null || !h.CanSave) return;
        int rc = await Run(["--verify", Canonical(h.Kind), h.Offset.ToString(), source.Path], null, h);
        if (rc != 0) { h.State = "Батлаагүй"; h.Notify(); }
    }

    static string Canonical(string kind) => kind switch
    {
        "MP4-ISOM" or "MP4-MP42" or "MP4-MP41" or "M4V" => "MP4",
        "GIF87a" or "GIF89a" => "GIF",
        "TIFF-LE" or "TIFF-BE" => "TIFF",
        "JPG" or "JPE" => "JPEG",
        "RAR4" or "RAR5" => "RAR",
        "EBML" => "MKV",
        _ => kind
    };

    async Task Inspect(bool repair)
    {
        var dlg = new OpenFileDialog { Filter = repair ? "Засварлах файл|*.jpeg;*.jpg;*.png;*.zip;*.docx;*.xlsx;*.pptx;*.pdf;*.sqlite;*.db;*.mp4;*.mov" : "Баримт|*.pdf;*.png;*.sqlite;*.db;*.mp4;*.mov;*.zip" };
        if (dlg.ShowDialog() != true) return;
        var kind = Path.GetExtension(dlg.FileName).ToLowerInvariant() switch
        {
            ".jpg" or ".jpeg" => "jpeg", ".png" => "png", ".pdf" => "pdf", ".sqlite" or ".db" => "sqlite",
            ".mov" or ".mp4" => "video", ".docx" or ".xlsx" or ".pptx" or ".zip" => "zip", _ => ""
        };
        if (kind.Length != 0) { ShowPage(2); await Run([repair ? "--repair-preview" : "--diagnose", kind, dlg.FileName]); }
    }

    async Task RepairExportFile()
    {
        var dlg = new OpenFileDialog { Filter = "Засварлах файл|*.jpeg;*.jpg;*.png;*.zip;*.docx;*.xlsx;*.pptx;*.pdf;*.sqlite;*.db;*.mp4;*.mov" };
        if (dlg.ShowDialog() != true) return;
        var folderDlg = new OpenFolderDialog { Title = "Зассан хуулбар хадгалах хавтас" };
        if (folderDlg.ShowDialog() != true) return;
        destLetter = Path.GetPathRoot(folderDlg.FolderName)?[..2] ?? "";
        if (destLetter.Length != 2) { Status.Text = "Хадгалах диск олдсонгүй."; return; }
        var kind = Path.GetExtension(dlg.FileName).ToLowerInvariant() switch
        {
            ".jpg" or ".jpeg" => "jpeg", ".png" => "png", ".pdf" => "pdf", ".sqlite" or ".db" => "sqlite",
            ".mov" => "mov", ".mp4" => "mp4", ".docx" => "docx", ".xlsx" => "xlsx", ".pptx" => "pptx", ".zip" => "zip", _ => ""
        };
        if (kind.Length == 0) return;
        ShowPage(2);
        await Run(["--repair-export", kind, dlg.FileName, destLetter]);
    }

    async Task ReassembleSelected()
    {
        if (source == null || Table.SelectedItem is not Hit h || !h.CanSave) return;
        ShowPage(2);
        await Run(["--reassemble", Canonical(h.Kind), h.Offset.ToString(), "CHECK", source.Path]);
    }

    async Task CloneDisk()
    {
        if (source == null) { Status.Text = "Хуулбарлахаас өмнө эх үүсвэр сонгоно уу."; return; }
        var dlg = new OpenFolderDialog { Title = "Хуулбар хадгалах хавтас" };
        if (dlg.ShowDialog() != true) return;
        if (!DestinationSafe(dlg.FolderName, out var why)) { Status.Text = why; MessageBox.Show(why, Title); return; }
        var dest = Path.Combine(dlg.FolderName, $"Rainy-clone-{DateTime.Now:yyyyMMddHHmmss}.img");
        var map = dest + ".map";
        ShowPage(2);
        await Run(EngineArgs(["--image-disk", source.Path, dest, "--mapfile", map, "--sector", sector.ToString()]));
    }

    async Task Describe()
    {
        preview?.Cancel(); Photo.Source = null; Hex.Text = ""; Detail.Text = ""; TextPreview.Text = ""; PreviewStatus.Text = "Шалгах боломжгүй"; Update();
        if (Table.SelectedItem is not Hit h || guard == null) return;
        Detail.Text = h.Name + "\n" + h.Kind + "   ·   " + h.Size + "\n\n" + h.Folder;
        if (!h.CanSave) { Detail.Text += "\n\nФайлын бүртгэл. Өгөгдлийн байрлал батлагдаагүй."; return; }
        Detail.Text += $"\n\nБайт хаяг   {h.Offset:N0}   ({h.OffsetText})";
        var token = new CancellationTokenSource(TimeSpan.FromSeconds(6));
        preview = token;
        try
        {
            long previewLen = h.Kind is "JPEG" or "PNG" or "GIF" or "GIF87a" or "GIF89a" or "BMP" ? Math.Min(Math.Max(h.SizeBytes, 4096), 4L << 20) : 8192;
            if (previewLen <= 0) previewLen = 8192;
            var (code, stdout, _) = await Capture(["--preview", guard.Name, "--offset", h.Offset.ToString(), "--length", previewLen.ToString(), "--json"]);
            if (token.IsCancellationRequested) return;
            if (code == 0 && stdout.TrimStart().StartsWith('{'))
            {
                using var doc = JsonDocument.Parse(stdout);
                var root = doc.RootElement;
                var status = root.TryGetProperty("status", out var st) ? st.GetString() : "unknown";
                PreviewStatus.Text = status switch { "intact" => "Бүрэн", "partial" => "Хэсэгчилсэн", _ => "Шалгах боломжгүй" };
                if (root.TryGetProperty("text", out var tx) && tx.ValueKind == JsonValueKind.String)
                    TextPreview.Text = tx.GetString();
                if (root.TryGetProperty("hex", out var hex) && hex.ValueKind == JsonValueKind.Array)
                {
                    Hex.Text = string.Join("\n", hex.EnumerateArray().Select(row =>
                    {
                        var off = row.GetProperty("offset").GetInt64();
                        var hx = row.GetProperty("hex").GetString();
                        var ascii = row.GetProperty("ascii").GetString();
                        return $"{off:X8}  {hx}  {ascii}";
                    }));
                }
                if (root.TryGetProperty("image_base64", out var b64) && b64.ValueKind == JsonValueKind.String)
                {
                    var bytes = Convert.FromBase64String(b64.GetString() ?? "");
                    using var ms = new MemoryStream(bytes);
                    var bmp = new BitmapImage();
                    bmp.BeginInit();
                    bmp.CacheOption = BitmapCacheOption.OnLoad;
                    bmp.StreamSource = ms;
                    bmp.EndInit();
                    bmp.Freeze();
                    Photo.Source = bmp;
                    return;
                }
            }
            var data = new byte[64];
            int n = await RandomAccess.ReadAsync(guard.SafeFileHandle, data, h.Offset, token.Token);
            if (token.IsCancellationRequested) return;
            if (string.IsNullOrEmpty(Hex.Text))
                Hex.Text = string.Join("\n", data.Take(n).Chunk(8).Select(a => BitConverter.ToString(a).Replace('-', ' ')));
            if (h.Kind is not ("JPEG" or "PNG")) return;
            await Task.Delay(180, token.Token);
            using var p = new Process { StartInfo = new ProcessStartInfo(Environment.ProcessPath!) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true } };
            foreach (var a in new[] { "--thumbnail", guard.Name, h.Offset.ToString(), h.Kind }) p.StartInfo.ArgumentList.Add(a);
            p.Start();
            using var callback = token.Token.Register(() => Terminate(p));
            using var result = new MemoryStream();
            await p.StandardOutput.BaseStream.CopyToAsync(result, token.Token);
            await p.WaitForExitAsync(token.Token);
            if (token.IsCancellationRequested) return;
            if (p.ExitCode != 0) { Detail.Text += "\nЗургийг харуулж чадсангүй"; return; }
            result.Position = 0;
            using var reader = new BinaryReader(result);
            int w = reader.ReadInt32(), height = reader.ReadInt32(), ow = reader.ReadInt32(), oh = reader.ReadInt32();
            if (w is < 1 or > 481 || height is < 1 or > 481 || result.Length != 16 + w * height * 4) return;
            Photo.Source = BitmapSource.Create(w, height, 96, 96, PixelFormats.Bgra32, null, reader.ReadBytes(w * height * 4), w * 4);
            Detail.Text += $"\n{ow} × {oh} px";
        }
        catch (Exception)
        {
            if (!token.IsCancellationRequested) Detail.Text += "\nЗургийг харуулж чадсангүй";
        }
        finally { if (preview == token) preview = null; token.Dispose(); }
    }

    void Theme(bool night)
    {
        dark = night;
        var keys = new[] { "Paper", "Ice", "Mist", "Blue", "BlueHover", "Ink", "Mute", "SoftBlue", "NavActive", "WarnBg", "WarnInk", "ErrBg", "ErrInk", "OkBg", "OkInk", "ReadOk", "ReadBad", "ReadWait", "Canvas" };
        var colors = dark
            ? new[] { "#0E1F38", "#152B4B", "#25416B", "#2F75FF", "#4C8AFF", "#FFFFFF", "#A9C0E0", "#1B3A66", "#1E3F70", "#3A2A12", "#F0C27A", "#3A1C24", "#F0A0AC", "#143524", "#8EE0B0", "#2F75FF", "#F0C27A", "#25416B", "#0E1F38" }
            : new[] { "#FFFFFF", "#F4F8FF", "#D5E3F6", "#1257DB", "#0F49B8", "#102746", "#506784", "#E8F0FE", "#E3EEFF", "#FFF3DB", "#894500", "#FFF0F2", "#AE243B", "#E5F7EC", "#0F7A3A", "#1257DB", "#D97706", "#D5E3F6", "#FFFFFF" };
        for (int i = 0; i < keys.Length; i++)
            Resources[keys[i]] = new SolidColorBrush((Color)ColorConverter.ConvertFromString(colors[i]));
        LightCheck.Visibility = dark ? Visibility.Collapsed : Visibility.Visible;
        DarkCheck.Visibility = dark ? Visibility.Visible : Visibility.Collapsed;
        LogoFill.Fill = dark ? Brushes.White : (Brush)FindResource("Blue");
        ShowPage(page);
    }

    void ShowPage(int index)
    {
        page = index;
        TitleText.Text = titles[index];
        foreach (var el in pages) el.Visibility = Visibility.Collapsed;
        pages[index].Visibility = Visibility.Visible;
        for (int i = 0; i < nav.Count; i++)
        {
            bool on = i == index;
            nav[i].Background = on ? (Brush)FindResource("NavActive") : Brushes.Transparent;
            if (nav[i].Content is StackPanel line)
            {
                if (line.Children[0] is System.Windows.Shapes.Path icon)
                    icon.Fill = on ? (Brush)FindResource("Blue") : (Brush)FindResource("Mute");
                if (line.Children[1] is TextBlock label)
                {
                    label.Foreground = on ? (Brush)FindResource("Blue") : (Brush)FindResource("Ink");
                    label.FontWeight = on ? FontWeights.Bold : FontWeights.SemiBold;
                }
            }
        }
        Guide.Text = $"Харагдац     {(dark ? "Бараан" : "Цайвар")}\nСекторын хэмжээ     {sector} байт\nЭх файл     Зөвхөн унших горим — эх дискэд өөрчлөлт оруулахгүй";
        ToolsSource.Text = source == null ? "Эх үүсвэр сонгоогүй" : source.DisplayName;
        Update();
    }

    void Update()
    {
        bool idle = job == null;
        bool has = guard != null && source != null;
        Stop.IsEnabled = !idle;
        Open.IsEnabled = RefreshDisks.IsEnabled = idle;
        DeepScan.IsEnabled = idle && has;
        Export.IsEnabled = idle && selected > 0;
        ExportWhy.Text = selected == 0 ? "Сэргээхийн тулд дор хаяж нэг файл чагтална уу." : "";
        Verify.IsEnabled = ToolVerify.IsEnabled = idle && Table.SelectedItem is Hit { CanSave: true };
        Table.IsEnabled = true;
        Count.Text = $"Сонгосон {selected} / {FormatBytes(items.Where(h => h.Chosen).Sum(h => h.SizeBytes))}   ·   {items.Count} файл";
        LiveStats.Text = job != null
            ? $"Хайж байна   ·   {items.Count} файл   ·   Уншаагүй {bad}"
            : $"{items.Count} файл   ·   Уншаагүй {bad}";
        CapPill.Visibility = capped ? Visibility.Visible : Visibility.Collapsed;
        RefreshCategoryChips();
        ImageDisk.IsEnabled = idle && has;
        Repair.IsEnabled = RepairExport.IsEnabled = idle;
        Elevate.IsEnabled = idle;
    }

    string Selection() => string.Join("\n", items.Where(h => h.Chosen && h.CanSave).Select(h => Canonical(h.Kind) + " " + h.Offset));

    bool Match(object obj)
    {
        var h = (Hit)obj;
        if (category != "Бүгд" && category != "Устгасан" && CategoryOf(h) != category) return false;
        if (category == "Устгасан" && !(h.Deleted || h.CanRecover)) return false;
        if (deletedOnly && !(h.Deleted || h.CanRecover || h.CanSave)) return false;
        if (intactOnly && !IsIntact(h)) return false;
        var q = Search.Text.Trim();
        if (q.Length == 0) return true;
        return (h.Name + " " + h.Folder + " " + h.Kind + " " + h.Offset + " " + h.OffsetText).Contains(q, StringComparison.OrdinalIgnoreCase);
    }

    void ClearResults()
    {
        preview?.Cancel(); Photo.Source = null; Hex.Text = Detail.Text = "";
        items.Clear(); offsets.Clear(); carveNames.Clear(); selected = 0; bad = 0; capped = false; Search.Clear(); Progress.Value = 0;
        badRegions.Clear();
        DeepHint.Visibility = Visibility.Collapsed;
        RecoverBanner.Visibility = Visibility.Collapsed;
    }

    void Append(string line)
    {
        if (string.IsNullOrWhiteSpace(line)) return;
        if (Log.Text.Length > 60000) Log.Clear();
        Log.AppendText(line + Environment.NewLine);
        logs.Add(new LogEntry { Event = line.Length > 180 ? line[..180] : line, Time = DateTime.Now.ToString("HH:mm:ss"), Status = "Мэдээлэл", Tone = "info" });
        lastError = line;
    }

    void Note(string ev, string status, string tone) =>
        logs.Add(new LogEntry { Event = ev, Time = DateTime.Now.ToString("HH:mm:ss"), Status = status, Tone = tone });

    void Add(Hit h)
    {
        if (items.Count >= MaxRows) { capped = true; return; }
        bool was = false;
        h.PropertyChanged += (_, _) =>
        {
            if (was != h.Chosen) selected += h.Chosen ? 1 : -1;
            was = h.Chosen;
            if (!selecting) Update();
        };
        items.Add(h);
    }

    string CarveName(string kind)
    {
        var cat = CategoryOfKind(kind);
        carveNames.TryGetValue(cat, out var n);
        n++;
        carveNames[cat] = n;
        return $"{cat}_{n:0000}.{ExtensionOf(kind)}";
    }

    static string ExtensionOf(string kind) => Canonical(kind).ToLowerInvariant() switch
    {
        "jpeg" => "jpg",
        "tiff" => "tif",
        var x => x.ToLowerInvariant().Replace("-", "")
    };

    void Receive(string line, Hit? check)
    {
        var f = line.Split('\t');
        int part = partitionIndex;
        if (operation == "--deleted" && f.Length == 5 && f[0] is "exFAT" or "NTFS")
        {
            Add(new Hit
            {
                Name = f[3], Folder = f[2] == "?" ? "Зам тодорхойгүй" : f[2], Kind = string.IsNullOrEmpty(f[1]) ? f[0] : f[1],
                State = "Устгасан", FsKind = f[0], Record = long.TryParse(f[4], out var rec) ? rec : -1,
                Partition = part, Deleted = true
            });
            return;
        }
        if (operation == "--fat32-deleted" && f.Length == 6 && f[0] != "extension")
        {
            long.TryParse(f[3], out var len);
            long entry = -1;
            if (long.TryParse(f[4], out var parsed)) entry = parsed;
            Add(new Hit
            {
                Name = f[2], Folder = f[1], Kind = f[0], Size = len > 0 ? FormatBytes(len) : "—",
                SizeBytes = len, State = "Устгасан", FsKind = "FAT32",
                Entry = entry, Partition = part, Deleted = true
            });
            return;
        }
        if (operation == "--ext4-deleted" && f.Length >= 6 && f[0] != "inode")
        {
            long.TryParse(f[1], out var len);
            Add(new Hit
            {
                Name = f[5], Folder = f[4] == "?" ? "Зам тодорхойгүй" : f[4], Kind = Path.GetExtension(f[5]).TrimStart('.').ToUpperInvariant(),
                Size = len > 0 ? FormatBytes(len) : "—", SizeBytes = len, State = "Устгасан", FsKind = "ext4",
                Record = long.TryParse(f[0], out var ino) ? ino : -1, Partition = part, Deleted = true
            });
            return;
        }
        switch (f[0])
        {
            case "found" when f.Length >= 3:
                if (items.Count >= MaxRows) { capped = true; return; }
                if (!string.IsNullOrWhiteSpace(f[2]) && long.TryParse(f[1], out var at) && offsets.Add(at))
                {
                    var hit = new Hit { Offset = at, Kind = f[2], Name = CarveName(f[2]), Deleted = true, State = "Илэрсэн" };
                    if (f.Length >= 4 && long.TryParse(f[3], out var loadedSize) && loadedSize > 0)
                    {
                        hit.SizeBytes = loadedSize;
                        hit.Size = FormatBytes(loadedSize);
                    }
                    if (f.Length >= 5) hit.State = f[4];
                    Add(hit);
                }
                return;
            case "reassembled" when f.Length >= 4 && long.TryParse(f[1], out var start):
                if (offsets.Add(start))
                    Add(new Hit { Offset = start, Kind = f[2], Name = CarveName(f[2]), Size = long.TryParse(f[4], out var n) ? FormatBytes(n) : "—", SizeBytes = n, State = f[3], Deleted = true });
                break;
            case "bad" when f.Length >= 3 && long.TryParse(f[1], out var badAt) && long.TryParse(f[2], out var badLen):
                bad++;
                badRegions.Add(new BadRegion { Start = badAt, Length = badLen });
                break;
            case "size" when f.Length >= 2 && long.TryParse(f[1], out var sz):
                sourceSize = sz; progressKnown = true; Progress.IsIndeterminate = false;
                break;
            case "progress" when f.Length >= 3 && long.TryParse(f[1], out var pos) && long.TryParse(f[2], out var total) && total > 0:
                progressKnown = true; Progress.IsIndeterminate = false; readBytes = pos;
                Progress.Value = 1000.0 * pos / total;
                Status.Text = $"Хайж байна   {Progress.Value / 10:F1}%   /   {items.Count} файл   /   Уншаагүй {bad}";
                Update();
                return;
            case "exported-candidate" when operation == "--export-batch" && f.Length == 4:
                saved++;
                var stem = Path.GetFileNameWithoutExtension(f[1]);
                if (stem.StartsWith("Rainy-", StringComparison.Ordinal) &&
                    long.TryParse(stem.AsSpan(6), System.Globalization.NumberStyles.HexNumber,
                        System.Globalization.CultureInfo.InvariantCulture, out var written) &&
                    items.FirstOrDefault(h => h.Offset == written && h.Chosen) is Hit done)
                {
                    done.State = "Хадгалсан";
                    if (long.TryParse(f[2], out var bytes)) { done.Size = FormatBytes(bytes); done.SizeBytes = bytes; }
                    done.Chosen = false;
                }
                break;
            case "failed" when operation == "--export-batch" && f.Length == 4:
                failed++;
                if (long.TryParse(f[1], out var failedAt) &&
                    items.FirstOrDefault(h => h.Offset == failedAt && Canonical(h.Kind) == Canonical(f[2])) is Hit fail)
                {
                    fail.State = f[3] switch
                    {
                        "AlreadyExists" => "Файл байна",
                        "PermissionDenied" => "Хориглосон",
                        "InvalidData" => "Бүтэц дутуу",
                        _ => "Хадгалаагүй"
                    };
                    fail.Notify();
                }
                break;
            case "readable" when check != null && f.Length == 4 && long.TryParse(f[3], out var size):
                check.Size = FormatBytes(size); check.SizeBytes = size; check.State = "Шалгасан"; check.Notify();
                if (Table.SelectedItem == check) Detail.Text = check.Name + "\n" + check.Kind + "   ·   " + check.Size + "\n\n" + check.Folder;
                break;
        }
        if (line.StartsWith('{') && line.Contains("\"event\":\"progress\"", StringComparison.Ordinal))
        {
            ApplyProgressJson(line);
            return;
        }
        Append(line);
    }

    void ApplyProgressJson(string line)
    {
        try
        {
            using var doc = JsonDocument.Parse(line);
            var root = doc.RootElement;
            long scanned = root.TryGetProperty("bytes_scanned", out var bs) ? bs.GetInt64() : 0;
            long total = root.TryGetProperty("total_bytes", out var tb) ? tb.GetInt64() : 0;
            int found = root.TryGetProperty("items_found", out var it) ? it.GetInt32() : items.Count;
            double rate = root.TryGetProperty("rate_mb_s", out var rt) && rt.ValueKind == JsonValueKind.Number ? rt.GetDouble() : 0;
            readBytes = scanned;
            bool known = total > 0 && root.TryGetProperty("percent", out var pct) && pct.ValueKind == JsonValueKind.Number;
            if (known)
            {
                progressKnown = true;
                Progress.IsIndeterminate = false;
                Progress.Value = Math.Clamp(pct.GetDouble() * 10.0, 0, 1000);
                sourceSize = total;
            }
            else Progress.IsIndeterminate = true;
            LiveStats.Text = known
                ? $"{FormatBytes(scanned)} / {FormatBytes(total)}   ·   {rate:0.00} MB/s   ·   {Math.Max(found, items.Count)} илэрц"
                : $"{FormatBytes(scanned)} уншсан   ·   {rate:0.00} MB/s   ·   {items.Count} илэрц";
            Status.Text = LiveStats.Text;
            Update();
        }
        catch { Append(line); }
    }

    static void Terminate(Process p) { try { if (!p.HasExited) p.Kill(entireProcessTree: true); } catch (Exception) { } }

    async Task<(int Code, string Stdout, string Stderr)> Capture(string[] args)
    {
        using var p = new Process
        {
            StartInfo = new ProcessStartInfo(EngineHost.ExePath)
            {
                CreateNoWindow = true, UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true,
                StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8
            }
        };
        foreach (var arg in args) p.StartInfo.ArgumentList.Add(arg);
        try
        {
            p.Start();
            var stdout = p.StandardOutput.ReadToEndAsync();
            var stderr = p.StandardError.ReadToEndAsync();
            await p.WaitForExitAsync();
            return (p.ExitCode, await stdout, await stderr);
        }
        catch (Exception e)
        {
            return (-1, "", e.Message);
        }
    }

    internal async Task<int> Run(string[] args, string? input = null, Hit? check = null, bool keep = false)
    {
        if (job != null) return -1;
        using var cancel = new CancellationTokenSource();
        job = cancel;
        operation = args.FirstOrDefault(a => a.StartsWith("--", StringComparison.Ordinal) && a is not ("--progress-jsonl" or "--threads" or "--partition" or "--volume-offset" or "--volume-length")) ?? args[0];
        lastError = "";
        Update(); Status.Text = "Ажиллаж байна…"; Append("› " + string.Join(" ", args));
        using var p = new Process
        {
            StartInfo = new ProcessStartInfo(EngineHost.ExePath)
            {
                CreateNoWindow = true, UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true,
                RedirectStandardInput = input != null, StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8
            }
        };
        foreach (var arg in args) p.StartInfo.ArgumentList.Add(arg);
        try
        {
            p.Start();
            using var binding = cancel.Token.Register(() => Terminate(p));
            async Task Drain(StreamReader reader, bool errors)
            {
                var rows = new List<string>(16);
                var lastFlush = DateTime.UtcNow;
                async Task Flush()
                {
                    if (rows.Count == 0) return;
                    await Dispatcher.InvokeAsync(() => { foreach (var row in rows) Receive(row, check); });
                    rows.Clear();
                    lastFlush = DateTime.UtcNow;
                }
                while (await reader.ReadLineAsync().ConfigureAwait(false) is string row)
                {
                    if ((row.StartsWith("progress\t", StringComparison.Ordinal) || row.Contains("\"event\":\"progress\"", StringComparison.Ordinal)) && errors)
                    {
                        rows.Add(row);
                        await Flush();
                        continue;
                    }
                    rows.Add(row);
                    if (errors || rows.Count >= 16 || input != null || (DateTime.UtcNow - lastFlush).TotalMilliseconds >= 150)
                        await Flush();
                }
                await Flush();
            }
            var output = Task.Run(() => Drain(p.StandardOutput, false));
            var errors = Task.Run(() => Drain(p.StandardError, true));
            if (input != null)
            {
                try { await p.StandardInput.WriteLineAsync(input); p.StandardInput.Close(); }
                catch (IOException) { Terminate(p); }
            }
            await Task.WhenAll(output, errors, p.WaitForExitAsync());
            if (cancel.IsCancellationRequested) Status.Text = "Зогсоосон · үр дүн дутуу";
            else if (p.ExitCode != 0) Status.Text = Explain(lastError) + (input != null ? $" Хадгалсан {saved}" : "");
            else if (input != null) Status.Text = $"Хадгалсан {saved} файл";
            else if (operation is "--scan-resilient" or "--deleted" or "--fat32-deleted" or "--ext4-deleted" or "--smart-carve")
            {
                Progress.Value = 1000;
                Status.Text = $"{(bad == 0 ? "Хайлт дууслаа" : "Хэсэгчлэн дууслаа")}   ·   {items.Count} илэрц   ·   Уншаагүй {bad}" + (capped ? "   ·   25 000 илэрц харууллаа" : "");
            }
            else Status.Text = check != null ? "Байршил, уртыг шалгалаа. Агуулга бүрэн эсэхийг батлаагүй." : "Шалгалт дууслаа";
            Note(operation ?? "ажиллагаа", p.ExitCode == 0 ? "Дууссан" : "Алдаа", p.ExitCode == 0 ? "ok" : "err");
            return p.ExitCode;
        }
        catch (Exception e) { Terminate(p); Append(e.Message); Status.Text = Explain(e.Message); return -1; }
        finally { job = null; Progress.IsIndeterminate = false; Update(); if (closing) _ = Dispatcher.InvokeAsync(Close); }
        _ = keep;
    }

    static string Explain(string raw)
    {
        var text = raw ?? "";
        if (text.Contains("Administrator", StringComparison.OrdinalIgnoreCase) || text.Contains("access_denied", StringComparison.OrdinalIgnoreCase) || text.Contains("Access is denied", StringComparison.OrdinalIgnoreCase) || text.Contains("эрх", StringComparison.OrdinalIgnoreCase))
            return "Хандах эрх хүрэлцсэнгүй. «Администратораар дахин нээх» дарна уу.";
        if (text.Contains("PermissionDenied", StringComparison.OrdinalIgnoreCase) || text.Contains("separate", StringComparison.OrdinalIgnoreCase) || text.Contains("unsafe", StringComparison.OrdinalIgnoreCase))
            return "Өөр диск эсвэл USB флаш сонгоно уу — эх диск рүү бичвэл устсан өгөгдөл дарагдана";
        if (text.Contains("invalid or unsupported", StringComparison.OrdinalIgnoreCase) || text.Contains("InvalidData", StringComparison.OrdinalIgnoreCase))
            return "Файлын систем эсвэл хуваалт танигдсангүй. «Гүн хайлт хийх» дарж бүх сектороос хайна уу.";
        if (text.Contains("not found", StringComparison.OrdinalIgnoreCase) || text.Contains("empty", StringComparison.OrdinalIgnoreCase))
            return "Диск хоосон эсвэл форматлагдаагүй байна. Өөр диск сонгох эсвэл гүн хайлт хийнэ үү.";
        if (string.IsNullOrWhiteSpace(text))
            return "Үйлдэл дууссангүй. Диск холболт болон хадгалах хавтсыг шалгаад дахин оролдоно уу.";
        return text.Length > 240 ? text[..240] : text;
    }

    static void Mark(Button b, bool on)
    {
        b.SetResourceReference(BackgroundProperty, on ? "NavActive" : "Ice");
        b.SetResourceReference(ForegroundProperty, on ? "Blue" : "Ink");
    }

    void BuildCategoryChips()
    {
        CategoryBar.Children.Clear();
        foreach (var name in new[] { "Бүгд", "Зураг", "Видео", "Аудио", "Баримт", "Архив", "Бусад", "Устгасан" })
        {
            var chip = name;
            var button = new Button { Margin = new Thickness(0, 0, 8, 8), Padding = new Thickness(10, 6, 10, 6), MinHeight = 36, Tag = chip };
            button.Click += (_, _) => { category = chip; view.Refresh(); RefreshCategoryChips(); };
            CategoryBar.Children.Add(button);
        }
        RefreshCategoryChips();
    }

    void RefreshCategoryChips()
    {
        foreach (var child in CategoryBar.Children.OfType<Button>())
        {
            var name = (string)child.Tag;
            int count = name == "Бүгд" ? items.Count
                : name == "Устгасан" ? items.Count(h => h.Deleted || h.CanRecover)
                : items.Count(h => CategoryOf(h) == name);
            var line = new StackPanel { Orientation = Orientation.Horizontal };
            var icon = new System.Windows.Shapes.Path
            {
                Data = name switch
                {
                    "Зураг" => Icons.Photo,
                    "Видео" => Icons.Video,
                    "Аудио" => Icons.Audio,
                    "Баримт" => Icons.Pdf,
                    "Архив" => Icons.Zip,
                    "Устгасан" => Icons.Folder,
                    _ => Icons.Search
                },
                Width = 14, Height = 14, Stretch = Stretch.Uniform, Margin = new Thickness(0, 0, 6, 0), VerticalAlignment = VerticalAlignment.Center
            };
            icon.SetResourceReference(System.Windows.Shapes.Shape.FillProperty, name == category ? "Blue" : "Mute");
            line.Children.Add(icon);
            line.Children.Add(new TextBlock { Text = $"{name}  {count}", VerticalAlignment = VerticalAlignment.Center, FontSize = 13 });
            child.Content = line;
            Mark(child, name == category);
        }
    }

    static string CategoryOf(Hit h) => CategoryOfKind(h.Kind);

    static string CategoryOfKind(string kind)
    {
        var k = kind.ToUpperInvariant();
        if (k is "JPEG" or "JPG" or "JPE" or "PNG" or "GIF" or "GIF87A" or "GIF89A" or "BMP" or "TIFF" or "TIFF-LE" or "TIFF-BE" or "WEBP" or "CR2" or "CR3" or "NEF" or "ARW" or "DNG" or "RAF" or "HEIC" or "HEIX" or "AVIF" or "PSD" or "ICO") return "Зураг";
        if (k is "MP4" or "MOV" or "AVI" or "MKV" or "WEBM" or "EBML" or "M4V" or "MP4-ISOM" or "MP4-MP42" or "MP4-MP41" or "3GP" or "3G2" or "FLV") return "Видео";
        if (k is "WAV" or "MP3" or "FLAC" or "M4A" or "OGG" or "AIFF" or "AIFC" or "AMR") return "Аудио";
        if (k is "PDF" or "DOCX" or "XLSX" or "PPTX" or "DOC" or "XLS" or "PPT" or "RTF" or "OLE" or "SQLITE") return "Баримт";
        if (k is "ZIP" or "7Z" or "RAR" or "RAR4" or "RAR5" or "GZIP" or "CAB") return "Архив";
        return "Бусад";
    }

    static bool IsIntact(Hit h) =>
        h.State is not ("Батлаагүй" or "Бүтэц дутуу" or "Хадгалаагүй") &&
        (h.CanSave || h.CanRecover || h.SizeBytes > 0 || h.State is "Шалгасан" or "Бүрэн" or "Хадгалсан" or "Илэрсэн" or "Устгасан");

    void OpenRecoveredFolder()
    {
        if (string.IsNullOrWhiteSpace(lastExportFolder))
        {
            Status.Text = "Сэргээсэн хавтас олдсонгүй.";
            return;
        }
        try { Process.Start(new ProcessStartInfo("explorer.exe", lastExportFolder) { UseShellExecute = true }); }
        catch (Exception e) { Status.Text = "Хавтас нээж чадсангүй. " + e.Message; }
    }

    internal async Task Smoke()
    {
        var path = Path.Combine(Path.GetTempPath(), Guid.NewGuid() + ".img");
        try
        {
            byte[] jpeg = [1, 255, 216, 255, 192, 0, 11, 8, 0, 1, 0, 1, 1, 1, 17, 0, 255, 218, 0, 8, 1, 1, 0, 0, 63, 0, 42, 255, 217];
            File.WriteAllBytes(path, jpeg.Concat(jpeg).ToArray());
            SelectImage(path);
            await StartScan("--scan-resilient");
            if (items.Count != 2 || Progress.Value != 1000) throw new Exception("scan " + Log.Text);
            if (Menu.Children.Count != 4) throw new Exception("sidebar");
            if (items.Any(h => h.Name.StartsWith("0x", StringComparison.OrdinalIgnoreCase))) throw new Exception("raw offset name");
            Search.Text = "0x00000001";
            if (view.Cast<Hit>().Count() != 1) throw new Exception("filter");
            Search.Clear(); Theme(true);
            if (!dark) throw new Exception("theme");
            if (await Run(["--verify", "JPEG", "1", path], null, items[0]) != 0 || items[0].Size != "28 B") throw new Exception("verify " + Log.Text);
            items[0].Chosen = items[1].Chosen = true;
            destLetter = path[..2];
            Update();
            if (!Export.IsEnabled || Selection() != "JPEG 1\nJPEG 30") throw new Exception("selection");
            if (await Run(["--export-batch", path[..2], path], Selection()) == 0 || !Log.Text.Contains("PermissionDenied"))
                throw new Exception("same volume " + Log.Text);
            if (items[0].State != "Хориглосон" || selected != 2) throw new Exception("failure receipt");
            operation = "--export-batch";
            Receive("exported-candidate\tD:\\Rainy-000000000000001E.jpeg\t28\tdisk=2", null);
            if (saved != 1 || selected != 1 || items[1].State != "Хадгалсан" || Selection() != "JPEG 1")
                throw new Exception("retry selection");
            guard?.Dispose(); guard = null;
            var png = new PngBitmapEncoder();
            png.Frames.Add(BitmapFrame.Create(BitmapSource.Create(2, 2, 96, 96, PixelFormats.Bgra32,
                null, Enumerable.Repeat((byte)255, 16).ToArray(), 8)));
            using (var stream = File.Create(path)) png.Save(stream);
            SelectImage(path);
            await StartScan("--scan-resilient");
            Table.SelectedItem = items.First(h => h.Kind == "PNG");
            await Describe();
            if (Photo.Source == null) throw new Exception("Thumbnail failed: " + Detail.Text);
            ClearResults();
            operation = "--fat32-deleted";
            Receive("JPG\t/DCIM/\t?HOTO.JPG\t600\t630784\t8", null);
            Table.SelectedItem = items.Single();
            Update();
            if (items[0].Entry != 630784 || items[0].CanSave || !items[0].CanRecover) throw new Exception("FAT32 UI");
            operation = "--ext4-deleted";
            Receive("12\t21\t1\tfree\textent.txt\textent.txt", null);
            if (!items.Any(h => h.Name == "extent.txt" && h.FsKind == "ext4")) throw new Exception("ext4 UI");
            Theme(false);
            ShowPage(2); ShowPage(3); ShowPage(0);
            if (dark || Home.Visibility != Visibility.Visible) throw new Exception("navigation failed");
            if (Menu.Children.Count != 4) throw new Exception("sidebar");
        }
        finally { guard?.Dispose(); guard = null; File.Delete(path); }
    }
}

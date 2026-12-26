using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Security.Principal;
using System.Text.Json;
using Microsoft.Win32;

namespace RainyRecoverLab;

public partial class Studio : Window
{
    readonly ObservableCollection<Hit> items = new();
    readonly ObservableCollection<Hit> ntItems = new();
    readonly ObservableCollection<Hit> fatItems = new();
    readonly ObservableCollection<VolumeInfo> volumes = new();
    readonly ObservableCollection<LogEntry> logs = new();
    readonly ObservableCollection<BadRegion> badRegions = new();
    readonly HashSet<long> offsets = new();
    readonly List<Button> nav = new();
    readonly List<Border> mapCells = new();
    readonly ICollectionView view, ntView, fatView;
    readonly UIElement[] pages;
    readonly List<DiskInfo> disks = new();
    FileStream? guard;
    SourceState? source;
    CancellationTokenSource? job, preview;
    bool dark, folders, grouping, closing, ntFolders, fatFoldersMode, intactOnly;
    int sector = 512, bad, saved, selected, page, failed, partitionIndex = -1, scanStage, threads;
    string category = "Бүгд";
    string lastExportFolder = "";
    bool capped, progressKnown;
    long readBytes, sourceSize;
    const int MaxRows = 4096;
    const int MapCount = 128;
    string? operation;
    string destLetter = "";
    static readonly string[] kinds = ["JPEG","PNG","ZIP","WAV","WEBP","AVI","PDF","SQLITE","GIF87a","GIF89a","BMP","TIFF-LE","TIFF-BE","TIFF","MP3","FLAC","MP4-ISOM","MP4-MP42","MP4-MP41","MOV","M4A","M4V","DOCX","XLSX","PPTX","CR2","CR3","NEF","ARW","DNG","RAF","MKV","WEBM","EBML","7Z","RAR","RAR4","RAR5"];
    static readonly string[] titles = ["Эх үүсвэр","Гүн хайлт","NTFS / exFAT","FAT32","Хэрэгслүүд","Бүртгэл","Тохиргоо"];
    static readonly Geometry[] navIcons = [Icons.Disk, Icons.Search, Icons.Folder, Icons.Sd, Icons.Tools, Icons.Log, Icons.Settings];

    public static string FormatBytes(long n) =>
        n >= 1L << 30 ? $"{n / (double)(1L << 30):N2} GiB" :
        n >= 1L << 20 ? $"{n / (double)(1L << 20):N2} MiB" :
        n >= 1024 ? $"{n / 1024.0:N1} KiB" : $"{n:N0} B";

    public Studio()
    {
        InitializeComponent();
        Icon = MakeWindowIcon();
        pages = [Home, ScanPage, NtfsPage, FatPage, Tools, LogPage, Settings];
        view = CollectionViewSource.GetDefaultView(items);
        ntView = new ListCollectionView(ntItems);
        fatView = new ListCollectionView(fatItems);
        Table.ItemsSource = view;
        NtTable.ItemsSource = ntView;
        FatTable.ItemsSource = fatView;
        VolumeTable.ItemsSource = volumes;
        LogTable.ItemsSource = logs;
        BadTable.ItemsSource = badRegions;
        view.Filter = Match;
        ntView.Filter = o => FsMatch((Hit)o, NtSearch.Text, ntFolders, NtGroups());
        fatView.Filter = o => FsMatch((Hit)o, FatSearch.Text, fatFoldersMode, FatGroups());
        BuildNav();
        BuildMap();
        Wire();
        BuildCategoryChips();
        Theme(false);
        Group(false);
        ShowPage(0);
        Update();
        Loaded += async (_, _) => await RefreshDiskList();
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

    void BuildMap()
    {
        ReadMap.Children.Clear();
        mapCells.Clear();
        for (int i = 0; i < MapCount; i++)
        {
            var cell = new Border { Margin = new Thickness(2), CornerRadius = new CornerRadius(3), MinHeight = 18 };
            cell.SetResourceReference(Border.BackgroundProperty, "ReadWait");
            mapCells.Add(cell);
            ReadMap.Children.Add(cell);
        }
    }

    void Wire()
    {
        RefreshDisks.Click += async (_, _) => await RefreshDiskList();
        Elevate.Click += (_, _) => RelaunchAdministrator();
        Probe.Click += async (_, _) => await ProbeDisk();
        ShowParts.Click += async (_, _) => await ShowPartitionsForTypedDisk();
        Open.Click += (_, _) =>
        {
            var d = new OpenFileDialog { Filter = "Дискний дүрс|*.img;*.raw;*.dd|Бүх файл|*.*" };
            if (d.ShowDialog() == true) try { SelectImage(d.FileName); } catch (Exception e) { Status.Text = e.Message; }
        };
        ClearSource.Click += (_, _) => ResetSource();
        Sector512.Click += (_, _) => SetSector(512);
        Sector4096.Click += (_, _) => SetSector(4096);
        PartitionBox.SelectionChanged += (_, _) =>
        {
            partitionIndex = PartitionBox.SelectedItem is PartitionInfo p ? p.Index : -1;
        };
        Scan.Click += async (_, _) => await StartDeepScan();
        Stop.Click += (_, _) => job?.Cancel();
        Types.Click += (_, _) => Group(false);
        Folders.Click += (_, _) => Group(true);
        Groups.SelectionChanged += (_, _) => { if (!grouping) view.Refresh(); };
        Search.TextChanged += (_, _) => view.Refresh();
        IntactOnly.Checked += (_, _) => { intactOnly = true; view.Refresh(); };
        IntactOnly.Unchecked += (_, _) => { intactOnly = false; view.Refresh(); };
        OpenRecovered.Click += (_, _) => OpenRecoveredFolder();
        Table.SelectionChanged += async (_, _) => await Describe();
        Table.PreviewKeyDown += TableSpace;
        Verify.Click += async (_, _) => await VerifySelected();
        PreviewLimit.Click += async (_, _) => await VerifySelected();
        Export.Click += (_, _) => OpenDestPicker();
        DestBack.Click += (_, _) => ShowScanStage(1);
        DestNext.Click += (_, _) => OpenConfirm();
        VolumeTable.SelectionChanged += (_, _) => PickVolume();
        ConfirmBack.Click += (_, _) => ShowScanStage(2);
        ConfirmGo.Click += async (_, _) => await RecoverSelected();
        BackToResults.Click += (_, _) => ShowScanStage(1);
        NtScan.Click += async (_, _) => await StartFsScan("ntfs");
        FatScan.Click += async (_, _) => await StartFsScan("fat");
        NtJournal.Click += async (_, _) => await RunJournal();
        ToolJournal.Click += async (_, _) => await RunJournal();
        NtRecover.Click += async (_, _) => await RecoverFs(ntItems, "ntfs");
        NtSearch.TextChanged += (_, _) => ntView.Refresh();
        FatSearch.TextChanged += (_, _) => fatView.Refresh();
        NtFolders.Click += (_, _) => { ntFolders = true; ntView.Refresh(); };
        NtTypes.Click += (_, _) => { ntFolders = false; ntView.Refresh(); };
        FatFolders.Click += (_, _) => { fatFoldersMode = true; fatView.Refresh(); };
        FatTypes.Click += (_, _) => { fatFoldersMode = false; fatView.Refresh(); };
        ChainCheck.Click += async (_, _) => await RecoverChain(false);
        ChainSave.Click += async (_, _) => await RecoverChain(true);
        ToolVerify.Click += async (_, _) => await VerifySelected();
        Repair.Click += async (_, _) => await Inspect(true);
        RepairExport.Click += async (_, _) => await RepairExportFile();
        Reassemble.Click += async (_, _) => await ReassembleSelected();
        ImageDisk.Click += async (_, _) => await CloneDisk();
        Ext4Scan.Click += async (_, _) => await StartFsScan("ext4");
        ShowBad.Click += (_, _) => ShowPage(4);
        LightCard.Click += (_, _) => Theme(false);
        DarkCard.Click += (_, _) => Theme(true);
        ThreadsAuto.Click += (_, _) => SetThreads(0);
        Threads1.Click += (_, _) => SetThreads(1);
        Threads2.Click += (_, _) => SetThreads(2);
        Threads4.Click += (_, _) => SetThreads(4);
        Threads8.Click += (_, _) => SetThreads(8);
        SetThreads(0);
        SaveScan.Click += async (_, _) => await SaveScanSession();
        LoadScan.Click += async (_, _) => await LoadScanSession();
        NtTable.SelectionChanged += (_, _) => ShowFsPreview(NtTable.SelectedItem as Hit, NtPreview, NtPreviewStatus);
        FatTable.SelectionChanged += (_, _) => ShowFsPreview(FatTable.SelectedItem as Hit, FatPreview, FatPreviewStatus);
        Closing += (_, e) => { if (job != null) { closing = true; job.Cancel(); e.Cancel = true; } else { preview?.Cancel(); guard?.Dispose(); } };
    }

    void TableSpace(object sender, KeyEventArgs e)
    {
        if (e.Key != Key.Space || Table.SelectedItem is not Hit h || !h.CanSave) return;
        h.Chosen = !h.Chosen;
        e.Handled = true;
    }

    async Task RefreshDiskList()
    {
        DiskList.Children.Clear();
        disks.Clear();
        AdminNotice.Visibility = Visibility.Collapsed;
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
            (disks.Count == 0 && code != 0))
            ShowAccessDenied();
        Status.Text = disks.Count == 0 ? "Физик диск олдсонгүй." : $"{disks.Count} физик диск олдлоо.";
        Update();
    }

    Border DiskCard(DiskInfo disk)
    {
        var card = new Border
        {
            Background = (Brush)FindResource("Paper"),
            BorderBrush = (Brush)FindResource("Mist"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(14),
            Margin = new Thickness(0, 0, 0, 8),
            Cursor = Cursors.Hand,
            Tag = disk
        };
        var row = new DockPanel();
        var icon = new System.Windows.Shapes.Path
        {
            Data = disk.Icon, Width = 28, Height = 28, Stretch = Stretch.Uniform,
            Fill = (Brush)FindResource("Blue"), Margin = new Thickness(0, 0, 14, 0)
        };
        row.Children.Add(icon);
        var pick = new Button { Content = "Сонгох", MinWidth = 96 };
        DockPanel.SetDock(pick, Dock.Right);
        pick.Click += async (_, _) => await SelectPhysical(disk);
        row.Children.Add(pick);
        var text = new StackPanel();
        text.Children.Add(new TextBlock { Text = $"{disk.Title}   ·   {disk.Model}", FontWeight = FontWeights.SemiBold, FontSize = 15 });
        var meta = new WrapPanel { Margin = new Thickness(0, 6, 0, 0) };
        meta.Children.Add(Pill(disk.Capacity));
        meta.Children.Add(Pill(disk.SectorLabel));
        meta.Children.Add(Pill(disk.Letters));
        meta.Children.Add(Pill(disk.BusType));
        meta.Children.Add(Pill(disk.MediaKind));
        meta.Children.Add(HealthPill(disk));
        text.Children.Add(meta);
        row.Children.Add(text);
        card.Child = row;
        card.MouseLeftButtonUp += async (_, e) =>
        {
            if (e.OriginalSource is Button) return;
            await SelectPhysical(disk);
        };
        return card;
    }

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
        Note("Хайлт хадгалсан", "Дууссан", "ok");
    }

    async Task LoadScanSession()
    {
        var dlg = new OpenFileDialog { Filter = "Хайлтын бүртгэл|*.json" };
        if (dlg.ShowDialog() != true) return;
        var (code, stdout, stderr) = await Capture(["--load-session", dlg.FileName]);
        if (code != 0) { Status.Text = "Хадгалсан хайлтыг нээж чадсангүй. " + stderr; return; }
        ClearResults();
        ShowPage(1);
        foreach (var line in stdout.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
            Receive(line, null);
        ShowScanStage(1);
        Status.Text = $"{items.Count} илэрцийг хадгалсан хайлтаас нээлээ.";
        Note("Хадгалсан хайлт нээсэн", "Дууссан", "ok");
        Update();
    }

    void ShowFsPreview(Hit? hit, TextBlock body, TextBlock badge)
    {
        if (hit == null)
        {
            body.Text = "";
            badge.Text = "Шалгах боломжгүй";
            return;
        }
        badge.Text = hit.CanRecover ? "Хэсэгчилсэн" : "Шалгах боломжгүй";
        body.Text = $"{hit.Name}\n{hit.Kind}  ·  {hit.Size}\n{hit.Folder}\n\nБүртгэл олдсон. Экспортлохын өмнө гинжийг шалгана уу.";
    }

    void ShowAccessDenied()
    {
        AdminNotice.Visibility = Visibility.Visible;
        Elevate.Visibility = IsAdministrator() ? Visibility.Collapsed : Visibility.Visible;
        Elevate.IsEnabled = job == null;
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

    async Task ProbeDisk()
    {
        if (!ushort.TryParse(Disk.Text, out var number))
        {
            ProbeWhy.Text = "Дискний дугаарыг шалгана уу.";
            return;
        }
        ProbeWhy.Text = "";
        var (code, stdout, stderr) = await Capture(["--disk-info", number.ToString()]);
        Append(stdout);
        Append(stderr);
        if (code != 0)
        {
            Status.Text = stderr.Contains("Administrator") || stderr.Contains("Администратор") ? "Хандах эрх хүрэлцсэнгүй — Администратор эрхээр ажиллуулна уу" : "Диск шалгаж чадсангүй.";
            if (stderr.Contains("Administrator") || stderr.Contains("Администратор")) ShowAccessDenied();
            return;
        }
        var line = stdout.Split('\n', StringSplitOptions.RemoveEmptyEntries).FirstOrDefault(l => l.StartsWith("disk\t"));
        Status.Text = line == null ? "Дискний мэдээлэл ирлээ." : line.Replace('\t', ' ');
        Note($"Диск № {number} шалгасан", "Дууссан", "ok");
    }

    async Task ShowPartitionsForTypedDisk()
    {
        if (!ushort.TryParse(Disk.Text, out var number))
        {
            ProbeWhy.Text = "Хуваалт харахын тулд дискний дугаар оруулна уу.";
            return;
        }
        var disk = disks.FirstOrDefault(d => d.Number == number) ?? new DiskInfo
        {
            Number = number, DevicePath = $@"\\.\PhysicalDrive{number}", SizeBytes = 0, SectorBytes = 512,
            BusType = "Unknown", Removable = false, ReadOnly = false, Offline = false, Model = "Гараар сонгосон", DriveLetters = "-"
        };
        await SelectPhysical(disk);
        await LoadPartitions();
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
            ShowAccessDenied();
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

    void ResetSource()
    {
        guard?.Dispose();
        guard = null;
        source = null;
        sourceSize = 0;
        partitionIndex = -1;
        PartitionBox.ItemsSource = null;
        SourceBar.Visibility = Visibility.Collapsed;
        ClearResults();
        Status.Text = "Физик диск эсвэл дүрс файл сонгоно уу.";
        Update();
    }

    async Task LoadPartitions()
    {
        if (source == null) return;
        var (code, stdout, _) = await Capture(SourceArgs(["--partitions"], false));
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

    string[] SourceArgs(string[] command, bool allowPartition)
    {
        var args = new List<string>();
        if (allowPartition && partitionIndex >= 0)
        {
            args.Add("--partition");
            args.Add(partitionIndex.ToString());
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

    async Task StartDeepScan()
    {
        if (guard == null || source == null || job != null) return;
        ClearResults();
        ShowPage(1);
        ShowScanStage(0);
        ResetMap();
        progressKnown = false;
        readBytes = 0;
        Progress.IsIndeterminate = true;
        ProgressNote.Text = "Нийт явц тодорхойгүй үед хувь зохиохгүй. Уншсан мужийг зураглалд харуулна.";
        if (SmartCarve.IsChecked == true)
            await Run(EngineArgs(SourceArgs(["--smart-carve", sector.ToString()], true)));
        else
            await Run(EngineArgs(["--scan-resilient", sector.ToString(), source.Path]));
        Progress.IsIndeterminate = false;
        if (Progress.Value < 1000 && progressKnown) Progress.Value = 1000;
        if (!progressKnown && job == null) Progress.Value = 1000;
        Group(false);
        ShowScanStage(1);
        Update();
    }

    internal async Task StartScan(string cmd)
    {
        if (guard == null || source == null || job != null) return;
        ClearResults();
        if (cmd == "--scan-resilient")
        {
            ShowPage(1);
            ShowScanStage(0);
            ResetMap();
            await Run(EngineArgs(["--scan-resilient", sector.ToString(), source.Path]));
            ShowScanStage(1);
        }
        else if (cmd == "--deleted")
        {
            ShowPage(2);
            await Run(EngineArgs(SourceArgs(["--deleted"], true)));
        }
        else if (cmd == "--fat32-deleted")
        {
            ShowPage(3);
            await Run(EngineArgs(SourceArgs(["--fat32-deleted"], true)));
        }
        Group(cmd != "--scan-resilient");
        Update();
    }

    async Task StartFsScan(string kind)
    {
        if (guard == null || source == null || job != null) return;
        if (kind == "ntfs")
        {
            ntItems.Clear();
            ShowPage(2);
            await Run(EngineArgs(SourceArgs(["--deleted"], true)));
            NtCount.Text = $"{ntItems.Count} бүртгэл";
        }
        else if (kind == "fat")
        {
            fatItems.Clear();
            ShowPage(3);
            await Run(EngineArgs(SourceArgs(["--fat32-deleted"], true)));
            FatCount.Text = $"{fatItems.Count} бүртгэл";
        }
        else
        {
            ShowPage(4);
            await Run(EngineArgs(SourceArgs(["--ext4-deleted"], true)));
        }
        Update();
    }

    async Task RunJournal()
    {
        if (guard == null || source == null) return;
        ShowPage(5);
        await Run(SourceArgs(["--ntfs-journal"], true));
    }

    void ShowScanStage(int stage)
    {
        scanStage = stage;
        UpdateSteps();
        ScanLive.Visibility = stage == 0 ? Visibility.Visible : Visibility.Collapsed;
        ScanResults.Visibility = stage == 1 ? Visibility.Visible : Visibility.Collapsed;
        ScanDest.Visibility = stage == 2 ? Visibility.Visible : Visibility.Collapsed;
        ScanConfirm.Visibility = stage == 3 ? Visibility.Visible : Visibility.Collapsed;
        ScanSummary.Visibility = stage == 4 ? Visibility.Visible : Visibility.Collapsed;
        Update();
    }

    void OpenDestPicker()
    {
        if (selected == 0) return;
        LoadVolumes();
        DestCallout.Text = destLetter.Length == 2
            ? $"Файлыг {destLetter} дискний үндсэн хавтаст шинэ нэрээр хадгална. Өмнөх файлыг дарж бичихгүй."
            : "Хадгалах дискийг сонгоно уу. Эх дисктэй ижил физик дискийг сонгох боломжгүй.";
        ShowPage(1);
        ShowScanStage(2);
    }

    void LoadVolumes()
    {
        volumes.Clear();
        int? sourceDisk = source?.DiskNumber ?? (source != null ? DiskMap.NumberForPath(source.Path) : null);
        foreach (var drive in DriveInfo.GetDrives().Where(d => d.Name.Length >= 2))
        {
            var letter = drive.Name[..2];
            int? disk = DiskMap.NumberForLetter(letter);
            if (disk == null)
            {
                var match = disks.FirstOrDefault(d => d.DriveLetters.Contains(letter[0], StringComparison.OrdinalIgnoreCase));
                if (match != null) disk = match.Number;
            }
            bool same = sourceDisk != null && disk != null && sourceDisk == disk;
            bool unknown = disk == null || sourceDisk == null;
            bool sourceLetter = source?.Physical == false && source.Path.Length >= 2 && letter.Equals(source.Path[..2], StringComparison.OrdinalIgnoreCase);
            string status = same ? (sourceLetter ? "Эх диск" : "! Ижил диск")
                : unknown ? "! Тодорхойгүй" : "Сонгох боломжтой";
            volumes.Add(new VolumeInfo
            {
                Letter = letter,
                Label = drive.IsReady ? (string.IsNullOrWhiteSpace(drive.VolumeLabel) ? "Шошгогүй" : drive.VolumeLabel) : "Бэлэн биш",
                DiskNumber = disk,
                Status = status,
                Selectable = !same && !unknown && drive.IsReady
            });
        }
        Drive.ItemsSource = volumes.Where(v => v.Selectable).Select(v => v.Letter).ToArray();
    }

    ComboBox Drive { get; } = new();

    void PickVolume()
    {
        if (VolumeTable.SelectedItem is not VolumeInfo v) return;
        if (!v.Selectable)
        {
            destLetter = "";
            DestWhy.Text = v.Status.Contains("Ижил") || v.Status.Contains("Эх")
                ? "Эх дисктэй ижил физик диск рүү сэргээхгүй."
                : "Энэ дискний физик дугаарыг тогтоож чадсангүй.";
            Update();
            return;
        }
        destLetter = v.Letter;
        v = new VolumeInfo { Letter = v.Letter, Label = v.Label, DiskNumber = v.DiskNumber, Status = "✓ Сонгосон", Selectable = true };
        DestCallout.Text = $"Файлыг {destLetter} дискний үндсэн хавтаст шинэ нэрээр хадгална. Өмнөх файлыг дарж бичихгүй.";
        DestWhy.Text = "";
        Drive.SelectedItem = destLetter;
        Update();
    }

    void OpenConfirm()
    {
        if (destLetter.Length != 2) return;
        int hidden = items.Count(h => h.Chosen && !view.Contains(h));
        ConfirmTitle.Text = $"{selected} файлыг {destLetter} дискэнд сэргээх үү?";
        ConfirmSource.Text = "Эх үүсвэр    " + (source?.DisplayName ?? "");
        ConfirmDest.Text = "Хадгалах диск    " + destLetter;
        ConfirmSize.Text = "Нийт хэмжээ    " + FormatBytes(items.Where(h => h.Chosen).Sum(h => h.SizeBytes));
        HiddenWarn.Visibility = hidden > 0 ? Visibility.Visible : Visibility.Collapsed;
        HiddenWarnText.Text = $"! Сонгосон {hidden} файл одоогийн шүүлтэд харагдахгүй байна.";
        ConfirmGo.Content = $"{selected} файл сэргээх";
        ShowScanStage(3);
    }

    async Task RecoverSelected()
    {
        if (guard == null || source == null || destLetter.Length != 2 || selected == 0) return;
        saved = 0; failed = 0;
        await Run(["--export-batch", destLetter, source.Path], Selection());
        lastExportFolder = destLetter + "\\";
        long recoveredBytes = items.Where(h => h.State == "Хадгалсан").Sum(h => h.SizeBytes);
        CopiedCount.Text = $"{saved} файл хуулсан";
        PartialCount.Text = $"{Math.Max(failed, selected - saved)} файл дутуу";
        RecoverBannerTitle.Text = saved > 0 ? "Сэргээлт дууслаа" : "Сэргээлт дутуу дууслаа";
        RecoverBannerDetail.Text = $"{saved} файл сэргээлээ. Нийт хэмжээ {FormatBytes(recoveredBytes)}. Хадгалсан хавтас: {lastExportFolder}";
        ShowScanStage(4);
    }

    async Task RecoverFs(ObservableCollection<Hit> rows, string kind)
    {
        if (source == null || destLetter.Length != 2)
        {
            LoadVolumes();
            ShowPage(1);
            ShowScanStage(2);
            Status.Text = "Эхлээд хадгалах дискийг Гүн хайлтын алхмаар сонгоно уу.";
            return;
        }
        foreach (var h in rows.Where(x => x.Chosen && x.CanRecover).ToList())
        {
            string[] args = h.FsKind == "NTFS" ? SourceArgs(["--ntfs-recover", h.Record.ToString(), destLetter], true)
                : h.FsKind == "exFAT" ? SourceArgs(["--exfat-recover", h.Record.ToString(), destLetter], true)
                : h.FsKind == "ext4" ? SourceArgs(["--ext4-recover", h.Record.ToString(), destLetter], true)
                : SourceArgs(["--fat-chain", h.Entry.ToString(), destLetter], true);
            await Run(args);
        }
    }

    async Task RecoverChain(bool save)
    {
        var table = FatTable.SelectedItem as Hit ?? Table.SelectedItem as Hit;
        if (guard == null || source == null || table is not { Entry: >= 0 } item) return;
        var dest = "CHECK";
        if (save)
        {
            if (destLetter.Length != 2) { Status.Text = "Нэгтгэхийн тулд тусдаа хадгалах диск сонгоно уу."; return; }
            dest = destLetter;
        }
        int rc = await Run(SourceArgs(["--fat-chain", item.Entry.ToString(), dest], true));
        if (rc == 0)
        {
            item.State = save ? "Хадгалсан" : "Холбоос олдсон";
            item.Notify();
            Status.Text = save ? "Нэгтгэсэн файлыг хадгаллаа. Агуулгыг шалгана уу." : "Холбоос болон файлын урт таарлаа. Агуулга баталгаажаагүй.";
        }
        else Status.Text = "Нэгтгэж чадсангүй. Бүртгэл цэснээс шалгана уу.";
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
        _ => kind
    };

    async Task Inspect(bool repair)
    {
        var dlg = new OpenFileDialog { Filter = repair ? "Засварлах файл|*.jpeg;*.jpg;*.png;*.zip;*.docx;*.xlsx;*.pptx;*.pdf;*.sqlite;*.db;*.mp4;*.mov" : "Баримт|*.pdf;*.png;*.sqlite;*.db;*.mp4;*.mov;*.zip" };
        if (dlg.ShowDialog() != true) return;
        var kind = System.IO.Path.GetExtension(dlg.FileName).ToLowerInvariant() switch
        {
            ".jpg" or ".jpeg" => "jpeg", ".png" => "png", ".pdf" => "pdf", ".sqlite" or ".db" => "sqlite",
            ".mov" or ".mp4" => "video", ".docx" or ".xlsx" or ".pptx" or ".zip" => "zip", _ => ""
        };
        if (kind.Length != 0) { ShowPage(5); await Run([repair ? "--repair-preview" : "--diagnose", kind, dlg.FileName]); }
    }

    async Task RepairExportFile()
    {
        var dlg = new OpenFileDialog { Filter = "Засварлах файл|*.jpeg;*.jpg;*.png;*.zip;*.docx;*.xlsx;*.pptx;*.pdf;*.sqlite;*.db;*.mp4;*.mov" };
        if (dlg.ShowDialog() != true) return;
        if (destLetter.Length != 2) { Status.Text = "Засвар экспортод тусдаа хадгалах диск хэрэгтэй."; return; }
        var kind = System.IO.Path.GetExtension(dlg.FileName).ToLowerInvariant() switch
        {
            ".jpg" or ".jpeg" => "jpeg", ".png" => "png", ".pdf" => "pdf", ".sqlite" or ".db" => "sqlite",
            ".mov" => "mov", ".mp4" => "mp4", ".docx" => "docx", ".xlsx" => "xlsx", ".pptx" => "pptx", ".zip" => "zip", _ => ""
        };
        if (kind.Length == 0) return;
        ShowPage(5);
        await Run(["--repair-export", kind, dlg.FileName, destLetter]);
    }

    async Task ReassembleSelected()
    {
        if (source == null || Table.SelectedItem is not Hit h || !h.CanSave) return;
        ShowPage(5);
        await Run(["--reassemble", Canonical(h.Kind), h.Offset.ToString(), "CHECK", source.Path]);
    }

    async Task CloneDisk()
    {
        if (source == null) { Status.Text = "Хуулбарлахаас өмнө эх үүсвэр сонгоно уу."; return; }
        if (destLetter.Length != 2)
        {
            LoadVolumes();
            ShowPage(1);
            ShowScanStage(2);
            Status.Text = "Хуулбарыг хадгалах тусдаа диск сонгоно уу.";
            return;
        }
        var dest = System.IO.Path.Combine(destLetter + "\\", $"Rainy-clone-{DateTime.Now:yyyyMMddHHmmss}.img");
        var map = dest + ".map";
        ShowPage(5);
        await Run(EngineArgs(["--image-disk", source.Path, dest, "--mapfile", map, "--sector", sector.ToString()]));
    }

    async Task Describe()
    {
        preview?.Cancel(); Photo.Source = null; Hex.Text = ""; Detail.Text = ""; TextPreview.Text = ""; PreviewStatus.Text = "Шалгах боломжгүй"; PreviewError.Visibility = Visibility.Collapsed; PreviewLimit.Visibility = Visibility.Collapsed; Update();
        if (Table.SelectedItem is not Hit h || guard == null) return;
        Detail.Text = h.Name + "\n" + h.Kind + "   ·   " + h.Size + "\n\n" + h.Folder;
        if (!h.CanSave) { Detail.Text += "\n\nФайлын бүртгэл. Өгөгдлийн байрлал батлагдаагүй."; return; }
        Detail.Text += $"\n\nБайт хаяг   {h.Offset:N0}";
        var token = new CancellationTokenSource(TimeSpan.FromSeconds(6));
        preview = token;
        try
        {
            long previewLen = h.Kind is "JPEG" or "PNG" or "GIF" or "GIF87a" or "GIF89a" or "BMP" ? Math.Min(Math.Max(h.SizeBytes, 4096), 4L << 20) : 8192;
            if (previewLen <= 0) previewLen = 8192;
            var (code, stdout, _) = await Capture(["--preview", guard.Name, "--offset", h.Offset.ToString(), "--length", previewLen.ToString(), "--json"]);
            if (token.IsCancellationRequested) return;
            if (code == 0 && stdout.TrimStart().StartsWith("{"))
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
            if (p.ExitCode != 0)
            {
                PreviewError.Visibility = Visibility.Visible;
                PreviewLimit.Visibility = Visibility.Visible;
                Detail.Text += "\nЗургийг харуулж чадсангүй";
                return;
            }
            result.Position = 0;
            using var reader = new BinaryReader(result);
            int w = reader.ReadInt32(), height = reader.ReadInt32(), ow = reader.ReadInt32(), oh = reader.ReadInt32();
            if (w is < 1 or > 481 || height is < 1 or > 481 || result.Length != 16 + w * height * 4) return;
            Photo.Source = BitmapSource.Create(w, height, 96, 96, PixelFormats.Bgra32, null, reader.ReadBytes(w * height * 4), w * 4);
            Detail.Text += $"\n{ow} × {oh} px";
        }
        catch (Exception)
        {
            if (!token.IsCancellationRequested)
            {
                PreviewError.Visibility = Visibility.Visible;
                PreviewLimit.Visibility = Visibility.Visible;
                Detail.Text += "\nЗургийг харуулж чадсангүй";
            }
        }
        finally { if (preview == token) preview = null; token.Dispose(); }
    }

    void Theme(bool night)
    {
        dark = night;
        var keys = new[] { "Paper", "Ice", "Mist", "Blue", "BlueHover", "Ink", "Mute", "SoftBlue", "NavActive", "WarnBg", "WarnInk", "ErrBg", "ErrInk", "ReadOk", "ReadBad", "ReadWait", "Canvas" };
        var colors = dark
            ? new[] { "#0E1F38", "#152B4B", "#25416B", "#2F75FF", "#4C8AFF", "#FFFFFF", "#A9C0E0", "#1B3A66", "#1E3F70", "#3A2A12", "#F0C27A", "#3A1C24", "#F0A0AC", "#2F75FF", "#F0C27A", "#25416B", "#0E1F38" }
            : new[] { "#FFFFFF", "#F4F8FF", "#D5E3F6", "#1257DB", "#0F49B8", "#102746", "#506784", "#E8F0FE", "#E3EEFF", "#FFF3DB", "#894500", "#FFF0F2", "#AE243B", "#1257DB", "#D97706", "#D5E3F6", "#FFFFFF" };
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
        if (index == 1 && scanStage == 0 && job == null && items.Count > 0) ShowScanStage(1);
        if (index == 1 && items.Count == 0 && job == null && scanStage != 0) ShowScanStage(source == null ? 0 : 1);
        UpdateSteps();
        Guide.Text = $"Харагдац     {(dark ? "Бараан" : "Цайвар")}\nСекторын хэмжээ     {sector} байт\nЭх файл     Зөвхөн унших горим — эх дискэд өөрчлөлт оруулахгүй\nЗураг үзэх хязгаар     16 MiB, 24 мегапиксел";
        ToolsSource.Text = source == null ? "Эх үүсвэр сонгоогүй" : source.DisplayName;
        Update();
    }

    void Update()
    {
        bool idle = job == null;
        bool has = guard != null && source != null;
        Stop.IsEnabled = !idle;
        Open.IsEnabled = RefreshDisks.IsEnabled = Probe.IsEnabled = ShowParts.IsEnabled = idle;
        Scan.IsEnabled = idle && has;
        ScanWhy.Text = has ? "" : "Гүн хайлт хийхийн тулд эхлээд физик диск эсвэл дүрс файл сонгоно уу.";
        ProbeWhy.Text = idle ? ProbeWhy.Text : "Ажиллагаа дуустал хүлээнэ үү.";
        NtScan.IsEnabled = FatScan.IsEnabled = idle && has;
        NtWhy.Text = has ? "" : "Бүртгэл хайхын тулд эх үүсвэр сонгоно уу.";
        FatWhy.Text = NtWhy.Text;
        Export.IsEnabled = idle && selected > 0;
        ExportWhy.Text = selected == 0 ? "Сэргээхийн тулд дор хаяж нэг файл чагтална уу." : "";
        Verify.IsEnabled = ToolVerify.IsEnabled = idle && Table.SelectedItem is Hit { CanSave: true };
        DestNext.IsEnabled = destLetter.Length == 2;
        DestWhy.Text = destLetter.Length == 2 ? DestWhy.Text : (string.IsNullOrEmpty(DestWhy.Text) ? "Үргэлжлүүлэхийн тулд тусдаа диск сонгоно уу." : DestWhy.Text);
        bool chain = (FatTable.SelectedItem as Hit ?? Table.SelectedItem as Hit) is { Entry: >= 0 };
        ChainCheck.IsEnabled = idle && chain;
        ChainSave.IsEnabled = idle && chain && destLetter.Length == 2;
        NtRecover.IsEnabled = idle && ntItems.Any(h => h.Chosen);
        Table.IsEnabled = idle;
        Count.Text = $"Сонгосон {selected} / {FormatBytes(items.Where(h => h.Chosen).Sum(h => h.SizeBytes))}";
        FoundPill.Text = $"Олдсон илэрц  {items.Count}";
        ReadOkPill.Text = $"✓ {FormatBytes(readBytes)} уншсан";
        ReadBadPill.Text = $"! {bad} алдаатай";
        CapPill.Visibility = capped ? Visibility.Visible : Visibility.Collapsed;
        RefreshCategoryChips();
        UpdateSteps();
        NtCount.Text = $"{ntItems.Count} бүртгэл";
        FatCount.Text = $"{fatItems.Count} бүртгэл";
        ImageDisk.IsEnabled = idle && has;
        Repair.IsEnabled = RepairExport.IsEnabled = idle;
        Drive.SelectedItem = destLetter.Length == 2 ? destLetter : Drive.SelectedItem;
    }

    string Selection() => string.Join("\n", items.Where(h => h.Chosen).Select(h => Canonical(h.Kind) + " " + h.Offset));

    void Group(bool byFolder)
    {
        folders = byFolder; grouping = true;
        Mark(Folders, folders); Mark(Types, !folders);
        Groups.ItemsSource = new[] { "Бүгд" }.Concat(items.Select(h => folders ? h.Folder : h.Kind).Distinct().OrderBy(s => s)).ToList();
        Groups.SelectedIndex = 0; grouping = false; view.Refresh();
    }

    bool Match(object obj)
    {
        var h = (Hit)obj;
        if (Groups.SelectedIndex > 0 && (folders ? h.Folder : h.Kind) != (string)Groups.SelectedItem) return false;
        if (category != "Бүгд" && CategoryOf(h) != category) return false;
        if (intactOnly && !IsIntact(h)) return false;
        return (h.Name + " " + h.Folder + " " + h.Kind + " " + h.Offset).Contains(Search.Text.Trim(), StringComparison.OrdinalIgnoreCase);
    }

    static bool FsMatch(Hit h, string q, bool byFolder, string? group)
    {
        if (!string.IsNullOrEmpty(group) && group != "Бүгд" && (byFolder ? h.Folder : h.Kind) != group) return false;
        return (h.Name + " " + h.Folder + " " + h.Kind).Contains(q.Trim(), StringComparison.OrdinalIgnoreCase);
    }

    string? NtGroups() => null;
    string? FatGroups() => null;

    void ClearResults()
    {
        preview?.Cancel(); Photo.Source = null; Hex.Text = Detail.Text = "";
        items.Clear(); fatItems.Clear(); ntItems.Clear(); offsets.Clear(); selected = 0; bad = 0; capped = false; Search.Clear(); Group(false); Progress.Value = 0;
        badRegions.Clear();
        ResetMap();
    }

    void ResetMap()
    {
        foreach (var cell in mapCells) cell.SetResourceReference(Border.BackgroundProperty, "ReadWait");
        readBytes = 0;
        ReadWaitPill.Text = "… хүлээгдэж буй";
    }

    void PaintMap(long pos, long total)
    {
        if (total <= 0) return;
        int done = (int)Math.Clamp(pos * MapCount / total, 0, MapCount);
        for (int i = 0; i < done; i++)
            if (mapCells[i].Background != (Brush)FindResource("ReadBad"))
                mapCells[i].SetResourceReference(Border.BackgroundProperty, "ReadOk");
        ReadWaitPill.Text = done >= MapCount ? "✓ уншилт дууссан" : $"… {MapCount - done} хүлээгдэж буй";
    }

    void MarkBad(long start)
    {
        if (sourceSize <= 0) return;
        int i = (int)Math.Clamp(start * MapCount / sourceSize, 0, MapCount - 1);
        mapCells[i].SetResourceReference(Border.BackgroundProperty, "ReadBad");
    }

    void Append(string line)
    {
        if (string.IsNullOrWhiteSpace(line)) return;
        if (Log.Text.Length > 60000) Log.Clear();
        Log.AppendText(line + Environment.NewLine);
        logs.Add(new LogEntry { Event = line.Length > 180 ? line[..180] : line, Time = DateTime.Now.ToString("HH:mm:ss"), Status = "Мэдээлэл", Tone = "info" });
    }

    void Note(string ev, string status, string tone) =>
        logs.Add(new LogEntry { Event = ev, Time = DateTime.Now.ToString("HH:mm:ss"), Status = status, Tone = tone });

    void Add(Hit h, ObservableCollection<Hit>? target = null)
    {
        var list = target ?? items;
        if (list == items && items.Count >= MaxRows) { capped = true; return; }
        bool was = false;
        h.PropertyChanged += (_, _) =>
        {
            if (was != h.Chosen) selected += h.Chosen ? 1 : -1;
            was = h.Chosen;
            Update();
        };
        list.Add(h);
        if (list == fatItems) items.Add(h);
    }

    void Receive(string line, Hit? check)
    {
        var f = line.Split('\t');
        if (operation == "--deleted" && f.Length == 5 && f[0] is "exFAT" or "NTFS")
        {
            Add(new Hit
            {
                Name = f[3], Folder = f[2] == "?" ? "Зам тодорхойгүй" : f[2], Kind = string.IsNullOrEmpty(f[1]) ? f[0] : f[1],
                State = f[0], FsKind = f[0], Record = long.TryParse(f[4], out var rec) ? rec : -1
            }, ntItems);
            return;
        }
        if (operation == "--fat32-deleted" && f.Length == 6 && f[0] != "extension")
        {
            Add(new Hit
            {
                Name = f[2], Folder = f[1], Kind = f[0], Size = long.TryParse(f[3], out var len) ? FormatBytes(len) : "—",
                SizeBytes = len, State = "FAT32", FsKind = "FAT32",
                Entry = (f[0].ToUpperInvariant() is "JPG" or "JPE" or "PNG" or "ZIP" or "WAV" or "AVI") && long.TryParse(f[4], out var entry) ? entry : -1
            }, fatItems);
            return;
        }
        if (operation == "--ext4-deleted" && f.Length >= 6 && f[0] != "inode")
        {
            Append(line);
            return;
        }
        switch (f[0])
        {
            case "found" when f.Length >= 3:
                if (items.Count >= MaxRows) { capped = true; return; }
                if (kinds.Contains(f[2]) && long.TryParse(f[1], out var at) && offsets.Add(at))
                {
                    var hit = new Hit { Offset = at, Kind = f[2], Name = $"0x{at:X8}" };
                    if (f.Length >= 4 && long.TryParse(f[3], out var loadedSize) && loadedSize > 0)
                    {
                        hit.SizeBytes = loadedSize;
                        hit.Size = FormatBytes(loadedSize);
                    }
                    if (f.Length >= 5) hit.State = f[4];
                    Add(hit);
                }
                FoundPill.Text = $"Олдсон илэрц  {items.Count}";
                return;
            case "reassembled" when f.Length >= 4 && long.TryParse(f[1], out var start):
                if (kinds.Contains(f[2]) || f[2] is "JPEG" or "PNG" or "ZIP" or "PDF" or "MP4" or "MOV")
                {
                    if (offsets.Add(start))
                        Add(new Hit { Offset = start, Kind = f[2], Name = $"0x{start:X8}", Size = long.TryParse(f[4], out var n) ? FormatBytes(n) : "—", SizeBytes = n, State = f[3] });
                }
                break;
            case "bad" when f.Length >= 3 && long.TryParse(f[1], out var badAt) && long.TryParse(f[2], out var badLen):
                bad++;
                badRegions.Add(new BadRegion { Start = badAt, Length = badLen });
                MarkBad(badAt);
                break;
            case "size" when f.Length >= 2 && long.TryParse(f[1], out var sz):
                sourceSize = sz; progressKnown = true; Progress.IsIndeterminate = false;
                ProgressNote.Text = "Уншилтын явцыг бодит уншсан байтаар харуулна.";
                break;
            case "progress" when f.Length >= 3 && long.TryParse(f[1], out var pos) && long.TryParse(f[2], out var total) && total > 0:
                progressKnown = true; Progress.IsIndeterminate = false; readBytes = pos;
                Progress.Value = 1000.0 * pos / total;
                PaintMap(pos, total);
                Status.Text = $"Хайж байна   {Progress.Value / 10:F1}%   /   {items.Count} файл   /   Уншаагүй {bad}";
                Update();
                return;
            case "exported-candidate" when operation == "--export-batch" && f.Length == 4:
                saved++;
                var stem = System.IO.Path.GetFileNameWithoutExtension(f[1]);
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
                    items.FirstOrDefault(h => h.Offset == failedAt && h.Kind == f[2]) is Hit fail)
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
            case "disk" when f.Length == 6:
                line = $"Диск №{f[1]}   /   {f[2]} B   /   Сектор {f[3]} B   /   Офлайн {f[4]}   /   Зөвхөн унших {f[5]}";
                break;
        }
        if (line.StartsWith("{", StringComparison.Ordinal) && line.Contains("\"event\":\"progress\"", StringComparison.Ordinal))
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
            JsonElement pct = default;
            bool known = total > 0 && root.TryGetProperty("percent", out pct) && pct.ValueKind == JsonValueKind.Number;
            if (known)
            {
                progressKnown = true;
                Progress.IsIndeterminate = false;
                Progress.Value = Math.Clamp(pct.GetDouble() * 10.0, 0, 1000);
                PaintMap(scanned, total);
                sourceSize = total;
            }
            else
            {
                Progress.IsIndeterminate = true;
            }
            string eta = "тодорхойгүй";
            if (known && root.TryGetProperty("eta_seconds", out var etaEl) && etaEl.ValueKind == JsonValueKind.Number)
                eta = $"{Math.Max(0, etaEl.GetDouble()):0} сек";
            LiveStats.Text = known
                ? $"{FormatBytes(scanned)} / {FormatBytes(total)}   ·   {rate:0.00} MB/s   ·   {found} илэрц   ·   үлдсэн {eta}"
                : $"{FormatBytes(scanned)} уншсан   ·   {rate:0.00} MB/s   ·   {found} илэрц   ·   нийт хэмжээ тодорхойгүй";
            ProgressNote.Text = known
                ? "Явцыг хөдөлгүүрийн бодит уншилтаар харуулна."
                : "Нийт хэмжээ тодорхойгүй тул хувь харуулахгүй. Уншсан байт, хурд, олдсон тоог харуулна.";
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
            StartInfo = new ProcessStartInfo(System.IO.Path.Combine(AppContext.BaseDirectory, "rainy-recover.exe"))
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

    internal async Task<int> Run(string[] args, string? input = null, Hit? check = null)
    {
        if (job != null) return -1;
        using var cancel = new CancellationTokenSource();
        job = cancel;
        operation = args.FirstOrDefault(a => a.StartsWith("--", StringComparison.Ordinal) && a is not ("--progress-jsonl" or "--threads" or "--partition" or "--volume-offset" or "--volume-length")) ?? args[0];
        Update(); Status.Text = "Ажиллаж байна…"; Append("› " + string.Join(" ", args));
        using var p = new Process
        {
            StartInfo = new ProcessStartInfo(System.IO.Path.Combine(AppContext.BaseDirectory, "rainy-recover.exe"))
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
                var rows = new List<string>(128);
                async Task Flush()
                {
                    if (rows.Count == 0) return;
                    await Dispatcher.InvokeAsync(() => { foreach (var row in rows) Receive(row, check); });
                    rows.Clear();
                }
                while (await reader.ReadLineAsync().ConfigureAwait(false) is string row)
                {
                    if (row.StartsWith("found\t", StringComparison.Ordinal))
                    {
                        var parts = row.Split('\t');
                        if (parts.Length < 3 || !kinds.Contains(parts[2])) continue;
                    }
                    if ((row.StartsWith("progress\t", StringComparison.Ordinal) || row.Contains("\"event\":\"progress\"", StringComparison.Ordinal)) && errors)
                    {
                        rows.Add(row);
                        await Flush();
                        continue;
                    }
                    rows.Add(row);
                    if (errors || rows.Count >= 128 || input != null) await Flush();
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
            else if (p.ExitCode != 0) Status.Text = "Алдаа гарлаа. Бүртгэл цэснээс шалгана уу. " + (input != null ? $"Хадгалсан {saved}" : "");
            else if (input != null) Status.Text = $"Хадгалсан {saved} файл";
            else if (operation is "--scan-resilient" or "--deleted" or "--fat32-deleted" or "--smart-carve")
            {
                if (progressKnown) Progress.Value = 1000;
                else Progress.Value = 1000;
                Status.Text = $"{(bad == 0 ? "Хайлт дууслаа" : "Хэсэгчлэн дууслаа")}   ·   {items.Count} илэрц   ·   Уншаагүй {bad}" + (capped ? "   ·   4 096 илэрц харууллаа" : "");
            }
            else Status.Text = check != null ? "Байршил, уртыг шалгалаа. Агуулга бүрэн эсэхийг батлаагүй." : "Шалгалт дууслаа";
            Note(operation ?? "ажиллагаа", p.ExitCode == 0 ? "Дууссан" : "Алдаа", p.ExitCode == 0 ? "ok" : "err");
            return p.ExitCode;
        }
        catch (Exception e) { Terminate(p); Append(e.Message); Status.Text = "Ажиллагаа дууссангүй"; return -1; }
        finally { job = null; Progress.IsIndeterminate = false; Update(); if (closing) _ = Dispatcher.InvokeAsync(Close); }
    }

    static void Mark(Button b, bool on)
    {
        b.SetResourceReference(BackgroundProperty, on ? "NavActive" : "Ice");
        b.SetResourceReference(ForegroundProperty, on ? "Blue" : "Ink");
    }

    void BuildCategoryChips()
    {
        CategoryBar.Children.Clear();
        foreach (var name in new[] { "Бүгд", "Зураг", "Видео", "Баримт", "Архив", "Устгасан" })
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
            int count = name == "Бүгд" ? items.Count : items.Count(h => CategoryOf(h) == name);
            var line = new StackPanel { Orientation = Orientation.Horizontal };
            var icon = new System.Windows.Shapes.Path
            {
                Data = name switch
                {
                    "Зураг" => Icons.Photo,
                    "Видео" => Icons.Video,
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

    static string CategoryOf(Hit h)
    {
        if (!string.IsNullOrEmpty(h.FsKind) || h.CanRecover) return "Устгасан";
        var k = h.Kind.ToUpperInvariant();
        if (k is "JPEG" or "JPG" or "JPE" or "PNG" or "GIF" or "GIF87A" or "GIF89A" or "BMP" or "TIFF" or "TIFF-LE" or "TIFF-BE" or "WEBP" or "CR2" or "CR3" or "NEF" or "ARW" or "DNG" or "RAF") return "Зураг";
        if (k is "MP4" or "MOV" or "AVI" or "MKV" or "WEBM" or "EBML" or "M4V" or "MP4-ISOM" or "MP4-MP42" or "MP4-MP41" or "WAV" or "MP3" or "FLAC" or "M4A") return "Видео";
        if (k is "PDF" or "DOCX" or "XLSX" or "PPTX" or "SQLITE") return "Баримт";
        if (k is "ZIP" or "7Z" or "RAR" or "RAR4" or "RAR5") return "Архив";
        return "Бүгд";
    }

    static bool IsIntact(Hit h) => h.SizeBytes > 0 || h.State is "Шалгасан" or "Бүрэн" or "Хадгалсан";

    void UpdateSteps()
    {
        int step = page == 0 ? 1 : page == 1 && scanStage >= 2 ? 3 : 2;
        void Paint(Border border, TextBlock text, bool on)
        {
            border.Background = on ? (Brush)FindResource("NavActive") : Brushes.Transparent;
            text.Foreground = on ? (Brush)FindResource("Blue") : (Brush)FindResource("Mute");
        }
        Paint(Step1, Step1Text, step == 1);
        Paint(Step2, Step2Text, step == 2);
        Paint(Step3, Step3Text, step == 3);
    }

    void OpenRecoveredFolder()
    {
        if (string.IsNullOrWhiteSpace(lastExportFolder))
        {
            Status.Text = "Сэргээсэн хавтас олдсонгүй.";
            return;
        }
        try
        {
            Process.Start(new ProcessStartInfo("explorer.exe", lastExportFolder) { UseShellExecute = true });
        }
        catch (Exception e)
        {
            Status.Text = "Хавтас нээж чадсангүй. " + e.Message;
        }
    }

    internal async Task Smoke()
    {
        var path = System.IO.Path.Combine(System.IO.Path.GetTempPath(), Guid.NewGuid() + ".img");
        try
        {
            byte[] jpeg = [1, 255, 216, 255, 192, 0, 11, 8, 0, 1, 0, 1, 1, 1, 17, 0, 255, 218, 0, 8, 1, 1, 0, 0, 63, 0, 42, 255, 217];
            File.WriteAllBytes(path, jpeg.Concat(jpeg).ToArray());
            SelectImage(path);
            await StartScan("--scan-resilient");
            if (items.Count != 2 || Progress.Value != 1000) throw new Exception("scan " + Log.Text);
            if (Menu.Children.Count != 7) throw new Exception("sidebar");
            Search.Text = "0x00000001";
            if (view.Cast<Hit>().Count() != 1) throw new Exception("filter");
            Search.Clear(); Group(true); Group(false); Theme(true);
            if (!dark) throw new Exception("theme");
            if (await Run(["--verify", "JPEG", "1", path], null, items[0]) != 0 || items[0].Size != "28 B") throw new Exception("verify " + Log.Text);
            items[0].Chosen = items[1].Chosen = true;
            destLetter = path[..2];
            Drive.SelectedItem = destLetter;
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
            fatItems.Clear();
            operation = "--fat32-deleted";
            Receive("JPG\t/DCIM/\t?HOTO.JPG\t600\t630784\t8", null);
            FatTable.SelectedItem = fatItems.Single();
            Table.SelectedItem = items.Single();
            Update();
            if (!ChainCheck.IsEnabled || fatItems[0].Entry != 630784 || fatItems[0].CanSave) throw new Exception("FAT32 UI");
            Theme(false);
            ShowPage(4); ShowPage(5); ShowPage(6); ShowPage(0);
            if (dark || Home.Visibility != Visibility.Visible) throw new Exception("navigation failed");
            if (Menu.Children.Count != 7) throw new Exception("sidebar");
        }
        finally { guard?.Dispose(); guard = null; File.Delete(path); }
    }
}

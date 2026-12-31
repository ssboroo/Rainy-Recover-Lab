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
    readonly Dictionary<long,Hit> byOffset = new();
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
    int sector = 512, bad, saved, page, failed, partitionIndex = -1, threads;
    string category = "Бүгд";
    string lastExportFolder = "";
    string lastError = "";
    bool capped;
    const int MaxRows = 25000;
    string? operation;
    string destLetter = "";
    bool refreshing, recovering;
    CancellationTokenSource? sequence;
    bool Idle => job == null && sequence == null && !refreshing && !recovering;
    int selected => chosen.Count;
    void CancelWork() { sequence?.Cancel(); job?.Cancel(); }

    public static string FormatBytes(long n) =>
        n >= 1L << 40 ? $"{n / (double)(1L << 40):N2} TiB" :
        n >= 1L << 30 ? $"{n / (double)(1L << 30):N2} GiB" :
        n >= 1L << 20 ? $"{n / (double)(1L << 20):N2} MiB" :
        n >= 1024 ? $"{n / 1024.0:N1} KiB" : $"{n:N0} B";

    public Studio() : this(false) { }

    public Studio(bool smoke)
    {
        smokeMode = smoke;
        InitializeComponent();
        pages = [Home, ResultsPage, Tools, Settings];
        view = CollectionViewSource.GetDefaultView(items);
        Table.ItemsSource = view;
        LogTable.ItemsSource = logs;
        BadTable.ItemsSource = badRegions;
        view.Filter = Match;
        BuildNav();
        Wire();
        WireResults();
        ClearResults();
        Theme(false);
        if (!smokeMode)
            Loaded += async (_, _) => await RefreshSources();
        else
            Loaded += (_, _) => ShowAdminBanner();
    }

    void Wire()
    {
        RefreshDisks.Click += async (_, _) => await RefreshSources();
        Elevate.Click += (_, _) => RelaunchAdministrator();
        Open.Click += async (_, _) =>
        {
            var d = new OpenFileDialog { Filter = "Дискний дүрс|*.img;*.raw;*.dd|Бүх файл|*.*" };
            if (d.ShowDialog() == true) try { SelectImage(d.FileName); await StartFastScan(); } catch (Exception e) { Status.Text = Explain(e.Message); }
        };
        OpenSample.Visibility = File.Exists(SamplePath) ? Visibility.Visible : Visibility.Collapsed;
        OpenSample.Click += async (_, _) =>
        {
            try { await LoadDeletedSample(); }
            catch (Exception e) { Status.Text = Explain(e.Message); }
        };
        DeepScan.Click += async (_, _) => await StartDeepScan();
        Stop.Click += (_, _) => CancelWork();
        FlipTheme.Click += (_, _) => Theme(!dark);
        VolumeList.SizeChanged += (_, _) => ResizeVolumes();
        OpenRecovered.Click += (_, _) => OpenRecoveredFolder();
        Verify.Click += async (_, _) => await VerifySelected();
        Export.Click += async (_, _) => await RecoverSelected();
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
        SetSector(512);
        Closing += (_, e) => { if (job != null || sequence != null) { closing = true; CancelWork(); e.Cancel = true; } else { preview?.Cancel(); guard?.Dispose(); EngineHost.Cleanup(); } };
    }

    void TableSpace(object sender, KeyEventArgs e)
    {
        if (recovering || e.Key != Key.Space || ((System.Windows.Controls.Primitives.Selector)sender).SelectedItem is not Hit h || !h.CanSelect) return;
        h.Chosen = !h.Chosen;
        e.Handled = true;
    }

    async Task RefreshSources()
    {
        if (!Idle) return;
        refreshing = true;
        HealthBanner.Visibility = Visibility.Collapsed;
        Status.Text = "Холбогдсон дискүүдийг шалгаж байна…";
        Update();
        try
        {
            ShowAdminBanner();
            await RefreshDiskList();
        }
        catch (Exception e) { Status.Text = Explain(e.Message); }
        finally { refreshing = false; Update(); }
    }

    void ShowAdminBanner()
    {
        bool admin = IsAdministrator();
        AdminNotice.Visibility = admin ? Visibility.Collapsed : Visibility.Visible;
        Elevate.Visibility = admin ? Visibility.Collapsed : Visibility.Visible;
        Elevate.IsEnabled = Idle;
    }

    void LoadLogicalDrives()
    {
        VolumeList.Children.Clear();
        volumes.Clear();
        foreach (var drive in DriveInfo.GetDrives().Where(d => d.Name.Length >= 2))
        {
            if (drive.DriveType is DriveType.CDRom or DriveType.NoRootDirectory or DriveType.Network) continue;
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
        ResizeVolumes();
        VolumeCount.Text = $"({volumes.Count})";
        VolumeEmpty.Visibility = volumes.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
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
            if (!disk.Offline && disk.Model != "access_denied") _ = FillHealth(disk);
        }
        DiskEmpty.Visibility = disks.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        if (stderr.Contains("Administrator", StringComparison.OrdinalIgnoreCase) ||
            stderr.Contains("access_denied", StringComparison.OrdinalIgnoreCase) ||
            stderr.Contains("эрх", StringComparison.OrdinalIgnoreCase) ||
            disks.Any(d => d.Model == "access_denied") ||
            (disks.Count == 0 && code != 0) ||
            !IsAdministrator())
            ShowAdminBanner();
        LoadLogicalDrives();
        Status.Text = volumes.Count == 0 && disks.Count == 0
            ? "Диск олдсонгүй. Администратор эрхээр нээгээд шинэчилнэ үү."
            : $"{volumes.Count} логик диск, {disks.Count} физик диск олдлоо.";
        Update();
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
                var idx = disks.IndexOf(disk);
                if (idx < 0) return;
                if (idx < DiskList.Children.Count)
                {
                    DiskList.Children.RemoveAt(idx);
                    DiskList.Children.Insert(idx, DiskCard(disk));
                }
                if (disk.HealthStatus is "warning" or "critical")
                {
                    HealthBanner.Visibility = Visibility.Visible;
                    HealthBannerText.Text = disk.Title + " · " + (string.IsNullOrWhiteSpace(rec)
                        ? "Дискний эрүүл мэнд муу байна. Эхлээд «Диск хуулбарлах» ашиглана уу."
                        : rec);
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

    bool SelectLogical(LogicalDrive drive)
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
                SectorBytes = disks.FirstOrDefault(d => d.Number == drive.DiskNumber)?.SectorBytes ?? 512,
                MediaKind = drive.MediaKind,
                FileSystem = drive.FileSystem
            });
        }
        catch (Exception e)
        {
            ShowAdminBanner();
            Status.Text = "Хандах эрх хүрэлцсэнгүй — Администратор эрхээр ажиллуулна уу. " + e.Message;
            Note("Логик диск нээх", "Хориглосон", "err");
            return false;
        }
        return true;
    }

    bool SelectPhysical(DiskInfo disk)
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
            return true;
        }
        catch (Exception e)
        {
            ShowAdminBanner();
            Status.Text = "Хандах эрх хүрэлцсэнгүй — Администратор эрхээр ажиллуулна уу";
            Note("Физик диск нээх", "Хориглосон", "err");
            Append(e.Message);
            return false;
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
        PartitionBox.ItemsSource = null;
        partitionIndex = -1;
        SetSector(state.SectorBytes);
        ClearResults();
        SourceBar.Visibility = Visibility.Visible;
        SourceName.Text = state.DisplayName;
        SourceCap.Text = FormatBytes(state.SizeBytes);
        SourceIcon.Data = state.Icon;
        Status.Text = "Зөвхөн унших горим — эх дискэд өөрчлөлт оруулахгүй";
        Note("Эх үүсвэр сонгосон", "Бэлэн", "ok");
        Update();
    }

    async Task<List<PartitionInfo>> LoadPartitions()
    {
        if (source == null) return [];
        var (code, stdout, _) = await Capture(["--partitions", source.Path], sequence?.Token ?? default);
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
        return list;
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

    static string SamplePath => Path.Combine(AppContext.BaseDirectory, "Rainy-Sample.img");

    async Task LoadDeletedSample()
    {
        if (!Idle || !File.Exists(SamplePath)) return;
        SelectImage(SamplePath);
        var sample = source;
        await StartFastScan();
        if (!Idle || source != sample) return;
        var photo = items.FirstOrDefault(h => h.FsKind == "FAT32" && h.Kind == "PNG" &&
            h.Name.EndsWith("AINY.PNG", StringComparison.OrdinalIgnoreCase) && h.CanRecover);
        if (photo == null) { Status.Text = "Туршилтын дүрсээс зураг олдсонгүй."; return; }
        Table.SelectedItem = photo;
        await VerifySelected();
        if (!Idle || source != sample || !photo.CheckedExtent) return;
        photo.Chosen = true;
        Status.Text = "Туршилтын дүрсээс устгасан PNG олдлоо. «Сэргээх» дарж өөр физик диск дээр хадгална уу.";
    }

    async Task StartFastScan()
    {
        if (!Idle || source == null || guard == null) return;
        using var cancel = new CancellationTokenSource();
        sequence = cancel;
        ShowPage(1);
        Progress.IsIndeterminate = true;
        Status.Text = "Файлын системийг шалгаж байна…";
        bool incomplete = false;
        try
        {
            if (source.LogicalVolume)
            {
                incomplete = await ScanVolumeFilesystem(source.FileSystem, -1) != 0;
            }
            else
            {
                var parts = await LoadPartitions();
                foreach (var part in parts.Skip(parts.Count > 1 ? 1 : 0))
                {
                    if (cancel.IsCancellationRequested) break;
                    partitionIndex = part.Index;
                    Status.Text = $"{part.Label}   ·   Шалгаж байна…";
                    var kind = await DetectFilesystem(part.Index);
                    if (cancel.IsCancellationRequested) break;
                    if (kind != null && await ScanVolumeFilesystem(kind, part.Index) != 0) incomplete = true;
                }
            }
            if (cancel.IsCancellationRequested)
            {
                Status.Text = "Хайлт зогссон. Үр дүн дутуу байна.";
                return;
            }
            if (!incomplete) Progress.Value = 1000;
            DeepHint.Visibility = items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            DeepScan.Style = (Style)FindResource(items.Count == 0 ? (object)"Primary" : typeof(Button));
            Status.Text = incomplete ? "Хайлт дутуу дууслаа. Тохиргоо хэсгээс бүртгэлийг шалгана уу."
                : $"Хурдан хайлт дууслаа   ·   {items.Count:N0} файл";
        }
        catch (Exception e) { Status.Text = Explain(e.Message); }
        finally
        {
            partitionIndex = -1;
            Progress.IsIndeterminate = false;
            sequence = null;
            Update();
            if (closing) _ = Dispatcher.InvokeAsync(Close);
        }
    }

    async Task<string?> DetectFilesystem(int part)
    {
        if (source == null) return null;
        var args = part >= 0 ? new[] { "--partition", part.ToString(), "--geometry", source.Path } : new[] { "--geometry", source.Path };
        var (code, stdout, _) = await Capture(args, sequence?.Token ?? default);
        if (code != 0) return null;
        bool some(string prefix) => stdout.Split('\n').Any(l => l.StartsWith(prefix + " Some", StringComparison.Ordinal));
        if (some("NTFS") || some("exFAT")) return "NTFS";
        if (some("FAT32")) return "FAT32";
        if (some("ext4")) return "ext4";
        return null;
    }

    async Task<int> ScanVolumeFilesystem(string fs, int part)
    {
        var hint = fs.ToUpperInvariant();
        if (hint.Contains("FAT32") || hint == "FAT")
            return await Run(EngineArgs(SourceArgs(["--fat32-deleted"], part >= 0, part)));
        else if (hint.Contains("EXT"))
            return await Run(EngineArgs(SourceArgs(["--ext4-deleted"], part >= 0, part)));
        else if (hint.Contains("NTFS") || hint.Contains("EXFAT"))
            return await Run(EngineArgs(SourceArgs(["--deleted"], part >= 0, part)));
        else
        {
            var detected = await DetectFilesystem(part);
            return detected != null ? await ScanVolumeFilesystem(detected, part) : -1;
        }
    }

    async Task StartDeepScan()
    {
        if (guard == null || source == null || !Idle) return;
        ShowPage(1);
        DeepHint.Visibility = Visibility.Collapsed;
        Progress.IsIndeterminate = true;
        Progress.Value = 0;
        RecoverBanner.Visibility = Visibility.Collapsed;
        if (SmartCarve.IsChecked == true)
            await Run(EngineArgs(["--smart-carve", sector.ToString(), source.Path]));
        else
            await Run(EngineArgs(["--scan-resilient", sector.ToString(), source.Path]));
        Progress.IsIndeterminate = false;
        Update();
    }

    internal async Task StartScan(string cmd)
    {
        if (guard == null || source == null || !Idle) return;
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

    ExportReceipts receipts = new();

    async Task RecoverSelected()
    {
        if (!Idle || guard == null || source == null || selected == 0) return;
        var targets = items.Where(h => h.Chosen).ToArray();
        int hidden = targets.Length - view.Cast<Hit>().Count(h => h.Chosen);
        if (hidden > 0 && MessageBox.Show($"Сонгосон {targets.Length} файлаас {hidden} нь шүүлтүүрт харагдахгүй байна. Бүгдийг сэргээх үү?",
            Title, MessageBoxButton.YesNo, MessageBoxImage.Question, MessageBoxResult.No) != MessageBoxResult.Yes) return;
        var dlg = new OpenFolderDialog { Title = "Эх дискээс тусдаа диск эсвэл USB дээр хавтас сонгоно уу" };
        if (dlg.ShowDialog() != true) return;
        var destination = dlg.FolderName;
        if (!DestinationSafe(destination, out var why))
        {
            Status.Text = why;
            MessageBox.Show(why, Title, MessageBoxButton.OK, MessageBoxImage.Warning);
            return;
        }
        destLetter = destination[..2];
        preview?.Cancel();
        saved = failed = 0;
        receipts = new ExportReceipts();
        using var cancel = new CancellationTokenSource();
        sequence = cancel;
        recovering = true;
        RecoverBanner.Visibility = Visibility.Collapsed;
        Update();
        try
        {
            foreach (var chunk in targets.Where(h => h.CanSave && !h.IsFragmented).Chunk(4096))
            {
                if (cancel.IsCancellationRequested) break;
                string payload = string.Join("\n", chunk.Select(h => Canonical(h.Kind) + " " + h.Offset));
                int rc = await Run(["--export-batch", destLetter, source.Path], payload);
                if (rc != 0 && chunk.Any(h => h.Chosen && h.State is not ("Файл байна" or "Бүтэц дутуу")))
                {
                    cancel.Cancel();
                    break;
                }
            }
            foreach (var h in targets.Where(x => x.CanRecover || x.IsFragmented))
            {
                if (cancel.IsCancellationRequested) break;
                var args = RecoveryArgs(h, destLetter);
                int before = receipts.Count;
                int rc = await Run(args);
                if (rc == 0 && receipts.Count == before + 1)
                {
                    h.State = "Хадгалсан";
                    h.Chosen = false;
                    saved++;
                }
                else if (!cancel.IsCancellationRequested) { h.State = "Хадгалаагүй"; h.Notify(); failed++; }
            }
            int placed = 0;
            try { placed = receipts.PlaceIn(destination); }
            catch (Exception e) { Append(e.Message); }
            int remaining = targets.Count(h => h.Chosen);
            bool complete = remaining == 0 && placed == saved;
            var root = destLetter + "\\";
            lastExportFolder = placed > 0 ? destination : root;
            OpenRecovered.Visibility = saved > 0 ? Visibility.Visible : Visibility.Collapsed;
            RecoverBanner.Visibility = Visibility.Visible;
            RecoverBanner.SetResourceReference(Border.BackgroundProperty, complete ? "OkBg" : "WarnBg");
            RecoverBannerTitle.SetResourceReference(ForegroundProperty, complete ? "OkInk" : "WarnInk");
            RecoverBannerDetail.SetResourceReference(ForegroundProperty, complete ? "OkInk" : "WarnInk");
            RecoverBannerTitle.Text = cancel.IsCancellationRequested ? "Сэргээлт зогссон" : complete ? "Сэргээлт дууслаа" : "Сэргээлтийн тайлан";
            RecoverBannerDetail.Text = $"Хавтаст хадгалсан {placed}   ·   Алдаа {failed}   ·   Үлдсэн {remaining}"
                + (placed > 0 ? $"   ·   {destination}" : "")
                + (saved > placed ? $"\n{saved - placed} файл {root} дээр байна. Өмнөх файлуудыг дарж бичээгүй." : "");
            Status.Text = RecoverBannerDetail.Text;
            ShowPage(1);
        }
        finally
        {
            recovering = false;
            sequence = null;
            Update();
            if (closing) _ = Dispatcher.InvokeAsync(Close);
        }
    }

    bool DestinationSafe(string folder, out string why)
    {
        why = "";
        if (!ExportReceipts.LocalFolder(folder))
        {
            why = "Дотоод диск эсвэл USB дээрх холбоосгүй хавтас сонгоно уу.";
            return false;
        }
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

    string[] RecoveryArgs(Hit h, string destination)
    {
        if (h.IsFragmented)
            return ["--fragments", Canonical(h.Kind), h.FragmentMap, destination, source!.Path];
        string command = h.FsKind switch
        {
            "NTFS" => "--ntfs-recover", "exFAT" => "--exfat-recover",
            "ext4" => "--ext4-recover", "FAT32" => "--fat-chain",
            _ => throw new InvalidDataException("Файлын систем тодорхойгүй байна.")
        };
        long id = h.FsKind == "FAT32" ? h.Entry : h.Record;
        return SourceArgs([command, id.ToString(), destination], h.Partition >= 0, h.Partition);
    }

    async Task VerifySelected()
    {
        var h = Table.SelectedItem as Hit;
        if (!Idle || guard == null || source == null || h == null || !h.CanSelect) return;
        h.CheckedExtent = false;
        h.Integrity = "";
        preview?.Cancel();
        string[] args = h.IsFragmented || h.CanRecover
            ? RecoveryArgs(h, "CHECK")
            : ["--verify", Canonical(h.Kind), h.Offset.ToString(), source.Path];
        int rc = await Run(args, null, h);
        if (rc != 0 || !h.CheckedExtent)
        {
            h.State = h.Integrity == "allocated" ? "Давхцалтай" : "Батлаагүй";
            h.CheckedExtent = false;
        }
        if (rc == 0 && h.CanRecover)
            Status.Text = h.CheckedExtent ? "Өгөгдлийг уншлаа. Эх агуулга өөрчлөгдсөн эсэхийг батлах боломжгүй." :
                "Өгөгдлийг бүрэн батлах боломжгүй. Файлын мэдээллийг шалгана уу.";
        h.Notify();
        if (intactOnly) ApplyFilters();
        if (Table.SelectedItem == h) await Describe();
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
        if (!Idle || source == null || Table.SelectedItem is not Hit h || !h.CanSave || !CanReassemble(h.Kind)) return;
        int rc = await Run(["--reassemble", Canonical(h.Kind), h.Offset.ToString(), "CHECK", source.Path]);
        if (rc == 0)
        {
            ShowPage(1);
            if (intactOnly) ApplyFilters();
            Status.Text = h.IsFragmented ? "Хэсгүүдийг холбоод бүтцийг шалгалаа. Файлаа сонгон сэргээнэ үү." :
                "Файл залгаа байрлалтай байна.";
        }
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
        preview?.Cancel();
        Photo.Source = null;
        PreviewIcon.Visibility = Visibility.Visible;
        PreviewIcon.Data = Icons.File;
        HexBox.Visibility = Visibility.Collapsed;
        Hex.Text = Detail.Text = TextPreview.Text = PreviewName.Text = "";
        PreviewStatus.Text = "Жагсаалтаас файл сонгоно уу.";
        Update();
        if (Table.SelectedItem is not Hit h || guard == null) return;
        PreviewName.Text = h.Name;
        PreviewIcon.Data = h.Icon;
        PreviewStatus.Text = h.State;
        Detail.Text = $"{h.Kind}   ·   {h.Size}\n\nАнхны зам\n{h.Folder}";
        if (h.FsKind != "") Detail.Text += $"\n\n{h.FsKind}   ·   № {h.OffsetText}";
        if (h.Partition >= 0) Detail.Text += $"\nХуваалт {h.Partition}";
        if (!h.HasOffset)
        {
            Detail.Text += "\n\n" + (h.Integrity switch
            {
                "allocated" => "Зарим хэсгийг дахин ашиглаж байна. Өөр файлын өгөгдөл орсон байж болно.",
                "resident" => "Файлын бүртгэлээс агуулгыг уншлаа.",
                "free" => "Өгөгдлийг уншлаа. Секторууд чөлөөтэй байна.",
                "partial" => "Зарим хэсэг дутуу байна.",
                _ when h.CheckedExtent => "Өгөгдлийг уншлаа. Эх агуулгыг батлаагүй.",
                _ when !h.CanRecover => "Энэ бүртгэлээс шууд сэргээх боломжгүй. Гүн хайлт хийж үзнэ үү.",
                _ => "«Файл шалгах» товчоор өгөгдлийг унших боломжтой эсэхийг шалгана уу."
            });
            if (!h.CanRecover || h.Integrity is "allocated" or "partial") return;
        }
        else Detail.Text += $"\n\nБайт хаяг   {h.Offset:N0}   ({h.OffsetText})";
        if (h.IsFragmented)
        {
            Detail.Text += $"\n\n{h.FragmentMap.Count(c => c == ',') + 1} хэсэгтэй. Сэргээх үед хэсгүүдийг нэгтгэж, файлын бүтцийг дахин шалгана.";
        }
        if (h.HasOffset && !h.CanSave) Detail.Text += "\n\nЭнэ төрлийн файлыг байт хаягаар сэргээх боломжгүй.";
        var token = new CancellationTokenSource(TimeSpan.FromSeconds(6));
        preview = token;
        try
        {
            bool fromRecord = h.CanRecover || h.IsFragmented;
            await Task.Delay(160, token.Token);
            if (source == null || Table.SelectedItem != h || recovering) return;
            string[] args;
            if (fromRecord)
            {
                // Preview the logical payload, not the record or the first fragment.
                args = RecoveryArgs(h, "PREVIEW");
            }
            else
            {
                long max = h.Category == "Зураг" ? 4L << 20 : 8192;
                long n = Math.Min(h.SizeBytes > 0 ? Math.Min(h.SizeBytes, max) : max, source.SizeBytes - h.Offset);
                if (n <= 0) return;
                args = ["--preview", source.Path, "--offset", h.Offset.ToString(), "--length", n.ToString(), "--json"];
            }
            var (code, stdout, _) = await Capture(args, token.Token);
            if (token.IsCancellationRequested || Table.SelectedItem != h) return;
            if (code != 0 || !stdout.TrimStart().StartsWith('{'))
            {
                if (fromRecord) Detail.Text += "\nУрьдчилан харах боломжгүй. Файлыг шалгаж үзнэ үү.";
                return;
            }
            using var doc = JsonDocument.Parse(stdout);
            var root = doc.RootElement;
            if (root.TryGetProperty("hex", out var hex) && hex.ValueKind == JsonValueKind.Array)
            {
                Hex.Text = string.Join("\n", hex.EnumerateArray().Take(32).Select(row =>
                    $"{row.GetProperty("offset").GetInt64():X8}  {row.GetProperty("hex").GetString()}  {row.GetProperty("ascii").GetString()}"));
            }
            if (root.TryGetProperty("text", out var tx) && tx.ValueKind == JsonValueKind.String)
            {
                var excerpt = tx.GetString() ?? "";
                TextPreview.Text = excerpt.Length > 1500 ? excerpt[..1500] + "…" : excerpt;
            }
            if (!root.TryGetProperty("image_kind", out var type) || type.GetString() is not string format ||
                format is not ("JPEG" or "PNG" or "GIF" or "BMP") ||
                !root.TryGetProperty("image_base64", out var b64) || b64.ValueKind != JsonValueKind.String) return;
            var data = Convert.FromBase64String(b64.GetString()!);
            if (data.Length is <= 0 or > 4194304) return;
            using var p = new Process { StartInfo = new ProcessStartInfo(Environment.ProcessPath!) {
                UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true
            }};
            foreach (var a in new[] { "--thumbnail-stream", data.Length.ToString(), format }) p.StartInfo.ArgumentList.Add(a);
            p.Start();
            using var callback = token.Token.Register(() => Terminate(p));
            await p.StandardInput.BaseStream.WriteAsync(data, token.Token);
            p.StandardInput.Close();
            using var result = new MemoryStream();
            await p.StandardOutput.BaseStream.CopyToAsync(result, token.Token);
            await p.WaitForExitAsync(token.Token);
            if (token.IsCancellationRequested) return;
            if (p.ExitCode != 0) { Detail.Text += "\nЗургийг харуулж чадсангүй"; return; }
            result.Position = 0;
            using var reader = new BinaryReader(result);
            int w = reader.ReadInt32(), height = reader.ReadInt32(), ow = reader.ReadInt32(), oh = reader.ReadInt32();
            if (w is < 1 or > 481 || height is < 1 or > 481 || result.Length != 16 + w * height * 4) return;
            PreviewIcon.Visibility = Visibility.Collapsed;
            Photo.Source = BitmapSource.Create(w, height, 96, 96, PixelFormats.Bgra32, null, reader.ReadBytes(w * height * 4), w * 4);
            Detail.Text += $"\n{ow} × {oh} px";
        }
        catch (Exception)
        {
            if (!token.IsCancellationRequested) Detail.Text += "\nЗургийг харуулж чадсангүй";
        }
        finally
        {
            if (preview == token)
            {
                preview = null;
                HexBox.Visibility = Hex.Text == "" ? Visibility.Collapsed : Visibility.Visible;
            }
            token.Dispose();
        }
    }

    void Update()
    {
        bool idle = Idle;
        bool has = guard != null && source != null;
        Stop.Visibility = Progress.Visibility = job == null && sequence == null ? Visibility.Collapsed : Visibility.Visible;
        OpenSample.IsEnabled = Open.IsEnabled = RefreshDisks.IsEnabled = VolumeList.IsEnabled = DiskList.IsEnabled = idle;
        DeepScan.IsEnabled = ImageDisk.IsEnabled = Ext4Scan.IsEnabled = Geometry.IsEnabled = ToolJournal.IsEnabled = idle && has;
        Export.IsEnabled = idle && has && selected > 0;
        Verify.IsEnabled = ToolVerify.IsEnabled = idle && has && Table.SelectedItem is Hit { CanSelect: true };
        Reassemble.IsEnabled = Verify.IsEnabled && Table.SelectedItem is Hit { CanSave: true } candidate && CanReassemble(candidate.Kind);
        ThreadsAuto.IsEnabled = Threads1.IsEnabled = Threads2.IsEnabled = Threads4.IsEnabled = Threads8.IsEnabled = idle;
        Table.IsEnabled = Tiles.IsEnabled = !recovering;
        Repair.IsEnabled = RepairExport.IsEnabled = Elevate.IsEnabled = idle;
        LoadScan.IsEnabled = idle && has;
        SaveScan.IsEnabled = idle && has && items.Count > 0;
        PartitionBox.IsEnabled = Sector512.IsEnabled = Sector4096.IsEnabled = SmartCarve.IsEnabled = idle;
        RefreshResults();
    }

    string Selection() => string.Join("\n", items.Where(h => h.Chosen && h.CanSave && !h.IsFragmented).Select(h => Canonical(h.Kind) + " " + h.Offset));

    void Append(string line)
    {
        if (string.IsNullOrWhiteSpace(line)) return;
        if (Log.Text.Length > 60000) Log.Clear();
        if (logs.Count > 2000) logs.Clear();
        Log.AppendText(line + Environment.NewLine);
        logs.Add(new LogEntry { Event = line.Length > 180 ? line[..180] : line, Time = DateTime.Now.ToString("HH:mm:ss"), Status = "Мэдээлэл", Tone = "info" });
        lastError = line;
    }

    void Note(string ev, string status, string tone) =>
        logs.Add(new LogEntry { Event = ev, Time = DateTime.Now.ToString("HH:mm:ss"), Status = status, Tone = tone });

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
                if (!string.IsNullOrWhiteSpace(f[2]) && long.TryParse(f[1], out var at) && !byOffset.ContainsKey(at))
                {
                    var hit = new Hit { Offset = at, Kind = f[2], Name = CarveName(f[2]), State = "Илэрсэн" };
                    if (f.Length >= 4 && long.TryParse(f[3], out var loadedSize) && loadedSize > 0)
                    {
                        hit.SizeBytes = loadedSize;
                        hit.Size = FormatBytes(loadedSize);
                    }
                    if (f.Length >= 5) hit.State = f[4];
                    if (!hit.CanSave) hit.State = "Зөвхөн үзэх";
                    Add(hit);
                }
                return;
            case "reassembled" when operation is "--smart-carve" or "--reassemble":
                ReceiveAssembly(f);
                return;
            case "bad" when f.Length >= 3 && long.TryParse(f[1], out var badAt) && long.TryParse(f[2], out var badLen):
                bad++;
                badRegions.Add(new BadRegion { Start = badAt, Length = badLen });
                break;
            case "size" when f.Length >= 2 && long.TryParse(f[1], out _):
                Progress.IsIndeterminate = false;
                break;
            case "progress" when f.Length >= 3 && long.TryParse(f[1], out var pos) && long.TryParse(f[2], out var total) && total > 0:
                Progress.IsIndeterminate = false;
                Progress.Value = 1000.0 * pos / total;
                Status.Text = $"Хайж байна   {Progress.Value / 10:F1}%   /   {items.Count} файл   /   Уншаагүй {bad}";
                Update();
                return;
            case "reused" when operation == "--export-batch" && f.Length == 3 && long.TryParse(f[1], out var reusedAt):
                receipts.Reused(reusedAt);
                return;
            case "recovered-candidate" when recovering && operation is ("--ntfs-recover" or "--exfat-recover" or "--ext4-recover") && f.Length == 4:
            case "assembled-candidate" when recovering && operation is ("--fat-chain" or "--fragments") && f.Length == 3:
                receipts.Created(f[1]);
                return;
            case "exported-candidate" when operation == "--export-batch" && f.Length == 4:
                var stem = Path.GetFileNameWithoutExtension(f[1]);
                if (stem.StartsWith("Rainy-", StringComparison.Ordinal) &&
                    long.TryParse(stem.AsSpan(6), System.Globalization.NumberStyles.HexNumber,
                        System.Globalization.CultureInfo.InvariantCulture, out var written) &&
                    byOffset.TryGetValue(written, out var done) && done.Chosen)
                {
                    saved++;
                    receipts.Created(f[1], written);
                    done.State = "Хадгалсан";
                    if (long.TryParse(f[2], out var bytes)) { done.Size = FormatBytes(bytes); done.SizeBytes = bytes; }
                    done.Chosen = false;
                }
                break;
            case "failed" when operation == "--export-batch" && f.Length == 4:
                failed++;
                if (long.TryParse(f[1], out var failedAt) &&
                    byOffset.TryGetValue(failedAt, out var fail) && Canonical(fail.Kind) == Canonical(f[2]))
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
            case "recovered" when check != null && check.CanRecover && f.Length == 6 && f[1] == check.FsKind &&
                    f[4].StartsWith("integrity=", StringComparison.Ordinal) && long.TryParse(f[3], out var recoveredSize) && recoveredSize >= 0:
                check.Integrity = f[4][10..];
                check.CheckedExtent = f[5] == "complete" && check.Integrity is not ("partial" or "allocated");
                check.SizeBytes = recoveredSize;
                check.Size = FormatBytes(recoveredSize);
                check.State = check.CheckedExtent ? "Уншигдсан" : "Батлаагүй";
                return;
            case "assembled" when check != null && (check.IsFragmented || check.FsKind == "FAT32") &&
                    f.Length == 3 && long.TryParse(f[2], out var assembledSize) && assembledSize > 0 &&
                    assembledSize == check.SizeBytes:
                check.CheckedExtent = true;
                check.State = "Нэгтгэсэн";
                return;
            case "readable" when check != null && f.Length == 4 && long.TryParse(f[3], out var size):
                check.Size = FormatBytes(size); check.SizeBytes = size; check.State = "Шалгасан"; check.CheckedExtent = true; check.Notify();
                if (Table.SelectedItem == check)
                {
                    PreviewStatus.Text = "Хязгаарыг шалгасан";
                    Detail.Text = $"{check.Kind}   ·   {check.Size}\n\nАнхны зам\n{check.Folder}\n\nБайт хаяг   {check.OffsetText}";
                }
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
            JsonElement pct = default;
            bool known = total > 0 && root.TryGetProperty("percent", out pct) && pct.ValueKind == JsonValueKind.Number;
            if (known)
            {
                Progress.IsIndeterminate = false;
                Progress.Value = Math.Clamp(pct.GetDouble() * 10.0, 0, 1000);
            }
            else Progress.IsIndeterminate = true;
            Status.Text = known
                ? $"{FormatBytes(scanned)} / {FormatBytes(total)}   ·   {rate:0.00} MiB/s   ·   {Math.Max(found, items.Count)} илэрц"
                : $"{FormatBytes(scanned)} уншсан   ·   {rate:0.00} MiB/s   ·   {items.Count} илэрц";
            if (known && root.TryGetProperty("eta_seconds", out var eta) && eta.ValueKind == JsonValueKind.Number &&
                eta.GetDouble() is > 0 and < 8640000)
            {
                var remaining = TimeSpan.FromSeconds(eta.GetDouble());
                Status.Text += $"   ·   Үлдсэн {(int)remaining.TotalHours:00}:{remaining.Minutes:00}:{remaining.Seconds:00}";
            }
            RefreshResults();
        }
        catch { Append(line); }
    }

    static void Terminate(Process p) { try { if (!p.HasExited) p.Kill(entireProcessTree: true); } catch (Exception) { } }

    async Task<(int Code, string Stdout, string Stderr)> Capture(string[] args, CancellationToken token = default)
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
            token.ThrowIfCancellationRequested();
            p.Start();
            using var registration = token.Register(() => Terminate(p));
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
        if (job != null || sequence?.IsCancellationRequested == true) return -1;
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
            Note(operation ?? "ажиллагаа", cancel.IsCancellationRequested ? "Зогссон" : p.ExitCode == 0 ? "Дууссан" : "Алдаа", p.ExitCode == 0 ? "ok" : "err");
            return cancel.IsCancellationRequested ? -1 : p.ExitCode;
        }
        catch (Exception e) { Terminate(p); Append(e.Message); Status.Text = Explain(e.Message); return -1; }
        finally { job = null; Progress.IsIndeterminate = false; Update(); if (closing && sequence == null) _ = Dispatcher.InvokeAsync(Close); }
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

    internal static string CategoryOfKind(string kind)
    {
        var k = kind.ToUpperInvariant();
        if (k is "JPEG" or "JPG" or "JPE" or "PNG" or "GIF" or "GIF87A" or "GIF89A" or "BMP" or "TIFF" or "TIFF-LE" or "TIFF-BE" or "WEBP" or "CR2" or "CR3" or "NEF" or "ARW" or "DNG" or "RAF" or "HEIC" or "HEIX" or "AVIF" or "PSD" or "ICO") return "Зураг";
        if (k is "MP4" or "MOV" or "AVI" or "MKV" or "WEBM" or "EBML" or "M4V" or "MP4-ISOM" or "MP4-MP42" or "MP4-MP41" or "3GP" or "3G2" or "FLV") return "Видео";
        if (k is "WAV" or "MP3" or "FLAC" or "M4A" or "OGG" or "AIFF" or "AIFC" or "AMR") return "Аудио";
        if (k is "PDF" or "DOCX" or "XLSX" or "PPTX" or "DOC" or "XLS" or "PPT" or "RTF" or "OLE" or "SQLITE") return "Баримт";
        if (k is "ZIP" or "7Z" or "RAR" or "RAR4" or "RAR5" or "GZIP" or "CAB") return "Архив";
        return "Бусад";
    }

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
            await CheckFragments();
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
            if (File.Exists(SamplePath))
            {
                await LoadDeletedSample();
                if (Table.SelectedItem is not Hit { CheckedExtent: true, Chosen: true } ||
                    Photo.Source is not BitmapSource { PixelWidth: 256, PixelHeight: 256 } || !Export.IsEnabled)
                    throw new Exception("FAT32 sample preview failed " + Detail.Text + " " + Log.Text);
                Console.Error.WriteLine("Rainy sample - WPF selected, verified and decoded deleted 256x256 PNG");
            }
            await CheckDeletedFile(path);
            CheckWorkspace();
            Theme(false);
            ShowPage(2); ShowPage(3); ShowPage(0);
            if (dark || Home.Visibility != Visibility.Visible) throw new Exception("navigation failed");
            if (Menu.Children.Count != 4) throw new Exception("sidebar");
        }
        finally { guard?.Dispose(); guard = null; File.Delete(path); }
    }
}

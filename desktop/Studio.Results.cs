using System.Collections.ObjectModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace RainyRecoverLab;

public partial class Studio
{
    const int TileCount = 24;
    readonly Dictionary<string,int> totals = new();
    readonly Dictionary<string,TextBlock> counters = new();
    readonly HashSet<string> knownFolders = new(StringComparer.Ordinal);
    readonly ObservableCollection<string> folders = new();
    readonly HashSet<Hit> chosen = new();
    readonly DispatcherTimer counterTimer = new() { Interval = TimeSpan.FromMilliseconds(160) };
    bool gridMode, syncing, reset;
    decimal selectedBytes;
    int unknownSizes;
    int tilePage;
    string query = "";
    string? folder;
    int VisibleCount => ((CollectionView)view).Count;

    void WireResults()
    {
        FolderList.ItemsSource = folders;
        FolderList.SelectionChanged += (_, _) =>
        {
            folder = FolderList.SelectedItem as string;
            ApplyFilters();
        };
        AllFolders.Click += (_, _) => FolderList.SelectedItem = null;
        TypesTab.Click += (_, _) => ShowFolders(false);
        FoldersTab.Click += (_, _) => ShowFolders(true);
        GridViewButton.Click += (_, _) => ShowTiles(true);
        ListViewButton.Click += (_, _) => ShowTiles(false);
        NextPage.Click += (_, _) => { tilePage++; RefreshTiles(true); };
        BackPage.Click += (_, _) => { tilePage--; RefreshTiles(true); };
        Tiles.SelectionChanged += (_, _) =>
        {
            if (!syncing) Table.SelectedItem = Tiles.SelectedItem;
        };
        Tiles.PreviewKeyDown += TableSpace;
        Table.SelectionChanged += async (_, _) => await Describe();
        Table.PreviewKeyDown += TableSpace;
        Search.TextChanged += (_, _) =>
        {
            query = Search.Text.Trim();
            SearchHint.Visibility = Search.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
            ApplyFilters();
        };
        PreviewKeyDown += (_, e) =>
        {
            if (page != 1) return;
            if (e.Key == Key.F && Keyboard.Modifiers == ModifierKeys.Control)
            {
                Search.Focus();
                Search.SelectAll();
                e.Handled = true;
            }
            else if (e.Key == Key.Escape && Search.IsKeyboardFocusWithin)
            {
                Search.Clear();
                e.Handled = true;
            }
        };
        IntactOnly.Checked += (_, _) => { intactOnly = true; ApplyFilters(); };
        IntactOnly.Unchecked += (_, _) => { intactOnly = false; ApplyFilters(); };
        DeletedOnly.Checked += (_, _) => { deletedOnly = true; ApplyFilters(); };
        DeletedOnly.Unchecked += (_, _) => { deletedOnly = false; ApplyFilters(); };
        ResetFilters.Click += (_, _) => ResetFiltersNow();
        ClearChosen.Click += (_, _) => SetChosen(chosen.ToArray(), false);
        All.Click += (_, _) =>
        {
            var rows = view.Cast<Hit>().Where(h => h.CanSelect).ToList();
            SetChosen(rows, rows.Any(h => !h.Chosen));
        };
        counterTimer.Tick += (_, _) => { counterTimer.Stop(); RefreshResults(); };
        Closed += (_, _) => counterTimer.Stop();
        BuildCategoryChips();
        ShowFolders(false);
        ShowTiles(false);
    }

    void SetChosen(IEnumerable<Hit> rows, bool value)
    {
        selecting = true;
        try { foreach (var h in rows) h.Chosen = value; }
        finally { selecting = false; Update(); }
    }

    void ShowFolders(bool show)
    {
        Mark(FoldersTab, show);
        Mark(TypesTab, !show);
        Categories.Visibility = show ? Visibility.Collapsed : Visibility.Visible;
        Folders.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
    }

    void ShowTiles(bool show)
    {
        gridMode = show;
        Mark(ListViewButton, !show);
        Mark(GridViewButton, show);
        Tiles.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        Table.Visibility = show ? Visibility.Collapsed : Visibility.Visible;
        if (show)
        {
            var index = Table.SelectedIndex;
            tilePage = index < 0 ? 0 : index / TileCount;
            RefreshTiles(true);
            if (Tiles.SelectedItem != null) Tiles.ScrollIntoView(Tiles.SelectedItem);
        }
        else
        {
            Pager.Visibility = Visibility.Collapsed;
            syncing = true;
            try { Tiles.ItemsSource = null; } finally { syncing = false; }
            if (Table.SelectedItem != null) Table.ScrollIntoView(Table.SelectedItem);
        }
    }

    // Keep only one page of file cards alive. The shared table view retains its sort order.
    void RefreshTiles(bool force)
    {
        if (!gridMode || syncing) return;
        int n = VisibleCount;
        int pages = Math.Max(1, (n + TileCount - 1) / TileCount);
        tilePage = Math.Clamp(tilePage, 0, pages - 1);
        BackPage.IsEnabled = tilePage > 0;
        NextPage.IsEnabled = tilePage + 1 < pages;
        Pager.Visibility = pages > 1 ? Visibility.Visible : Visibility.Collapsed;
        PageInfo.Text = $"{tilePage + 1} / {pages}";
        var list = (CollectionView)view;
        int start = tilePage * TileCount;
        var slice = Enumerable.Range(start, Math.Min(TileCount, n - start)).Select(i => (Hit)list.GetItemAt(i)).ToArray();
        if (!force && Tiles.ItemsSource is Hit[] old && old.SequenceEqual(slice)) return;
        syncing = true;
        try
        {
            Tiles.ItemsSource = slice;
            if (Table.SelectedItem is Hit active && slice.Contains(active)) Tiles.SelectedItem = active;
            else Table.SelectedItem = null;
            if (force && slice.Length != 0) Tiles.ScrollIntoView(slice[0]);
        }
        finally { syncing = false; }
    }

    void ApplyFilters()
    {
        if (reset) return;
        view.Refresh();
        tilePage = 0;
        RefreshTiles(true);
        Update();
    }

    void ResetFiltersNow()
    {
        reset = true;
        category = "Бүгд";
        Search.Clear();
        FolderList.SelectedItem = null;
        IntactOnly.IsChecked = DeletedOnly.IsChecked = false;
        reset = false;
        ApplyFilters();
    }

    bool Match(object obj)
    {
        var h = (Hit)obj;
        if (category != "Бүгд" && h.Category != category) return false;
        if (folder != null && folder != h.Folder) return false;
        if ((deletedOnly && !h.Deleted) || (intactOnly && !h.CheckedExtent)) return false;
        if (query.Length == 0) return true;
        bool Has(string text) => text.Contains(query, StringComparison.OrdinalIgnoreCase);
        return Has(h.Name) || Has(h.Folder) || Has(h.Kind) || Has(h.OffsetText) ||
               (h.Offset >= 0 && Has(h.Offset.ToString()));
    }

    void BuildCategoryChips()
    {
        foreach (var (name, icon) in new[] { ("Бүгд",Icons.Stack), ("Зураг",Icons.Photo), ("Видео",Icons.Video),
            ("Аудио",Icons.Audio), ("Баримт",Icons.Pdf), ("Архив",Icons.Zip), ("Бусад",Icons.File) })
        {
            var line = new DockPanel { Width = 125 };
            var symbol = Symbol(icon, 17);
            symbol.Margin = new Thickness(0,0,8,0);
            line.Children.Add(symbol);
            var count = new TextBlock { VerticalAlignment = VerticalAlignment.Center, FontSize = 12 };
            counters[name] = count;
            DockPanel.SetDock(count,Dock.Right);
            line.Children.Add(count);
            line.Children.Add(new TextBlock { Text = name, VerticalAlignment = VerticalAlignment.Center, FontSize = 13 });
            var button = new Button { Tag = name, Content = line, Style = (Style)FindResource("Nav"), Padding = new Thickness(5,10,5,10), Margin = new Thickness(0,1,0,1) };
            System.Windows.Automation.AutomationProperties.SetName(button, name);
            button.Click += (_, _) => { category = name; ApplyFilters(); };
            CategoryBar.Children.Add(button);
        }
    }

    void RefreshResults()
    {
        foreach (var button in CategoryBar.Children.OfType<Button>())
        {
            var name = (string)button.Tag;
            counters[name].Text = (name == "Бүгд" ? items.Count : totals.GetValueOrDefault(name)).ToString("N0");
            if (category == name) button.SetResourceReference(BackgroundProperty, "NavActive");
            else button.Background = Brushes.Transparent;
            button.SetResourceReference(ForegroundProperty, category == name ? "Blue" : "Ink");
        }
        int n = VisibleCount;
        LiveStats.Text = $"{items.Count:N0} файл" + (bad > 0 ? $"   ·   Уншаагүй {bad}" : "");
        CapPill.Visibility = capped ? Visibility.Visible : Visibility.Collapsed;
        CurrentFilter.Text = $"{n:N0}   ·   {category}" + (folder == null ? "" : "   /   " + folder);
        ResetFilters.IsEnabled = query != "" || category != "Бүгд" || folder != null || deletedOnly || intactOnly;
        ResultsEmpty.Visibility = n == 0 ? Visibility.Visible : Visibility.Collapsed;
        bool filtered = items.Count > 0;
        EmptyTitle.Text = filtered ? "Тохирох файл алга" : !Idle ? "Хайж байна…" : source == null ? "Диск сонгоогүй байна" : "Файл олдсонгүй";
        EmptyHint.Text = filtered ? "«Арилгах» дарж бүх файлыг харна уу." : !Idle ? "Илэрцүүд энд гарна." :
            source == null ? "Нүүр хэсгээс диск эсвэл дискний дүрс нээнэ үү." : "Өөр диск сонгох эсвэл гүн хайлт хийнэ үү.";
        RefreshTiles(false);
        All.IsEnabled = n > 0 && !recovering;
        ClearChosen.Visibility = selected == 0 ? Visibility.Collapsed : Visibility.Visible;
        ClearChosen.IsEnabled = !recovering;
        Count.Text = $"{selected:N0} файл сонгосон";
        if (selected > 0)
        {
            decimal bytes = selectedBytes;
            int unknown = unknownSizes;
            Count.Text += bytes > long.MaxValue ? "" : bytes > 0 ? "   ·   " + FormatBytes((long)bytes) + (unknown > 0 ? " +" : "") : "   ·   Хэмжээ тодорхойгүй";
        }
        ExportWhy.Text = selected == 0 ? "Сэргээх файлаа чагтална уу." : "Өөр физик диск эсвэл USB дээр хадгална.";
    }

    void Add(Hit h)
    {
        if (items.Count >= MaxRows) { capped = true; return; }
        if (h.HasOffset) byOffset[h.Offset] = h;
        totals[h.Category] = totals.GetValueOrDefault(h.Category) + 1;
        if (knownFolders.Add(h.Folder)) folders.Add(h.Folder);
        long accounted = -1;
        h.PropertyChanged += (_, _) =>
        {
            if (accounted >= 0)
            {
                selectedBytes -= accounted;
                if (accounted == 0) unknownSizes--;
            }
            accounted = h.Chosen ? h.SizeBytes : -1;
            if (h.Chosen)
            {
                chosen.Add(h);
                selectedBytes += accounted;
                if (accounted == 0) unknownSizes++;
            }
            else chosen.Remove(h);
            if (!selecting && !recovering) Update();
        };
        items.Add(h);
        if (!counterTimer.IsEnabled) counterTimer.Start();
    }

    void ClearResults()
    {
        preview?.Cancel();
        Photo.Source = null;
        Hex.Text = TextPreview.Text = Detail.Text = PreviewName.Text = "";
        PreviewStatus.Text = "Жагсаалтаас файл сонгоно уу.";
        PreviewIcon.Visibility = Visibility.Visible;
        PreviewIcon.Data = Icons.File;
        HexBox.Visibility = Visibility.Collapsed;
        items.Clear();
        chosen.Clear();
        selectedBytes = unknownSizes = 0;
        totals.Clear();
        knownFolders.Clear();
        folders.Clear();
        byOffset.Clear();
        carveNames.Clear();
        badRegions.Clear();
        bad = 0;
        capped = false;
        Progress.Value = 0;
        DeepHint.Visibility = RecoverBanner.Visibility = Visibility.Collapsed;
        ResetFiltersNow();
    }
}

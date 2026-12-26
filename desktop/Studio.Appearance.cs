using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using ShapePath = System.Windows.Shapes.Path;

namespace RainyRecoverLab;

public partial class Studio
{
    static readonly string[] titles = ["Файлаа хаанаас хайх вэ?", "Олдсон файлууд", "Хэрэгслүүд", "Тохиргоо"];
    static readonly string[] labels = ["Нүүр", "Олдсон файлууд", "Хэрэгслүүд", "Тохиргоо"];
    static readonly Geometry[] navIcons = [Icons.Home, Icons.Folder, Icons.Tools, Icons.Settings];

    void Theme(bool night)
    {
        dark = night;
        void Set(string name, string day, string evening, bool color = false)
        {
            var value = (Color)ColorConverter.ConvertFromString(night ? evening : day);
            Resources[name] = color ? value : new SolidColorBrush(value);
        }
        Set("Canvas", "#F6F8FD", "#0B1020");
        Set("Paper", "#FFFFFF", "#141D31");
        Set("Ice", "#F1F5FC", "#1B2740");
        Set("Mist", "#DCE3F0", "#2B3A58");
        Set("Ink", "#101D39", "#F2F6FF");
        Set("Mute", "#51617D", "#ACBDD9");
        Set("Blue", "#1548DA", "#95B6FF");
        Set("Action", "#1648E9", "#2358E4");
        Set("BlueHover", "#0A38C7", "#2E62ED");
        Set("NavActive", "#E4EDFF", "#223D73");
        Set("SoftBlue", "#EAF1FF", "#20365E");
        Set("WarnBg", "#FFF3DB", "#3A2A12");
        Set("WarnInk", "#894500", "#F0C27A");
        Set("ErrBg", "#FFF0F2", "#3A1C24");
        Set("ErrInk", "#AE243B", "#FFB2C0");
        Set("OkBg", "#E6EEFF", "#1D3766");
        Set("OkInk", "#183C97", "#BECEFF");
        Set("HeroStart", "#DFEBFF", "#20396D", true);
        Set("HeroEnd", "#EAF1FF", "#162543", true);
        Set("HeroEdge", "#D4E2FE", "#2E4875");
        Set("Amber", "#A5640B", "#F8C36B");
        Set("Violet", "#7349C9", "#C0AAFF");
        Set("Rose", "#BF4165", "#F699B3");
        Resources["BrandBrush"] = night ? Brushes.White : new LinearGradientBrush
        {
            StartPoint = new Point(.82, .08), EndPoint = new Point(.16, .95),
            GradientStops = new GradientStopCollection
            {
                new GradientStop(Color.FromRgb(0, 179, 255), 0),
                new GradientStop(Color.FromRgb(0, 109, 245), .46),
                new GradientStop(Color.FromRgb(0, 35, 203), 1)
            }
        };
        LightCheck.Visibility = dark ? Visibility.Collapsed : Visibility.Visible;
        DarkCheck.Visibility = dark ? Visibility.Visible : Visibility.Collapsed;
        ThemeIcon.Data = night ? Icons.Settings : Icons.Moon;
        FlipTheme.ToolTip = night ? "Цайвар горим" : "Бараан горим";
        System.Windows.Automation.AutomationProperties.SetName(FlipTheme, (string)FlipTheme.ToolTip);
        ShowPage(page);
    }

    ShapePath Symbol(Geometry data, int size, string ink = "Blue")
    {
        var path = new ShapePath { Style = (Style)FindResource("Line"), Data = data, Width = size, Height = size };
        path.SetResourceReference(ShapePath.StrokeProperty, ink);
        return path;
    }

    void BuildNav()
    {
        for (int i = 0; i < labels.Length; i++)
        {
            int index = i;
            var line = new StackPanel { Orientation = Orientation.Horizontal };
            line.Children.Add(Symbol(navIcons[i], 18));
            line.Children.Add(new TextBlock { Text = labels[i], VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(9,0,0,0) });
            var b = new Button { Content = line, Style = (Style)FindResource("Nav") };
            System.Windows.Automation.AutomationProperties.SetName(b, labels[i]);
            b.Click += (_, _) => ShowPage(index);
            nav.Add(b);
            Menu.Children.Add(b);
        }
    }

    void ShowPage(int index)
    {
        page = index;
        TitleText.Text = titles[index];
        for (int i = 0; i < pages.Length; i++)
        {
            bool on = i == index;
            pages[i].Visibility = on ? Visibility.Visible : Visibility.Collapsed;
            var b = nav[i];
            if (on) b.SetResourceReference(BackgroundProperty, "NavActive");
            else b.Background = Brushes.Transparent;
            b.SetResourceReference(ForegroundProperty, on ? "Blue" : "Ink");
            ((ShapePath)((StackPanel)b.Content).Children[0]).SetResourceReference(ShapePath.StrokeProperty, on ? "Blue" : "Mute");
        }
        Guide.Text = $"Харагдац     {(dark ? "Бараан" : "Цайвар")}\nСекторын хэмжээ     {sector} байт";
        ToolsSource.Text = source == null ? "Эх үүсвэр сонгоогүй" : source.DisplayName;
        ResultSource.Text = index == 1 ? source?.DisplayName ?? "" : "";
        ResultSource.ToolTip = ResultSource.Text;
        Update();
    }

    TextBlock LabelText(string value, double size, bool emphasis = false)
    {
        var t = new TextBlock
        {
            Text = value, ToolTip = value, FontSize = size, TextTrimming = TextTrimming.CharacterEllipsis,
            FontWeight = emphasis ? FontWeights.SemiBold : FontWeights.Normal,
            VerticalAlignment = VerticalAlignment.Center
        };
        t.SetResourceReference(ForegroundProperty, emphasis ? "Ink" : "Mute");
        return t;
    }

    Border MediaBadge(Geometry icon)
    {
        var badge = new Border
        {
            CornerRadius = new CornerRadius(12), Width = 44, Height = 44, Child = Symbol(icon, 24),
            Margin = new Thickness(0,0,13,0), VerticalAlignment = VerticalAlignment.Center
        };
        badge.SetResourceReference(BackgroundProperty, "SoftBlue");
        return badge;
    }

    Border CardShell(UIElement content, bool tile) => new()
    {
        Style = (Style)FindResource("Card"), Padding = new Thickness(15,13,15,13),
        Margin = new Thickness(0,0,tile ? 12 : 0, tile ? 12 : 8), Child = content
    };

    Border VolumeCard(LogicalDrive drive)
    {
        var content = new StackPanel();
        var row = new DockPanel();
        row.Children.Add(MediaBadge(drive.Icon));
        var title = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        title.Children.Add(LabelText(drive.Title, 16, true));
        var kind = drive.MediaKind == "DISK" ? "Логик диск" : drive.MediaKind;
        title.Children.Add(LabelText(drive.Ready ? $"{kind}   ·   {drive.FsBadge}" : "Унших боломжгүй", 13));
        row.Children.Add(title);
        content.Children.Add(row);
        var meter = new Grid { Height = 5, Margin = new Thickness(0,13,0,9) };
        meter.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(drive.UsedPercent, GridUnitType.Star) });
        meter.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(100 - drive.UsedPercent, GridUnitType.Star) });
        var track = new Border { CornerRadius = new CornerRadius(3) };
        Grid.SetColumnSpan(track, 2);
        track.SetResourceReference(BackgroundProperty, "Mist");
        meter.Children.Add(track);
        var fill = new Border { CornerRadius = new CornerRadius(3) };
        fill.SetResourceReference(BackgroundProperty, drive.UsedPercent >= 95 ? "Amber" : "Action");
        meter.Children.Add(fill);
        content.Children.Add(meter);
        var actions = new DockPanel();
        var scan = new Button { Content = "Хайлт эхлүүлэх", Style = (Style)FindResource("Mini"), IsEnabled = drive.Ready };
        System.Windows.Automation.AutomationProperties.SetName(scan, drive.Title + " дээр хайх");
        scan.SetResourceReference(ForegroundProperty, "Blue");
        scan.SetResourceReference(BackgroundProperty, "SoftBlue");
        DockPanel.SetDock(scan, Dock.Right);
        scan.Click += async (_, _) => { if (Idle && SelectLogical(drive)) await StartFastScan(); };
        actions.Children.Add(scan);
        var usage = LabelText(drive.CapacityText, 12);
        usage.ToolTip = $"Ашигласан / Нийт   ·   {drive.CapacityText}";
        actions.Children.Add(usage);
        content.Children.Add(actions);
        return CardShell(content, true);
    }

    void ResizeVolumes()
    {
        int across = VolumeList.ActualWidth >= 1360 ? 4 : VolumeList.ActualWidth >= 1000 ? 3 : 2;
        VolumeList.Columns = Math.Clamp(volumes.Count, 1, across);
    }

    Border DiskCard(DiskInfo disk)
    {
        var row = new DockPanel();
        row.Children.Add(MediaBadge(disk.Icon));
        bool denied = disk.Model == "access_denied";
        var scan = new Button { Content = "Хайлт эхлүүлэх", IsEnabled = !denied && !disk.Offline };
        System.Windows.Automation.AutomationProperties.SetName(scan, disk.Title + " дээр хайх");
        DockPanel.SetDock(scan, Dock.Right);
        scan.Click += async (_, _) => { if (Idle && SelectPhysical(disk)) await StartFastScan(); };
        row.Children.Add(scan);
        var health = new Border
        {
            CornerRadius = new CornerRadius(14), Padding = new Thickness(11,4,11,4),
            VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(10,0,21,0), ToolTip = "Дискний төлөв"
        };
        var status = LabelText(denied ? "Эрх хүрэлцэхгүй" : disk.Offline ? "Холбогдоогүй" : disk.HealthLabel, 12);
        var tone = denied || disk.Offline || disk.HealthStatus is "warning" or "critical" ? "Warn"
            : disk.HealthStatus == "healthy" ? "Ok" : "";
        health.SetResourceReference(BackgroundProperty, tone == "" ? "Ice" : tone + "Bg");
        status.SetResourceReference(ForegroundProperty, tone == "" ? "Mute" : tone + "Ink");
        health.Child = status;
        DockPanel.SetDock(health, Dock.Right);
        row.Children.Add(health);
        var capacity = LabelText(disk.Capacity, 14, true);
        capacity.Margin = new Thickness(12,0,6,0);
        DockPanel.SetDock(capacity, Dock.Right);
        row.Children.Add(capacity);
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(LabelText(denied ? disk.Title : $"{disk.Title}   ·   {disk.Model}", 15, true));
        var bus = disk.MediaKind == disk.BusType ? disk.BusType : $"{disk.MediaKind}   ·   {disk.BusType}";
        text.Children.Add(LabelText($"{bus}   ·   {disk.Letters}   ·   {disk.SectorLabel}", 13));
        row.Children.Add(text);
        return CardShell(row, false);
    }
}

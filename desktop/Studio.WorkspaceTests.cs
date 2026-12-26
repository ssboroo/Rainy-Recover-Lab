using System.IO;
using System.Windows;

namespace RainyRecoverLab;

public partial class Studio
{
    // Runs from --smoke on the Windows runner with synthetic input only.
    void CheckWorkspace()
    {
        void Require(bool condition, string check)
        {
            if (!condition) throw new InvalidOperationException("Workspace check failed: " + check);
        }
        ClearResults();
        operation = "--deleted";
        Receive("NTFS\tjpg\t/Зураг\tАлтай.jpg\t44", null);
        Receive("exFAT\tpdf\t/Documents\tMap.pdf\t99", null);
        operation = "--scan-resilient";
        Receive("found\t1\tJPEG", null);
        Receive("found\t1\tJPEG", null);
        Receive("reassembled\t3\tPNG\tlow", null);
        Update();
        Require(items.Count == 3 && totals["Зураг"] == 2 && folders.Count == 3, "type and folder counts");
        DeletedOnly.IsChecked = true;
        Require(VisibleCount == 2 && !items[2].Deleted, "signature vs deleted entry");
        DeletedOnly.IsChecked = false;
        IntactOnly.IsChecked = true;
        Require(VisibleCount == 0, "unverified hits");
        IntactOnly.IsChecked = false;
        Receive("readable\t1\tJPEG\t10", items[2]);
        IntactOnly.IsChecked = true;
        Require(VisibleCount == 1, "extent check");
        ResetFiltersNow();
        ShowFolders(true);
        FolderList.SelectedItem = "/Зураг";
        Require(VisibleCount == 1, "folder filter");
        Search.Text = "АЛТАЙ";
        Require(VisibleCount == 1, "Cyrillic search");
        SetChosen(view.Cast<Hit>(), true);
        ResetFiltersNow();
        Require(selected == 1 && VisibleCount == 3, "selection survives filters");
        ShowTiles(true);
        Tiles.SelectedItem = items[0];
        Require(Table.SelectedItem == items[0] && PreviewName.Text == "Алтай.jpg", "file inspector");
        for (int i = 0; i < TileCount; i++)
            Add(new Hit { Name = $"File {i}.pdf", Kind = "pdf", Folder = "/Documents", FsKind = "NTFS", Record = i+120, Deleted = true });
        RefreshTiles(false);
        Require(Pager.Visibility == Visibility.Visible && Tiles.Items.Count == TileCount, "bounded tiles");
        tilePage = 1;
        RefreshTiles(true);
        Require(Tiles.Items.Count == 3 && selected == 1 && !NextPage.IsEnabled, "next page");
        ShowTiles(false);
        ShowFolders(false);

        var src = source ?? throw new InvalidOperationException("Missing fixture source");
        var bytes = SessionBytes(src, items);
        var rows = ReadSession(src, bytes);
        Require(rows.Count == items.Count && rows[0].Folder == "/Зураг" && rows[0].Record == 44 &&
            rows[1].FsKind == "exFAT" && rows[2].Offset == 1 && !rows[2].CheckedExtent, "snapshot round trip");
        bool rejected = false;
        try
        {
            ReadSession(new SourceState
            {
                Path = src.Path, DisplayName = "Fixture", SizeBytes = src.SizeBytes + 1,
                MediaKind = "IMAGE", Physical = false, SectorBytes = 512
            }, bytes);
        }
        catch (InvalidDataException) { rejected = true; }
        Require(rejected, "wrong image length");
        var batch = new ExportReceipts();
        batch.Reused(1);
        batch.Created(@"D:\Rainy-0000000000000001.jpeg", 1);
        batch.Created(@"D:\Rainy-session.rrsession");
        batch.Created(@"D:\nested\Rainy-Old.txt");
        batch.Created(@"D:\Rainy-a.partial");
        batch.Created(@"D:\Rainy-ok.txt");
        batch.Created(@"\\?\Volume{33333333-3333-3333-3333-333333333333}\Rainy-index.pdf");
        Require(batch.Count == 2 && batch.ReusedCount == 1, "receipt allowlist");
        Require(FormatBytes(8L << 40).EndsWith("TiB"), "large drive capacity");
        ShowPage(1);
        Theme(true);
        UpdateLayout();
        Require(Icon != null && BrandMark.Data != null && BrandMark.Fill == System.Windows.Media.Brushes.White, "dark Rain Disk");
        Require(ResultsPage.IsVisible && Table.IsReadOnly && GridViewButton.IsEnabled, "results layout");
        Theme(false);
        UpdateLayout();
        Require(BrandMark.Fill is System.Windows.Media.LinearGradientBrush, "light Rain Disk");
        ClearResults();
        Require(VisibleCount == 0 && selected == 0 && folders.Count == 0 && Table.SelectedItem == null, "reset");
    }
}

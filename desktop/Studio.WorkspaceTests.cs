using System.IO;
using System.Windows;

namespace RainyRecoverLab;

public partial class Studio
{
    // Runs from --smoke on the Windows runner with synthetic input only.
    async Task CheckDeletedFile(string path)
    {
        guard?.Dispose();
        guard = null;
        var image = new byte[40 * 512];
        "EXFAT   "u8.CopyTo(image.AsSpan(3));
        image[72] = 40; image[80] = 24; image[84] = 1; image[88] = 25;
        image[92] = 15; image[96] = 2; image[108] = 9; image[110] = 1;
        image[510] = 85; image[511] = 170;
        Array.Fill(image, (byte)255, 24 * 512 + 8, 4);
        const int record = 25 * 512;
        const string name = "Бороо.txt";
        image[record] = 5; image[record + 1] = 2; image[record + 4] = 32;
        image[record + 32] = 64; image[record + 33] = 3; image[record + 35] = (byte)name.Length;
        image[record + 40] = 5; image[record + 52] = 4; image[record + 56] = 5; image[record + 64] = 65;
        System.Text.Encoding.Unicode.GetBytes(name).CopyTo(image, record + 66);
        ushort sum = 0;
        for (int i = 0; i < 96; i++)
        {
            if (i is 2 or 3) continue;
            int value = image[record + i] | (i % 32 == 0 ? 128 : 0);
            sum = unchecked((ushort)(((sum >> 1) | (sum << 15)) + value));
        }
        BitConverter.GetBytes(sum).CopyTo(image, record + 2);
        "rainy"u8.CopyTo(image.AsSpan(27 * 512));
        File.WriteAllBytes(path, image);
        SelectImage(path);
        await StartFastScan();
        if (items.Count != 1 || items[0].Name != name || items[0].Record != 4 || !items[0].CanRecover)
            throw new Exception("exFAT quick scan " + Log.Text);
        Table.SelectedItem = items[0];
        await VerifySelected();
        if (!items[0].CheckedExtent || items[0].SizeBytes != 5 || TextPreview.Text != "rainy" || !File.ReadAllBytes(path).SequenceEqual(image))
            throw new Exception("exFAT readback " + Log.Text);
    }

    async Task CheckFragments()
    {
        var src = source ?? throw new InvalidOperationException("Missing JPEGs");
        operation = "--reassemble";
        const string parts = "1:12,42:16";
        Receive("reassembled\t1\tJPEG\t78\t28\treassembled\t" + parts, null);
        if (items.Count != 2 || items[0].FragmentMap != parts || Selection() != "")
            throw new Exception("fragment update and batch isolation");
        var loaded = ReadSession(src, SessionBytes(src, items))[0];
        if (loaded.FragmentMap != parts || loaded.CheckedExtent) throw new Exception("parts snapshot");
        foreach (string invalid in new[] { "1:12,11:16", "2:12,42:16", "1:12,43:16", "1:28", "1:12,42:15", "1:12,0:0,42:16" })
        {
            if (ValidParts(invalid, 1, 28, src.SizeBytes)) throw new Exception("invalid parts");
        }
        items[0].CheckedExtent = false;
        Table.SelectedItem = items[0];
        await VerifySelected();
        if (!items[0].CheckedExtent || operation != "--fragments") throw new Exception("fragment verification " + Log.Text);
        Receive("found\t2\tUNKNOWN", null);
        var unsupported = items.Last();
        unsupported.Chosen = true;
        if (unsupported.CanSelect || unsupported.Chosen) throw new Exception("unsupported signature");
    }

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
        var test = Directory.CreateTempSubdirectory("Rainy-move-");
        try
        {
            var folder = test.CreateSubdirectory("Хадгалсан").FullName;
            var srcFile = Path.Combine(test.FullName, "Rainy-Зураг.png");
            var existing = Path.Combine(folder, Path.GetFileName(srcFile));
            File.WriteAllText(existing, "old");
            File.WriteAllText(srcFile, "new");
            Require(ExportReceipts.MoveToFolder(srcFile, folder) &&
                File.ReadAllText(Path.Combine(folder, "Rainy-Зураг (1).png")) == "new" &&
                File.ReadAllText(existing) == "old" && !File.Exists(srcFile), "folder collision");
        }
        finally { test.Delete(true); }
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

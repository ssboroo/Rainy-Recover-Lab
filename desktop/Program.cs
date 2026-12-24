using System.Diagnostics;
using System.Text;
using System.Globalization;

namespace RainyRecoverLab;

static class Program
{
    [STAThread]
    static int Main(string[] args)
    {
        ApplicationConfiguration.Initialize();
        using var app = new RecoveryForm();
        if (args is ["--smoke"])
        {
            int result = 1;
            app.Shown += async (_,_) => {
                try { await app.Smoke(); result = 0; }
                catch (Exception e) { Console.Error.WriteLine(e); }
                finally { app.Close(); }
            };
            Application.Run(app);
            return result;
        }
        Application.Run(app);
        return 0;
    }
}

sealed class RecoveryForm : Form
{
    readonly Button open = ActionButton("Дүрс нээх");
    readonly Button scan = ActionButton("Хайх");
    readonly Button stop = ActionButton("Зогсоох");
    readonly Button probe = ActionButton("Диск шалгах");
    readonly Button export = ActionButton("Сонгосныг сэргээх");
    readonly Button theme = ActionButton("Бараан");
    readonly NumericUpDown disk = new() { Maximum = 65535, Width = 70 };
    readonly ComboBox sector = new() { DropDownStyle = ComboBoxStyle.DropDownList, Width = 88 };
    readonly ComboBox drive = new() { DropDownStyle = ComboBoxStyle.DropDownList, Width = 78 };
    readonly Label source = Caption("Эх дүрсээ сонгоно уу");
    readonly Label status = Caption("Зөвхөн унших горим");
    readonly Label count = Caption("Сонгосон 0");
    readonly ProgressBar progress = new() { Dock = DockStyle.Fill, Maximum = 1000 };
    readonly ListView hits = new() { Dock = DockStyle.Fill, View = View.Details, CheckBoxes = true,
        FullRowSelect = true, HideSelection = false, GridLines = false, BorderStyle = BorderStyle.None };
    readonly TextBox log = new() { Dock = DockStyle.Fill, Multiline = true, ReadOnly = true,
        ScrollBars = ScrollBars.Vertical, BorderStyle = BorderStyle.None };
    readonly HashSet<long> offsets = new();
    FileStream? guard;
    CancellationTokenSource? active;
    bool dark, capped;
    int bad, saved;
    const int MaxRows = 4096;
    static Label Caption(string text) => new() { Text = text, AutoSize = true,
        Margin = new Padding(8,9,8,4) };
    static Button ActionButton(string label) => new() { Text = label, AutoSize = true,
        FlatStyle = FlatStyle.Flat, Padding = new Padding(8,2,8,2), Cursor = Cursors.Hand };
    static FlowLayoutPanel Bar(params Control[] items)
    {
        var bar = new FlowLayoutPanel { Dock = DockStyle.Fill, WrapContents = false, AutoScroll = true };
        bar.Controls.AddRange(items);
        return bar;
    }

    public RecoveryForm()
    {
        Text = "RAINY RECOVER LAB   /   Windows x64";
        Font = new Font("Segoe UI",10);
        MinimumSize = new Size(950,680);
        Size = new Size(1190,800);
        StartPosition = FormStartPosition.CenterScreen;
        sector.Items.AddRange(new object[]{"512","4096"});
        sector.SelectedIndex = 0;
        drive.DropDown += (_,_) => RefreshDrives();
        drive.SelectedIndexChanged += (_,_) => UpdateUI();
        RefreshDrives();
        var title = Caption("RAINY  /  RECOVER LAB");
        title.Font = new Font("Segoe UI",16,FontStyle.Bold);
        hits.Columns.Add("Төрөл",125);
        hits.Columns.Add("Байт хаяг",175);
        hits.Columns.Add("Төлөв",242);
        var split = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 2, RowCount = 1 };
        split.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,65));
        split.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,35));
        split.Controls.Add(hits,0,0);
        split.Controls.Add(log,1,0);
        var layout = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, Padding = new Padding(16) };
        void Row(Control c,int height)
        {
            layout.RowStyles.Add(new RowStyle(height==0 ? SizeType.Percent : SizeType.Absolute,
                height==0 ? 100 : height));
            layout.Controls.Add(c,0,layout.RowStyles.Count-1);
        }
        Row(Bar(title,theme,Caption("Физик диск №"),disk,probe),58);
        Row(Bar(open,Caption("Сектор (байт)"),sector,scan,stop),54);
        Row(Bar(source),42);
        Row(progress,14);
        Row(Bar(status),44);
        Row(split,0);
        Row(Bar(count,Caption("Хадгалах диск"),drive,export),56);
        Row(Bar(Caption("RAINY STUDIO      /      business@rainy.studio      /      90220101")),40);
        Controls.Add(layout);
        theme.Click += (_,_) => { dark = !dark; PaintTheme(); };
        open.Click += (_,_) => {
            using var dlg = new OpenFileDialog { Filter = "Disk image|*.img;*.raw;*.dd;*.bin|All files|*.*" };
            if (dlg.ShowDialog()!=DialogResult.OK) return;
            try { SelectImage(dlg.FileName); } catch(Exception e) { status.Text = e.Message; }
        };
        scan.Click += async (_,_) => await Scan();
        probe.Click += async (_,_) => {
            log.Clear();
            await Run(new[]{"--disk-info",disk.Value.ToString(CultureInfo.InvariantCulture)});
        };
        stop.Click += (_,_) => active?.Cancel();
        hits.ItemChecked += (_,_) => { if (IsHandleCreated) BeginInvoke((Action)UpdateUI); };
        export.Click += async (_,_) => {
            if (guard==null || drive.SelectedItem is not string dest) return;
            var selection = SelectionText();
            if (selection.Length==0) return;
            if (MessageBox.Show($"Сонгосон {hits.CheckedItems.Count} файлыг {dest} дискний үндсэн хавтаст хадгалах уу?",
                Text,MessageBoxButtons.YesNo,MessageBoxIcon.Question)!=DialogResult.Yes) return;
            saved=0;
            await Run(new[]{"--export-batch",dest,guard.Name},selection);
        };
        FormClosing += (_,e) => {
            if (active!=null) { active.Cancel(); e.Cancel=true; }
            else guard?.Dispose();
        };
        PaintTheme();
        UpdateUI();
    }

    string SelectionText() => string.Join("\n",hits.CheckedItems.Cast<ListViewItem>().Select(i=>(string)i.Tag!));
    void RefreshDrives()
    {
        drive.Items.Clear();
        foreach (string d in Directory.GetLogicalDrives()) drive.Items.Add(d[..2]);
    }
    void PaintTheme()
    {
        var bg = dark ? Color.FromArgb(13,22,39) : Color.FromArgb(242,246,252);
        var panel = dark ? Color.FromArgb(25,40,63) : Color.White;
        var fg = dark ? Color.WhiteSmoke : Color.FromArgb(21,37,62);
        void Apply(Control c)
        {
            c.BackColor = c is Form or Panel or Label ? bg : panel;
            c.ForeColor = fg;
            foreach (Control child in c.Controls) Apply(child);
        }
        Apply(this);
        foreach (var b in new[]{scan,export}) { b.BackColor=Color.FromArgb(24,79,203); b.ForeColor=Color.White; }
        theme.Text = dark ? "Цайвар" : "Бараан";
    }
    void UpdateUI()
    {
        bool idle=active==null;
        open.Enabled=sector.Enabled=probe.Enabled=disk.Enabled=drive.Enabled=idle;
        scan.Enabled=idle && guard!=null;
        stop.Enabled=!idle;
        count.Text=$"Сонгосон {hits.CheckedItems.Count}";
        export.Enabled=idle && guard!=null && hits.CheckedItems.Count>0 && drive.SelectedIndex>=0;
    }
    void SelectImage(string file)
    {
        if (!File.Exists(file) || file.StartsWith(@"\\.\") || file.StartsWith(@"\\?\")) throw new IOException("Энгийн дүрс файл сонгоно уу");
        var next = new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.Read);
        guard?.Dispose();
        guard=next;
        source.Text=next.Name;
        hits.Items.Clear(); offsets.Clear(); log.Clear(); progress.Value=0;
        status.Text="Эх дүрсийг зөвхөн уншихаар нээлээ";
        UpdateUI();
    }
    async Task Scan()
    {
        if (guard==null) return;
        hits.Items.Clear(); offsets.Clear(); log.Clear(); progress.Value=0; bad=0; capped=false;
        await Run(new[]{"--scan-resilient",sector.Text,guard.Name});
    }
    void Log(string message)
    {
        if(log.TextLength>60000) log.Clear();
        log.AppendText(message+Environment.NewLine);
    }
    void Receive(string row)
    {
        var f=row.Split('\t');
        switch(f[0])
        {
            case "found" when f.Length==3 && (f[2] is "PNG" or "JPEG" or "ZIP"):
                if (hits.Items.Count>=MaxRows) {capped=true;break;}
                if (long.TryParse(f[1],out long at) && offsets.Add(at))
                    hits.Items.Add(new ListViewItem(new[]{f[2],f[1],"Илэрсэн · шалгаагүй"}){Tag=f[2]+" "+f[1]});
                break;
            case "found": break;
            case "bad": bad++;Log($"Уншаагүй хэсэг  {f[1]}  /  {f[2]} B");break;
            case "disk": Log($"Диск №{f[1]}\\nХэмжээ {f[2]} B\\nСектор {f[3]} B\\nОфлайн {f[4]}\\nЗөвхөн унших {f[5]}".Replace("\\n",Environment.NewLine)); break;
            case "exported-candidate": saved++;Log(row);break;
            case "progress":
                if (double.TryParse(f[1],out var pos) && double.TryParse(f[2],out var size) && size>0)
                    progress.Value=Math.Clamp((int)(1000*pos/size),0,1000);
                status.Text=$"Хайж байна   {progress.Value/10.0:F1}%   /   {hits.Items.Count} файл   /   Уншаагүй {bad}";
                break;
            default: Log(row);break;
        }
    }
    async Task<int> Run(string[] args,string? selection=null)
    {
        using var cancel = new CancellationTokenSource();
        active=cancel;
        UpdateUI();
        status.Text="Ажиллаж байна…";
        using var p = new Process();
        p.StartInfo = new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory,"rainy-recover.exe")) {
            CreateNoWindow=true, UseShellExecute=false, RedirectStandardOutput=true,
            RedirectStandardError=true, RedirectStandardInput=selection!=null,
            StandardOutputEncoding=Encoding.UTF8, StandardErrorEncoding=Encoding.UTF8
        };
        foreach (string arg in args) p.StartInfo.ArgumentList.Add(arg);
        void Kill() { try { if (!p.HasExited) p.Kill(); } catch (InvalidOperationException) {} }
        try {
            p.Start();
            using var binding=cancel.Token.Register(Kill);
            async Task Drain(StreamReader reader)
            {
                var batch=new List<string>(128);
                void Flush()
                {
                    if(batch.Count==0)return;
                    Invoke((Action)(()=>{ foreach(var line in batch) Receive(line); }));
                    batch.Clear();
                }
                while(await reader.ReadLineAsync().ConfigureAwait(false) is string row) {
                    if(row.StartsWith("found\t") && !row.EndsWith("\tJPEG") &&
                       !row.EndsWith("\tPNG") && !row.EndsWith("\tZIP")) continue;
                    batch.Add(row);
                    if(batch.Count>=128 || !row.StartsWith("found\t")) Flush();
                }
                Flush();
            }
            var output=Task.Run(()=>Drain(p.StandardOutput));
            var errors=Task.Run(()=>Drain(p.StandardError));
            if(selection!=null) {
                await p.StandardInput.WriteLineAsync(selection);
                p.StandardInput.Close();
            }
            await Task.WhenAll(output,errors,p.WaitForExitAsync());
            if (cancel.IsCancellationRequested) status.Text="Зогсоосон · үр дүн дутуу";
            else if(p.ExitCode!=0) status.Text=selection==null?"Алдаа гарлаа · бүртгэлийг шалгана уу":$"Хадгалсан {saved} · алдааны бүртгэлийг шалгана уу";
            else if(selection!=null) status.Text=$"Хадгалсан файл {saved}";
            else if(args[0]=="--disk-info") status.Text="Дискний мэдээлэл · сектор уншаагүй";
            else {
                progress.Value=1000;
                status.Text=$"{(bad==0?"Хайлт дууслаа":"Хэсэгчлэн дууслаа")}   /   JPEG, PNG, ZIP: {hits.Items.Count}   /   Уншаагүй {bad}"+
                    (capped?"   /   Эхний 4096 үр дүн":"");
            }
            return p.ExitCode;
        } catch(Exception ex) {
            Kill(); status.Text="Ажиллагаа дууссангүй"; Log(ex.Message);return -1;
        } finally {active=null;UpdateUI();}
    }
    internal async Task Smoke()
    {
        string path=Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString()+".img");
        try {
            var jpeg = new byte[]{1,255,216,255,192,0,11,8,0,1,0,1,1,1,17,0,255,218,0,8,1,1,0,0,63,0,42,255,217};
            File.WriteAllBytes(path,jpeg.Concat(jpeg).ToArray());
            SelectImage(path);
            await Scan();
            if(hits.Items.Count!=2 || progress.Value!=1000 || (string?)hits.Items[0].Tag!="JPEG 1")
                throw new Exception("GUI scan failed: "+log.Text);
            drive.SelectedItem=path[..2]; hits.Items[0].Checked=true; hits.Items[1].Checked=true; UpdateUI();
            if(SelectionText()!="JPEG 1\nJPEG 30") throw new Exception("Wrong selection");
            if(!export.Enabled) throw new Exception("Selection failed");
            theme.PerformClick();
            if(!dark) throw new Exception("Theme failed");
            int code=await Run(new[]{"--export-batch",path[..2],path},SelectionText());
            if(code==0 || !log.Text.Contains("PermissionDenied")) throw new Exception("Same-volume rejection failed: "+log.Text);
        } finally {guard?.Dispose();guard=null;File.Delete(path);}
    }
}

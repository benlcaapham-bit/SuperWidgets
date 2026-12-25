using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
using VB = Microsoft.VisualBasic.FileIO;

namespace SuperWidgets
{
    // Luồng nền lấy icon và ảnh thu nhỏ.
    class Thumbs
    {
        [ComImport, Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IFactory { [PreserveSig] int GetImage(SIZE size, int flags, out IntPtr hbmp); }
        [StructLayout(LayoutKind.Sequential)] struct SIZE { public int cx, cy; }
        [StructLayout(LayoutKind.Sequential)] struct BITMAP { public int type, width, height, widthBytes; public short planes, bpp; public IntPtr bits; }
        [StructLayout(LayoutKind.Sequential)] struct INFO { public int size, width, height; public short planes, bpp; public int comp, img, xp, yp, used, imp, c0; }
        [DllImport("shell32", CharSet = CharSet.Unicode, PreserveSig = true)] static extern int SHCreateItemFromParsingName(string p, IntPtr bc, [In] ref Guid iid, out IFactory f);
        [DllImport("gdi32")] static extern bool DeleteObject(IntPtr h);
        [DllImport("gdi32")] static extern int GetObject(IntPtr h, int cb, out BITMAP b);
        [DllImport("user32")] static extern IntPtr GetDC(IntPtr w);
        [DllImport("user32")] static extern int ReleaseDC(IntPtr w, IntPtr dc);
        [DllImport("gdi32")] static extern int GetDIBits(IntPtr dc, IntPtr bmp, int start, int lines, IntPtr bits, ref INFO bi, int usage);

        class Entry { public Bitmap Image; public long Have = -1, Want = -1; }
        readonly Dictionary<string, Entry> cache = new Dictionary<string, Entry>();
        readonly Queue<string> queue = new Queue<string>();
        readonly int size; readonly Action ready;
        bool stop; int done;

        public Thumbs(int size, Action ready)
        {
            this.size = size; this.ready = ready;
            Thread t = new Thread(Run); t.IsBackground = true; t.SetApartmentState(ApartmentState.STA); t.Start();
        }

        public Bitmap Get(string path, long stamp)
        {
            lock (queue)
            {
                Entry e;
                if (!cache.TryGetValue(path, out e)) cache[path] = e = new Entry();
                if (e.Want != stamp) { e.Want = stamp; queue.Enqueue(path); Monitor.Pulse(queue); }
                return e.Image; // file vừa đổi: giữ ảnh cũ tới khi có ảnh mới
            }
        }
        public int Waiting { get { lock (queue) { int n = 0; foreach (Entry e in cache.Values) if (e.Have != e.Want) n++; return n; } } }
        // Đổi thư mục: bỏ phần chưa tải. Ảnh cũ để bộ dọn rác thu hồi vì có thể đang được vẽ.
        public void Clear() { lock (queue) { queue.Clear(); cache.Clear(); } }
        public void Keep(HashSet<string> paths) { lock (queue) foreach (string k in new List<string>(cache.Keys)) if (!paths.Contains(k)) cache.Remove(k); }
        public void Stop() { lock (queue) { stop = true; Monitor.Pulse(queue); } }

        void Run()
        {
            while (true)
            {
                string k; bool last; Entry e; long want = 0;
                lock (queue) { while (queue.Count == 0 && !stop) Monitor.Wait(queue); if (stop) return; k = queue.Dequeue(); last = queue.Count == 0; if (cache.TryGetValue(k, out e)) want = e.Want; }
                if (e == null) { if (last) ready(); continue; }
                Bitmap b = null;
                try { b = Load(k); }
                catch (Exception ex) { Debug.WriteLine(ex); } // tiện ích xem trước của bên thứ ba có thể ném bất kỳ lỗi nào
                lock (queue) { e.Image = b; e.Have = want; }
                if (last || ++done % 8 == 0) ready();
            }
        }

        Bitmap Load(string path)
        {
            Guid iid = typeof(IFactory).GUID; IFactory f; IntPtr hb;
            if (SHCreateItemFromParsingName(path, IntPtr.Zero, ref iid, out f) != 0) return null;
            int hr = f.GetImage(new SIZE { cx = size, cy = size }, 0, out hb);
            Marshal.ReleaseComObject(f);
            if (hr != 0) return null;
            try
            {
                BITMAP bm; GetObject(hb, Marshal.SizeOf(typeof(BITMAP)), out bm);
                int[] px = new int[bm.width * bm.height];
                INFO bi = new INFO { size = 40, width = bm.width, height = -bm.height, planes = 1, bpp = 32 };
                IntPtr dc = GetDC(IntPtr.Zero);
                GCHandle pin = GCHandle.Alloc(px, GCHandleType.Pinned);
                try { GetDIBits(dc, hb, 0, bm.height, pin.AddrOfPinnedObject(), ref bi, 0); } finally { pin.Free(); ReleaseDC(IntPtr.Zero, dc); }
                bool alpha = bm.bpp == 32 && Array.Exists(px, delegate(int v) { return (v & unchecked((int)0xFF000000)) != 0; });
                if (!alpha) for (int i = 0; i < px.Length; i++) px[i] |= unchecked((int)0xFF000000);
                Bitmap r = new Bitmap(bm.width, bm.height, PixelFormat.Format32bppArgb);
                BitmapData d = r.LockBits(new Rectangle(0, 0, bm.width, bm.height), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
                Marshal.Copy(px, 0, d.Scan0, px.Length);
                r.UnlockBits(d);
                return r;
            }
            finally { DeleteObject(hb); }
        }
    }

    class FilesCard : Widget
    {
        [DllImport("shlwapi", CharSet = CharSet.Unicode)] static extern int StrCmpLogicalW(string a, string b);
        [DllImport("shell32", CharSet = CharSet.Unicode)] static extern int SHObjectProperties(IntPtr h, int type, string path, string page);
        [DllImport("user32")] static extern bool AllowSetForegroundWindow(int pid);

        class Item { public string Name, Path; public bool Dir; public long Stamp; }

        static readonly string Desk = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
        static readonly string Common = Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory);
        readonly List<FileSystemWatcher> watch = new List<FileSystemWatcher>();
        readonly System.Windows.Forms.Timer later = new System.Windows.Forms.Timer();
        readonly Thumbs thumbs;
        List<Item> items = new List<Item>();
        string dir = Desk, error;
        int row, wheel;
        string selected;
        Item armed; Point from; bool dragging;

        public FilesCard(Host h) : base(h, "files", "File", 560, 446)
        {
            thumbs = new Thumbs(S(48), delegate { if (IsHandleCreated && !IsDisposed) try { BeginInvoke((Action)Redraw); } catch (InvalidOperationException) { } });
            later.Interval = 250; later.Tick += delegate { later.Stop(); Reload(); Redraw(); };
        }

        public override void Start() { AllowDrop = !Config.ReadOnly; Go(Desk); }
        public override void Stop() { later.Stop(); Unwatch(); thumbs.Stop(); }
        public int Waiting { get { return thumbs.Waiting; } }

        bool Root { get { return string.Equals(dir, Desk, StringComparison.OrdinalIgnoreCase); } }

        void Go(string to)
        {
            dir = to; row = 0; selected = null;
            thumbs.Clear(); Unwatch();
            Reload(); Watch(dir); if (Root) Watch(Common);
            Redraw();
        }

        void Unwatch() { foreach (FileSystemWatcher w in watch) w.Dispose(); watch.Clear(); }
        void Watch(string d)
        {
            try
            {
                FileSystemWatcher w = new FileSystemWatcher(d);
                w.NotifyFilter = NotifyFilters.FileName | NotifyFilters.DirectoryName | NotifyFilters.LastWrite;
                Action poke = delegate { if (IsHandleCreated && !IsDisposed) try { BeginInvoke((Action)delegate { if (!later.Enabled) later.Start(); }); } catch (InvalidOperationException) { } };
                w.Created += delegate { poke(); }; w.Deleted += delegate { poke(); }; w.Renamed += delegate { poke(); }; w.Changed += delegate { poke(); }; w.Error += delegate { poke(); };
                w.EnableRaisingEvents = true;
                watch.Add(w);
            }
            catch (ArgumentException) { }
            catch (IOException) { }
        }

        void Reload()
        {
            List<Item> l = new List<Item>(); error = null;
            foreach (string d in Root && Common.Length > 0 ? new[] { Desk, Common } : new[] { dir })
            {
                try
                {
                    foreach (FileSystemInfo f in new DirectoryInfo(d).GetFileSystemInfos())
                    {
                        if ((f.Attributes & (FileAttributes.Hidden | FileAttributes.System)) != 0) continue;
                        bool folder = (f.Attributes & FileAttributes.Directory) != 0;
                        string e = f.Extension.ToLowerInvariant();
                        l.Add(new Item { Path = f.FullName, Dir = folder, Stamp = f.LastWriteTimeUtc.Ticks, Name = !folder && (e == ".lnk" || e == ".url") ? Path.GetFileNameWithoutExtension(f.Name) : f.Name });
                    }
                }
                catch (UnauthorizedAccessException) { error = "Windows không cho xem thư mục này"; }
                catch (DirectoryNotFoundException) { if (d == dir) error = "Thư mục không còn"; }
                catch (IOException ex) { error = ex.Message; }
            }
            l.Sort(delegate(Item a, Item b) { return a.Dir != b.Dir ? (a.Dir ? -1 : 1) : StrCmpLogicalW(a.Name, b.Name); });
            items = l;
            HashSet<string> keep = new HashSet<string>(); foreach (Item i in l) keep.Add(i.Path);
            thumbs.Keep(keep);
            row = Math.Max(0, Math.Min(row, MaxRow));
        }

        const int CellW = 88, CellH = 96, Head = 50;
        int Cols { get { return Math.Max(1, (Card.Width - S(24)) / S(CellW)); } }
        int Rows { get { return Math.Max(1, (Card.Height - S(Head) - S(12)) / S(CellH)); } }
        int MaxRow { get { return Math.Max(0, (items.Count + Cols - 1) / Cols - Rows); } }
        Rectangle Cell(int i)
        {
            float w = (Card.Width - S(24)) / (float)Cols;
            return new Rectangle(S(12) + (int)(i % Cols * w), S(Head) + (i / Cols - row) * S(CellH), (int)w, S(CellH));
        }
        Item At(Point p)
        {
            if (p.Y < S(Head)) return null;
            for (int i = row * Cols; i < items.Count && i < (row + Rows) * Cols; i++) if (Cell(i).Contains(p)) return items[i];
            return null;
        }

        static bool SuperFind()
        {
            EventWaitHandle ev;
            if (!EventWaitHandle.TryOpenExisting(@"Local\SuperFind.Show", out ev)) return false;
            ev.Close(); return true;
        }

        public override void Draw(Graphics g, Rectangle r)
        {
            int x = S(18);
            if (!Root)
            {
                Rectangle back = new Rectangle(S(12), S(12), S(32), S(32));
                Button(g, back, "back", delegate { DirectoryInfo up = Directory.GetParent(dir); Go(up == null || string.Equals(up.FullName, Common, StringComparison.OrdinalIgnoreCase) ? Desk : up.FullName); });
                using (Pen p = new Pen(theme.Text, 2 * Z))
                {
                    p.StartCap = p.EndCap = LineCap.Round; p.LineJoin = LineJoin.Round;
                    float cx = back.X + back.Width / 2f, cy = back.Y + back.Height / 2f;
                    g.DrawLines(p, new[] { new PointF(cx + 3 * Z, cy - 6 * Z), new PointF(cx - 3 * Z, cy), new PointF(cx + 3 * Z, cy + 6 * Z) });
                }
                x = S(52);
            }
            int right = r.Width - S(16);
            if (SuperFind())
            {
                Rectangle f = new Rectangle(right - S(32), S(12), S(32), S(32));
                Button(g, f, "find", OpenSuperFind);
                using (Pen p = new Pen(theme.Text, 2 * Z))
                {
                    p.StartCap = p.EndCap = LineCap.Round;
                    float cx = f.X + f.Width / 2f, cy = f.Y + f.Height / 2f;
                    g.DrawEllipse(p, cx - 7 * Z, cy - 7 * Z, 10 * Z, 10 * Z); g.DrawLine(p, cx + 1.8f * Z, cy + 1.8f * Z, cx + 6.5f * Z, cy + 6.5f * Z);
                }
                right = f.X - S(8);
            }
            string title = Root ? "Desktop" : new DirectoryInfo(dir).Name;
            string n = items.Count + " mục";
            T(g, n, F(12), new Rectangle(right - S(80), S(12), S(80), S(32)), theme.Dim, TextFormatFlags.Right);
            T(g, title, F(16, true), new Rectangle(x, S(12), right - S(88) - x, S(32)), theme.Text);
            if (items.Count == 0)
            {
                T(g, error ?? "Thư mục trống", F(13), new Rectangle(0, S(Head), r.Width, r.Height - S(Head) * 2), theme.Dim, TextFormatFlags.HorizontalCenter);
                return;
            }
            int ic = S(48);
            for (int i = row * Cols; i < items.Count && i < (row + Rows) * Cols; i++)
            {
                Item it = items[i]; Rectangle c = Cell(i);
                if (it.Path == selected) Glass.FillRound(g, theme.Dark ? Color.FromArgb(34, 255, 255, 255) : Color.FromArgb(24, 0, 0, 0), Rectangle.Inflate(c, -S(2), -S(1)), S(14));
                Bitmap b = thumbs.Get(it.Path, it.Stamp);
                Rectangle box = new Rectangle(c.X + (c.Width - ic) / 2, c.Y + S(6), ic, ic);
                if (b != null)
                {
                    float k = Math.Min(1, Math.Min(ic / (float)b.Width, ic / (float)b.Height)), w = b.Width * k, h = b.Height * k;
                    g.DrawImage(b, new RectangleF(box.X + (ic - w) / 2, box.Y + (ic - h) / 2, w, h));
                }
                Wrap(g, it.Name, F(11.5f), new Rectangle(c.X + S(3), c.Y + S(58), c.Width - S(6), S(33)), theme.Text, true);
            }
            if (MaxRow > 0)
            {
                int total = MaxRow + Rows, area = Rows * S(CellH), h = Math.Max(S(24), area * Rows / total);
                Glass.FillRound(g, Color.FromArgb(110, theme.Dim), new RectangleF(r.Width - S(9), S(Head) + (area - h) * row / (float)MaxRow, S(4), h), S(2));
            }
        }

        void OpenSuperFind()
        {
            EventWaitHandle ev;
            if (!EventWaitHandle.TryOpenExisting(@"Local\SuperFind.Show", out ev)) return;
            AllowSetForegroundWindow(-1);
            ev.Set(); ev.Close();
        }

        protected override void OnMouseWheel(MouseEventArgs e)
        {
            base.OnMouseWheel(e);
            wheel += e.Delta;
            int n = wheel / 120; wheel -= n * 120;
            int to = Math.Max(0, Math.Min(MaxRow, row - n));
            if (to != row) { row = to; Redraw(); }
        }

        protected override bool Press(Point p, MouseEventArgs e)
        {
            Item it = At(p);
            string s = it == null ? null : it.Path;
            if (s != selected) { selected = s; Redraw(); }
            if (it == null) return false;
            if (e.Clicks == 2) { armed = null; Open(it); return true; }
            armed = it; from = p;
            return true;
        }

        protected override bool Drag(Point p, MouseEventArgs e)
        {
            if (armed == null) return false;
            if (e.Button != MouseButtons.Left) { armed = null; return false; }
            if (Math.Abs(p.X - from.X) + Math.Abs(p.Y - from.Y) < S(8)) return true;
            DataObject d = new DataObject(DataFormats.FileDrop, new[] { armed.Path });
            armed = null;
            dragging = true;
            try { DoDragDrop(d, DragDropEffects.Copy | DragDropEffects.Move | DragDropEffects.Link); } finally { dragging = false; }
            return true;
        }

        void Try(Action a)
        {
            try { a(); }
            catch (Win32Exception ex) { if (ex.NativeErrorCode != 1223) Fail(ex); }
            catch (OperationCanceledException) { } // người dùng bấm Huỷ
            catch (IOException ex) { Fail(ex); }
            catch (UnauthorizedAccessException ex) { Fail(ex); }
            catch (ExternalException ex) { Fail(ex); }
            catch (ArgumentException ex) { Fail(ex); }
            catch (NotSupportedException ex) { Fail(ex); }
            catch (InvalidOperationException ex) { Fail(ex); } // ví dụ chép thư mục vào chính nó
        }
        static void Fail(Exception ex) { MessageBox.Show(ex.Message, "SuperWidgets", MessageBoxButtons.OK, MessageBoxIcon.Warning); }

        void Open(Item it)
        {
            if (it.Dir) { Go(it.Path); return; }
            Try(delegate
            {
                ProcessStartInfo si = new ProcessStartInfo(it.Path); si.UseShellExecute = true; si.WorkingDirectory = Path.GetDirectoryName(it.Path);
                using (Process.Start(si)) { }
            });
        }

        protected override ContextMenuStrip MenuAt(Point p)
        {
            Item it = At(p);
            if (it == null)
            {
                if (p.Y < S(Head)) return base.MenuAt(p);
                ContextMenuStrip e = new ContextMenuStrip();
                e.Items.Add("Dán", null, delegate { Paste(); }).Enabled = Clipboard.ContainsFileDropList();
                e.Items.Add("Mở trong File Explorer", null, delegate { Try(delegate { using (Process.Start(new ProcessStartInfo(dir) { UseShellExecute = true })) { } }); });
                return e;
            }
            selected = it.Path; Redraw();
            ContextMenuStrip m = new ContextMenuStrip();
            m.Items.Add("Mở", null, delegate { Open(it); });
            m.Items.Add("Mở vị trí trong File Explorer", null, delegate { Try(delegate { using (Process.Start("explorer.exe", "/select,\"" + it.Path + "\"")) { } }); });
            m.Items.Add(new ToolStripSeparator());
            m.Items.Add("Chép", null, delegate { Try(delegate { var l = new System.Collections.Specialized.StringCollection(); l.Add(it.Path); Clipboard.SetFileDropList(l); }); });
            m.Items.Add("Chép đường dẫn", null, delegate { Try(delegate { Clipboard.SetText(it.Path); }); });
            m.Items.Add("Đổi tên…", null, delegate { Rename(it); });
            m.Items.Add("Cho vào Thùng rác", null, delegate { Recycle(it); });
            m.Items.Add(new ToolStripSeparator());
            m.Items.Add("Thuộc tính", null, delegate { SHObjectProperties(IntPtr.Zero, 2, it.Path, null); });
            return m;
        }

        void Paste()
        {
            Try(delegate
            {
                if (!Clipboard.ContainsFileDropList()) return;
                List<string> l = new List<string>();
                foreach (string s in Clipboard.GetFileDropList()) l.Add(s);
                MemoryStream fx = Clipboard.GetData("Preferred DropEffect") as MemoryStream; // Ctrl+X trong Explorer
                bool cut = fx != null && fx.Length >= 4 && (fx.ToArray()[0] & 2) != 0;
                CopyIn(l.ToArray(), cut);
                if (cut) Clipboard.Clear();
            });
        }

        // Windows tự hiện hộp thoại xác nhận nếu file quá lớn hoặc ổ không có Thùng rác
        void Recycle(Item it)
        {
            Try(delegate
            {
                if (it.Dir) VB.FileSystem.DeleteDirectory(it.Path, VB.UIOption.AllDialogs, VB.RecycleOption.SendToRecycleBin);
                else VB.FileSystem.DeleteFile(it.Path, VB.UIOption.AllDialogs, VB.RecycleOption.SendToRecycleBin);
            });
        }

        public static string RenameTarget(string path, string shown, string wanted)
        {
            string old = Path.GetFileName(path), hidden = old.StartsWith(shown, StringComparison.Ordinal) ? old.Substring(shown.Length) : ""; // đuôi .lnk đang được giấu
            wanted = wanted.Trim();
            if (wanted.Length == 0 || wanted.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0) throw new ArgumentException("Tên không được để trống hoặc chứa các ký tự \\ / : * ? \" < > |");
            return Path.Combine(Path.GetDirectoryName(path), wanted + hidden);
        }

        // Đổi tên, không bao giờ ghi đè thứ đã có
        public static void MoveTo(string path, string to, bool folder)
        {
            if (!folder) { File.Move(path, to); return; }
            if (!string.Equals(to, path, StringComparison.OrdinalIgnoreCase)) { Directory.Move(path, to); return; }
            // Chỉ đổi chữ hoa/thường: .NET không cho đổi thẳng nên đi qua một tên tạm
            string mid = to + ".sw" + Environment.TickCount;
            Directory.Move(path, mid);
            try { Directory.Move(mid, to); } catch (IOException) { Directory.Move(mid, path); throw; }
        }

        void Rename(Item it)
        {
            using (Form f = new Form())
            using (TextBox t = new TextBox())
            using (Button ok = new Button())
            {
                f.Text = "Đổi tên"; f.FormBorderStyle = FormBorderStyle.FixedDialog; f.MaximizeBox = f.MinimizeBox = false; f.StartPosition = FormStartPosition.CenterScreen; f.TopMost = true;
                f.Font = new Font("Segoe UI", 10); f.ClientSize = new Size(S(380), S(96));
                t.SetBounds(S(16), S(16), S(348), S(28)); t.Text = it.Name;
                ok.Text = "Đổi tên"; ok.SetBounds(S(264), S(54), S(100), S(30)); ok.DialogResult = DialogResult.OK;
                f.Controls.Add(t); f.Controls.Add(ok); f.AcceptButton = ok;
                int dot = it.Dir ? -1 : it.Name.LastIndexOf('.');
                f.Shown += delegate { f.Activate(); t.Focus(); t.Select(0, dot > 0 ? dot : it.Name.Length); };
                if (f.ShowDialog() != DialogResult.OK) return;
                Try(delegate
                {
                    string to = RenameTarget(it.Path, it.Name, t.Text);
                    if (string.Equals(to, it.Path, StringComparison.Ordinal)) return;
                    MoveTo(it.Path, to, it.Dir);
                });
            }
        }

        // ---------- Thả file vào ----------

        protected override void OnDragOver(DragEventArgs e) { base.OnDragOver(e); e.Effect = !dragging && e.Data.GetDataPresent(DataFormats.FileDrop) && (e.AllowedEffect & DragDropEffects.Copy) != 0 ? DragDropEffects.Copy : DragDropEffects.None; }
        protected override void OnDragDrop(DragEventArgs e)
        {
            base.OnDragDrop(e);
            string[] l = e.Data.GetData(DataFormats.FileDrop) as string[];
            if (l == null || l.Length == 0) return;
            // File kéo từ 7-Zip… nằm trong thư mục tạm và bị xoá ngay sau khi thả, nên phải chép trước khi trả lời
            if (l[0].StartsWith(Path.GetTempPath(), StringComparison.OrdinalIgnoreCase)) CopyIn(l).Join();
            else BeginInvoke((Action)delegate { CopyIn(l); });
        }

        Thread CopyIn(string[] paths, bool move = false)
        {
            string to = dir;
            Thread t = new Thread(delegate()
            {
                foreach (string p in paths)
                    Try(delegate
                    {
                        string name = Path.GetFileName(p.TrimEnd('\\'));
                        if (name.Length == 0 || string.Equals(Path.GetDirectoryName(p.TrimEnd('\\')), to, StringComparison.OrdinalIgnoreCase)) return; // đã ở đây rồi
                        if (string.Equals(to, Desk, StringComparison.OrdinalIgnoreCase) && string.Equals(Path.GetDirectoryName(p.TrimEnd('\\')), Common, StringComparison.OrdinalIgnoreCase)) return;
                        string dst = Path.Combine(to, name);
                        if (move) { if (Directory.Exists(p)) VB.FileSystem.MoveDirectory(p, dst, VB.UIOption.AllDialogs); else VB.FileSystem.MoveFile(p, dst, VB.UIOption.AllDialogs); }
                        else if (Directory.Exists(p)) VB.FileSystem.CopyDirectory(p, dst, VB.UIOption.AllDialogs); else VB.FileSystem.CopyFile(p, dst, VB.UIOption.AllDialogs);
                    });
            });
            t.SetApartmentState(ApartmentState.STA); t.Start();
            return t;
        }
    }
}

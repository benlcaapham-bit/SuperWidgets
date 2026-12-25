using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Threading;
using Path = System.IO.Path;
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

        class Entry { public BitmapSource Image; public long Have = -1, Want = -1; }
        readonly Dictionary<string, Entry> cache = new Dictionary<string, Entry>();
        readonly Queue<string> queue = new Queue<string>();
        readonly int size, flags; readonly Action ready;
        bool stop; int done;

        // flags 4 = chỉ icon, không lấy ảnh xem trước
        public Thumbs(int size, Action ready, int flags = 0)
        {
            this.flags = flags; this.size = size; this.ready = ready;
            Thread t = new Thread(Run); t.IsBackground = true; t.SetApartmentState(ApartmentState.STA); t.Start();
        }

        public BitmapSource Get(string path, long stamp)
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
                BitmapSource b = null;
                try { b = Load(k); }
                catch (Exception ex) { Debug.WriteLine(ex); } // tiện ích xem trước của bên thứ ba có thể ném bất kỳ lỗi nào
                lock (queue) { e.Image = b; e.Have = want; }
                if (last || ++done % 8 == 0) ready();
            }
        }

        BitmapSource Load(string path)
        {
            Guid iid = typeof(IFactory).GUID; IFactory f; IntPtr hb;
            if (SHCreateItemFromParsingName(path, IntPtr.Zero, ref iid, out f) != 0) return null;
            int hr = f.GetImage(new SIZE { cx = size, cy = size }, flags, out hb);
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
                BitmapSource r = BitmapSource.Create(bm.width, bm.height, 96, 96, PixelFormats.Bgra32, null, px, bm.width * 4);
                r.Freeze();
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
        class Cell { public Item It; public Tap Box; public Image Pic; public int Index; }

        static readonly string Desk = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
        static readonly string Common = Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory);
        const double W = 560, H = 446, HeadH = 52, CW = 88.6, CH = 95, IconSize = 50; const int Cols = 6;
        readonly List<FileSystemWatcher> watch = new List<FileSystemWatcher>();
        readonly DispatcherTimer later = new DispatcherTimer();
        readonly Thumbs thumbs;
        List<Item> items = new List<Item>();
        string dir = Desk, error, selected; bool dragging;

        readonly Grid view = new Grid(); readonly TextBlock title, count, empty; readonly Tap back, find; readonly Border grip = new Border(); readonly Spring backShow;
        Canvas sheet; TranslateTransform slide; readonly Dictionary<int, Cell> cells = new Dictionary<int, Cell>();
        readonly Spring scroll, gripShow; readonly GradientStop fadeTop = new GradientStop(Colors.Black, 0), fadeBottom = new GradientStop(Colors.Black, 1);

        public FilesCard(Host h) : base(h, "files", W, H, 34)
        {
            thumbs = new Thumbs((int)Math.Round(IconSize * h.Zoom * Dpi), delegate { Dispatcher.BeginInvoke((Action)Pictures); });
            later.Interval = TimeSpan.FromMilliseconds(250); later.Tick += delegate { later.Stop(); Reload(); };
            back = Ui.At(Root, new Tap(Pal.Fill, 17, 0.7), 14, 10, 34, 34); back.Children.Add(Ui.Icon("M6,0 L0,6 L6,12", Pal.Text, 2.2));
            back.Click += delegate { DirectoryInfo up = Directory.GetParent(dir); Go(up == null || string.Equals(up.FullName, Common, StringComparison.OrdinalIgnoreCase) ? Desk : up.FullName, -1); };
            title = Ui.At(Root, Ui.Text("Desktop", 17, true, Pal.Text), 20, 10, 330, 34); TranslateTransform tt = new TranslateTransform(); title.RenderTransform = tt;
            backShow = new Spring(0, 0.36, 0.84, delegate(double v) { back.Opacity = Math.Max(0, Math.Min(1, v)); tt.X = 36 * v; }); back.Opacity = 0; back.IsHitTestVisible = false;
            count = Ui.At(Root, Ui.Text("", 12, false, Pal.Dim), 410, 10, 90, 34); count.TextAlignment = TextAlignment.Right;
            find = Ui.At(Root, new Tap(Pal.Fill, 17, 0), W - 48, 10, 34, 34); find.Children.Add(Ui.Icon("M5.5,0 A5.5,5.5 0 1 1 5.4,0 M9.6,9.6 L14,14", Pal.Text, 2)); find.Click += OpenSuperFind;
            Ui.At(Root, view, 0, HeadH, W, H - HeadH - 6); view.ClipToBounds = true; view.Background = Brushes.Transparent;
            LinearGradientBrush m = new LinearGradientBrush(); m.StartPoint = new Point(0, 0); m.EndPoint = new Point(0, 1);
            m.GradientStops.Add(fadeTop); m.GradientStops.Add(new GradientStop(Colors.Black, 0.055)); m.GradientStops.Add(new GradientStop(Colors.Black, 0.945)); m.GradientStops.Add(fadeBottom); view.OpacityMask = m;
            empty = Ui.At(Root, Ui.Text("", 14, false, Pal.Dim), 0, HeadH, W, H - HeadH * 2); empty.TextAlignment = TextAlignment.Center;
            grip.Background = Pal.Dim; grip.CornerRadius = new CornerRadius(2); grip.IsHitTestVisible = false; Ui.At(Root, grip, W - 9, HeadH, 4, 40);
            scroll = new Spring(0, 0.34, 1, delegate { Scrolled(); }); gripShow = new Spring(0, 0.5, 1, delegate(double v) { grip.Opacity = 0.55 * Math.Max(0, Math.Min(1, v)); }); grip.Opacity = 0;
            Root.MouseWheel += Wheel;
            Root.MouseEnter += delegate { if (Max > 0) gripShow.To(1); }; Root.MouseLeave += delegate { gripShow.To(0); };
            Root.DragOver += delegate(object s, DragEventArgs e) { e.Handled = true; bool ok = !dragging && e.Data.GetDataPresent(DataFormats.FileDrop) && (e.AllowedEffects & DragDropEffects.Copy) != 0; e.Effects = ok ? DragDropEffects.Copy : DragDropEffects.None; if (ok) { Point p = e.GetPosition(this); px.To(p.X); py.To(p.Y); glow.To(1.6); } };
            Root.DragLeave += delegate { glow.To(0); };
            Root.Drop += Dropped;
        }

        public override void Start() { Root.AllowDrop = true; Go(Desk, 0); }
        public override void Stop() { later.Stop(); Unwatch(); thumbs.Stop(); }
        public override void Tick() { bool on = SuperFind(); if ((find.Visibility == Visibility.Visible) != on) find.Visibility = on ? Visibility.Visible : Visibility.Hidden; }

        bool Root0 { get { return string.Equals(dir, Desk, StringComparison.OrdinalIgnoreCase); } }

        void Go(string to, int way)
        {
            dir = to; selected = null;
            thumbs.Clear(); Unwatch(); items = new List<Item>(); error = null; Watch(dir); if (Root0) Watch(Common);
            title.Text = Root0 ? "Desktop" : new DirectoryInfo(dir).Name;
            backShow.To(Root0 ? 0 : 1); back.IsHitTestVisible = !Root0;
            // Vào thư mục thì trang mới trượt từ phải sang, quay lại thì ngược lại
            Canvas old = sheet; cells.Clear();
            Grid page = new Grid(); page.IsHitTestVisible = true; sheet = new Canvas(); slide = new TranslateTransform(); sheet.RenderTransform = slide; page.Children.Add(sheet);
            scroll.Jump(0); drawn = round; Layout(); drawn = -1;
            Ui.Swap(view, page, way * 70, 0);
            Reload();
        }

        void Unwatch() { foreach (FileSystemWatcher w in watch) w.Dispose(); watch.Clear(); }
        void Watch(string d)
        {
            try
            {
                FileSystemWatcher w = new FileSystemWatcher(d);
                w.NotifyFilter = NotifyFilters.FileName | NotifyFilters.DirectoryName | NotifyFilters.LastWrite;
                Action poke = delegate { Dispatcher.BeginInvoke((Action)delegate { if (!Leaving && !later.IsEnabled) later.Start(); }); };
                w.Created += delegate { poke(); }; w.Deleted += delegate { poke(); }; w.Renamed += delegate { poke(); }; w.Changed += delegate { poke(); }; w.Error += delegate { poke(); };
                w.EnableRaisingEvents = true;
                watch.Add(w);
            }
            catch (ArgumentException) { }
            catch (IOException) { }
        }

        int round, drawn = -1;
        void Reload()
        {
            string at = dir; bool root = Root0; int my = ++round;
            Thread t = new Thread(delegate()
            {
                string err; List<Item> l = Read(at, root, out err);
                Dispatcher.BeginInvoke((Action)delegate
                {
                    if (my != round || Leaving) return; // đã sang thư mục khác
                    items = l; error = err;
                    HashSet<string> keep = new HashSet<string>(); foreach (Item i in l) keep.Add(i.Path);
                    thumbs.Keep(keep); Layout();
                });
            });
            t.IsBackground = true; t.Start();
        }

        static List<Item> Read(string dir, bool root, out string error)
        {
            List<Item> l = new List<Item>(); error = null;
            foreach (string d in root && Common.Length > 0 ? new[] { Desk, Common } : new[] { dir })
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
            return l;
        }

        double ViewH { get { return H - HeadH - 6; } }
        double Max { get { return Math.Max(0, (items.Count + Cols - 1) / Cols * CH + 8 - ViewH); } }

        void Layout()
        {
            count.Text = items.Count == 0 ? "" : items.Count + " mục"; empty.Text = items.Count > 0 || round == drawn ? "" : error ?? "Thư mục trống";
            foreach (int k in new List<int>(cells.Keys))
            {
                Cell c = cells[k];
                if (k < items.Count && items[k].Path == c.It.Path && items[k].Name == c.It.Name) { c.It = items[k]; continue; }
                sheet.Children.Remove(c.Box); cells.Remove(k);
            }
            if (scroll.Target > Max) scroll.To(Max);
            Scrolled(); Pictures();
        }

        // Chỉ tạo những ô đang thấy, thư mục hàng nghìn file vẫn cuộn nhẹ
        void Scrolled()
        {
            if (sheet == null) return;
            double y = scroll.Value, max = Max;
            slide.Y = 4 - y;
            int a = Math.Max(0, (int)Math.Floor((y - CH) / CH)) * Cols, b = Math.Min(items.Count, ((int)Math.Ceiling((y + ViewH) / CH) + 1) * Cols); bool fresh = false;
            foreach (int k in new List<int>(cells.Keys)) if (k < a || k >= b) { sheet.Children.Remove(cells[k].Box); cells.Remove(k); }
            for (int k = a; k < b; k++) if (!cells.ContainsKey(k)) { cells[k] = Make(items[k], k); fresh = true; }
            if (fresh) Pictures();
            fadeTop.Color = Color.FromArgb((byte)(255 * (1 - Math.Max(0, Math.Min(1, y / 24)))), 0, 0, 0);
            fadeBottom.Color = Color.FromArgb((byte)(255 * (1 - Math.Max(0, Math.Min(1, (max - y) / 24)))), 0, 0, 0);
            if (max > 0) { double h = Math.Max(26, ViewH * ViewH / (max + ViewH)); grip.Height = h; grip.Margin = new Thickness(W - 9, HeadH + 4 + (ViewH - 12 - h) * Math.Max(0, Math.Min(1, y / max)), 0, 0); } else grip.Height = 0;
        }

        Cell Make(Item it, int k)
        {
            Cell c = new Cell(); c.It = it; c.Index = k;
            Tap t = c.Box = new Tap(Pal.Fill, 17, it.Path == selected ? 1 : 0); t.Width = CW - 3; t.Height = CH - 3; t.Cursor = Cursors.Arrow;
            Canvas.SetLeft(t, 14 + k % Cols * CW + 1); Canvas.SetTop(t, k / Cols * CH + 1);
            c.Pic = new Image(); c.Pic.IsHitTestVisible = false; c.Pic.Stretch = Stretch.Uniform; c.Pic.StretchDirection = StretchDirection.DownOnly; RenderOptions.SetBitmapScalingMode(c.Pic, BitmapScalingMode.HighQuality);
            Grid box = Ui.At(t, new Grid(), (CW - 3 - IconSize) / 2, 7, IconSize, IconSize); box.IsHitTestVisible = false; box.Children.Add(c.Pic); c.Pic.Opacity = 0;
            TextBlock n = Ui.At(t, Ui.Text(it.Name, 11.5, false, Pal.Text), 3, 60, CW - 9, 32); n.Padding = new Thickness(0); n.TextWrapping = TextWrapping.Wrap; n.TextAlignment = TextAlignment.Center; n.VerticalAlignment = VerticalAlignment.Top; n.LineHeight = 15.5; n.LineStackingStrategy = LineStackingStrategy.BlockLineHeight;
            Point from = new Point(); bool armed = false;
            t.PreviewMouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { Select(c.It.Path); from = e.GetPosition(this); armed = true; if (e.ClickCount == 2) { armed = false; Open(c.It); } };
            t.MouseMove += delegate(object s, MouseEventArgs e)
            {
                if (!armed || e.LeftButton != MouseButtonState.Pressed) { armed = false; return; }
                Point p = e.GetPosition(this); if (Math.Abs(p.X - from.X) + Math.Abs(p.Y - from.Y) < 8) return;
                armed = false; t.ReleaseMouseCapture(); dragging = true;
                try { DragDrop.DoDragDrop(t, new DataObject(DataFormats.FileDrop, new[] { c.It.Path }), DragDropEffects.Copy | DragDropEffects.Move | DragDropEffects.Link); }
                catch (COMException) { }
                finally { dragging = false; }
            };
            t.MouseRightButtonUp += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; Select(c.It.Path); ItemMenu(c.It); };
            sheet.Children.Add(t);
            return c;
        }

        void Select(string p) { if (selected == p) return; selected = p; foreach (Cell c in cells.Values) c.Box.SetRest(c.It.Path == p ? 1 : 0); }

        void Pictures()
        {
            if (Leaving) return;
            foreach (Cell c in cells.Values)
            {
                BitmapSource b = thumbs.Get(c.It.Path, c.It.Stamp);
                if (b == null || c.Pic.Source == b) continue;
                bool first = c.Pic.Source == null; c.Pic.Source = b;
                if (first) Ui.Fade(c.Pic, 1, 0.22);
            }
        }

        // Cuộn có quán tính; chạm đầu hoặc cuối thì nhún nhẹ thay vì dừng cứng
        void Wheel(object s, MouseWheelEventArgs e)
        {
            e.Handled = true;
            double to = scroll.Target - e.Delta / 120.0 * CH * 1.05, end = Math.Max(0, Math.Min(Max, to));
            if (end == scroll.Target && Math.Abs(scroll.Value - end) < 2) { scroll.Damping = 0.7; scroll.To(end, -Math.Sign(e.Delta) * 260); return; }
            scroll.Damping = 1; scroll.To(end);
        }

        static bool SuperFind()
        {
            EventWaitHandle ev;
            if (!EventWaitHandle.TryOpenExisting(@"Local\SuperFind.Show", out ev)) return false;
            ev.Close(); return true;
        }

        void OpenSuperFind()
        {
            EventWaitHandle ev;
            if (!EventWaitHandle.TryOpenExisting(@"Local\SuperFind.Show", out ev)) return;
            AllowSetForegroundWindow(-1);
            ev.Set(); ev.Close();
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
        void Fail(Exception ex) { Dispatcher.BeginInvoke((Action)delegate { GlassDialog.Say(ex.Message); }); }

        // Mở app có thể chờ lâu (UAC, ổ mạng), nên không chạy ở luồng giao diện
        void Shell(Action a) { Thread t = new Thread(delegate() { Try(a); }); t.SetApartmentState(ApartmentState.STA); t.IsBackground = true; t.Start(); }

        void Open(Item it)
        {
            if (it.Dir) { Dispatcher.BeginInvoke((Action)delegate { Go(it.Path, 1); }); return; }
            Shell(delegate
            {
                ProcessStartInfo si = new ProcessStartInfo(it.Path); si.UseShellExecute = true; si.WorkingDirectory = Path.GetDirectoryName(it.Path);
                using (Process.Start(si)) { }
            });
        }

        static KeyValuePair<string, Action> Do(string s, Action a) { return new KeyValuePair<string, Action>(s, a); }

        protected override void Context(MouseButtonEventArgs e)
        {
            if (e.GetPosition(Root).Y < HeadH) { host.OpenPanel(); return; }
            new GlassMenu(new List<KeyValuePair<string, Action>> {
                Do("Dán", Clipboard.ContainsFileDropList() ? Paste : (Action)null),
                Do("Mở trong File Explorer", delegate { Try(delegate { using (Process.Start(new ProcessStartInfo(dir) { UseShellExecute = true })) { } }); }),
                Do("Cài đặt SuperWidgets", host.OpenPanel) }).Popup(System.Windows.Forms.Cursor.Position);
        }

        void ItemMenu(Item it)
        {
            new GlassMenu(new List<KeyValuePair<string, Action>> {
                Do("Mở", delegate { Open(it); }),
                Do("Mở vị trí trong File Explorer", delegate { Try(delegate { using (Process.Start("explorer.exe", "/select,\"" + it.Path + "\"")) { } }); }),
                Do("Chép", delegate { Try(delegate { var l = new System.Collections.Specialized.StringCollection(); l.Add(it.Path); Clipboard.SetFileDropList(l); }); }),
                Do("Chép đường dẫn", delegate { Try(delegate { Clipboard.SetText(it.Path); }); }),
                Do("Đổi tên…", delegate { Rename(it); }),
                Do("Cho vào Thùng rác", delegate { Recycle(it); }),
                Do("Thuộc tính", delegate { SHObjectProperties(IntPtr.Zero, 2, it.Path, null); }) }).Popup(System.Windows.Forms.Cursor.Position);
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
            GlassDialog.Ask("Đổi tên", it.Name, "Đổi tên", delegate(string to0) { Try(delegate
            {
                string to = RenameTarget(it.Path, it.Name, to0);
                if (!string.Equals(to, it.Path, StringComparison.Ordinal)) MoveTo(it.Path, to, it.Dir);
            }); });
        }

        // ---------- Thả file vào ----------

        void Dropped(object s, DragEventArgs e)
        {
            e.Handled = true; glow.To(0); e.Effects = DragDropEffects.None;
            string[] l = dragging ? null : e.Data.GetData(DataFormats.FileDrop) as string[];
            if (l == null || l.Length == 0) return;
            e.Effects = DragDropEffects.Copy; // luôn chỉ chép, để nơi kéo không xoá bản gốc
            // File kéo từ 7-Zip… nằm trong thư mục tạm và bị xoá ngay sau khi thả, nên phải chép trước khi trả lời
            if (l[0].StartsWith(Path.GetTempPath(), StringComparison.OrdinalIgnoreCase)) CopyIn(l).Join();
            else Dispatcher.BeginInvoke((Action)delegate { CopyIn(l); });
        }

        Thread CopyIn(string[] paths, bool move = false)
        {
            string to = dir;
            Thread t = new Thread(delegate()
            {
                bool cancelled = false;
                foreach (string p in paths)
                {
                    if (cancelled) break;
                    Try(delegate
                    {
                        string name = Path.GetFileName(p.TrimEnd('\\'));
                        if (name.Length == 0 || string.Equals(Path.GetDirectoryName(p.TrimEnd('\\')), to, StringComparison.OrdinalIgnoreCase)) return; // đã ở đây rồi
                        if (string.Equals(to, Desk, StringComparison.OrdinalIgnoreCase) && string.Equals(Path.GetDirectoryName(p.TrimEnd('\\')), Common, StringComparison.OrdinalIgnoreCase)) return;
                        string dst = Path.Combine(to, name);
                        try
                        {
                        if (move) { if (Directory.Exists(p)) VB.FileSystem.MoveDirectory(p, dst, VB.UIOption.AllDialogs); else VB.FileSystem.MoveFile(p, dst, VB.UIOption.AllDialogs); }
                        else if (Directory.Exists(p)) VB.FileSystem.CopyDirectory(p, dst, VB.UIOption.AllDialogs); else VB.FileSystem.CopyFile(p, dst, VB.UIOption.AllDialogs);
                        }
                        catch (OperationCanceledException) { cancelled = true; } // bấm Huỷ là dừng cả loạt
                    });
                }
            });
            t.SetApartmentState(ApartmentState.STA); t.Start();
            return t;
        }
    }
}

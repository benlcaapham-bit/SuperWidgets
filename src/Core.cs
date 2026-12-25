using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;
using Microsoft.Win32;

namespace SuperWidgets
{
    // Cấu hình dạng "khoá=giá trị" trong %LocalAppData%\SuperWidgets\config.ini
    static class Config
    {
        public static readonly string Dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "SuperWidgets");
        static readonly string file = Path.Combine(Dir, "config.ini");
        static readonly Dictionary<string, string> data = new Dictionary<string, string>();
        public static bool ReadOnly; // lúc kiểm thử

        public static void Load()
        {
            try
            {
                if (!File.Exists(file)) return;
                foreach (string l in File.ReadAllLines(file)) { int i = l.IndexOf('='); if (i > 0) data[l.Substring(0, i)] = l.Substring(i + 1); }
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }
        public static string Get(string k, string def) { string v; return data.TryGetValue(k, out v) ? v : def; }
        public static bool On(string k, bool def) { return Get(k, def ? "1" : "0") == "1"; }
        public static int Int(string k, int def) { int v; return int.TryParse(Get(k, ""), NumberStyles.Integer, CultureInfo.InvariantCulture, out v) ? v : def; }
        public static void Set(string k, string v)
        {
            if (v == null) data.Remove(k); else data[k] = v;
            if (ReadOnly) return;
            try
            {
                Directory.CreateDirectory(Dir);
                List<string> l = new List<string>();
                foreach (KeyValuePair<string, string> e in data) l.Add(e.Key + "=" + e.Value);
                string t = file + ".tmp";
                File.WriteAllLines(t, l.ToArray());
                if (File.Exists(file)) File.Replace(t, file, null); else File.Move(t, file);
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }
        public static void Set(string k, bool v) { Set(k, v ? "1" : "0"); }
    }

    // Hình nền được dựng đúng cách Windows đang hiển thị, để kính khúc xạ đúng phần phía sau nó.
    static class Wallpaper
    {
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern bool SystemParametersInfoW(int a, int n, StringBuilder s, int f);
        static readonly Dictionary<Rectangle, Bitmap> cache = new Dictionary<Rectangle, Bitmap>();

        [ComImport, Guid("C2CF3110-460E-4fc1-B9D0-8A1C0C9CC4BD")] class DesktopWallpaper { }
        [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
        [ComImport, Guid("B92B56A9-8B55-4E14-9A89-0199BBB6F93B"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IDesktopWallpaper
        {
            void SetWallpaper([MarshalAs(UnmanagedType.LPWStr)] string m, [MarshalAs(UnmanagedType.LPWStr)] string f);
            [PreserveSig] int GetWallpaper([MarshalAs(UnmanagedType.LPWStr)] string m, [MarshalAs(UnmanagedType.LPWStr)] out string f);
            [PreserveSig] int GetMonitorDevicePathAt(uint i, [MarshalAs(UnmanagedType.LPWStr)] out string m);
            [PreserveSig] int GetMonitorDevicePathCount(out uint n);
            [PreserveSig] int GetMonitorRECT([MarshalAs(UnmanagedType.LPWStr)] string m, out RECT r);
        }

        static readonly string Copy = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), @"Microsoft\Windows\Themes\TranscodedWallpaper");

        // Nhiều màn hình có thể dùng nhiều ảnh khác nhau
        static string FileFor(Rectangle screen)
        {
            if (Screen.AllScreens.Length < 2) return FindFile();
            try
            {
                IDesktopWallpaper w = (IDesktopWallpaper)new DesktopWallpaper();
                uint n; w.GetMonitorDevicePathCount(out n);
                for (uint i = 0; i < n; i++)
                {
                    string m, f; RECT r;
                    if (w.GetMonitorDevicePathAt(i, out m) != 0 || w.GetMonitorRECT(m, out r) != 0 || r.L != screen.X || r.T != screen.Y) continue;
                    if (w.GetWallpaper(m, out f) == 0 && !string.IsNullOrEmpty(f) && File.Exists(f)) return f;
                }
            }
            catch (COMException) { }
            catch (InvalidCastException) { }
            return FindFile();
        }

        static string FindFile()
        {
            StringBuilder sb = new StringBuilder(520);
            SystemParametersInfoW(0x73, sb.Capacity, sb, 0);
            string p = sb.ToString();
            if (p.Length == 0) return null; // nền một màu
            if (File.Exists(p)) return p;
            return File.Exists(Copy) ? Copy : null;
        }

        // Dấu vân tay để biết hình nền đã đổi (kể cả khi trình chiếu)
        public static string Stamp()
        {
            string f = "";
            foreach (Screen s in Screen.AllScreens) { string p = FileFor(s.Bounds); f += p + ":" + (p == null ? 0 : File.GetLastWriteTimeUtc(p).Ticks) + ";"; }
            object style = Registry.GetValue(@"HKEY_CURRENT_USER\Control Panel\Desktop", "WallpaperStyle", "");
            return f + "|" + style + "|" + SystemColors.Desktop.ToArgb();
        }

        public static void Reset() { foreach (Bitmap b in cache.Values) b.Dispose(); cache.Clear(); }

        public static Bitmap For(Rectangle screen)
        {
            Bitmap b;
            if (cache.TryGetValue(screen, out b)) return b;
            b = new Bitmap(screen.Width, screen.Height, PixelFormat.Format32bppRgb);
            using (Graphics g = Graphics.FromImage(b))
            {
                g.Clear(SystemColors.Desktop);
                string f = FileFor(screen);
                if (f != null && !TryPaint(g, f, screen)) TryPaint(g, Copy, screen); // HEIC…: dùng bản Windows đã chuyển đổi
            }
            cache[screen] = b;
            return b;
        }

        static bool TryPaint(Graphics g, string f, Rectangle screen)
        {
            try
            {
                using (FileStream s = new FileStream(f, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (Image img = Image.FromStream(s, false, false)) Paint(g, img, screen);
                return true;
            }
            catch (IOException) { }
            catch (ArgumentException) { }
            catch (OutOfMemoryException) { }
            catch (UnauthorizedAccessException) { }
            return false;
        }

        static void Paint(Graphics g, Image img, Rectangle screen)
        {
            Size s = screen.Size;
            string style = Convert.ToString(Registry.GetValue(@"HKEY_CURRENT_USER\Control Panel\Desktop", "WallpaperStyle", "10"));
            bool tile = Convert.ToString(Registry.GetValue(@"HKEY_CURRENT_USER\Control Panel\Desktop", "TileWallpaper", "0")) == "1";
            g.InterpolationMode = InterpolationMode.HighQualityBilinear;
            g.PixelOffsetMode = PixelOffsetMode.Half;
            float w = img.Width, h = img.Height, k;
            if (tile) { using (TextureBrush t = new TextureBrush(img)) g.FillRectangle(t, 0, 0, s.Width, s.Height); return; }
            if (style == "22") // trải một ảnh qua mọi màn hình
            {
                Rectangle v = SystemInformation.VirtualScreen;
                k = Math.Max(v.Width / w, v.Height / h);
                g.DrawImage(img, v.X - screen.X + (v.Width - w * k) / 2, v.Y - screen.Y + (v.Height - h * k) / 2, w * k, h * k);
                return;
            }
            if (style == "2") { g.DrawImage(img, 0, 0, s.Width, s.Height); return; }
            if (style == "0") k = 1;
            else if (style == "6") k = Math.Min(s.Width / w, s.Height / h);
            else k = Math.Max(s.Width / w, s.Height / h);
            g.DrawImage(img, (s.Width - w * k) / 2, (s.Height - h * k) / 2, w * k, h * k);
        }

        // Cắt một vùng (toạ độ màn hình); phần lòi ra ngoài lặp lại màu ở mép
        public static Bitmap Crop(Rectangle r)
        {
            Rectangle scr = Screen.FromRectangle(r).Bounds;
            Bitmap src = For(scr), b = new Bitmap(r.Width, r.Height, PixelFormat.Format32bppRgb);
            using (Graphics g = Graphics.FromImage(b))
            using (TextureBrush t = new TextureBrush(src, WrapMode.TileFlipXY))
            {
                t.TranslateTransform(scr.X - r.X, scr.Y - r.Y);
                g.FillRectangle(t, 0, 0, r.Width, r.Height);
            }
            return b;
        }
    }

    // Cửa sổ desktop của Explorer (nơi chứa danh sách icon) và thứ tự xếp lớp quanh nó.
    static class Desktop
    {
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string t);
        [DllImport("user32")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
        [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
        [DllImport("user32")] static extern bool IsWindow(IntPtr h);
        [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
        static readonly uint me = (uint)System.Diagnostics.Process.GetCurrentProcess().Id;
        static IntPtr root;

        public static IntPtr Root()
        {
            if (root != IntPtr.Zero && IsWindow(root) && FindWindowExW(root, IntPtr.Zero, "SHELLDLL_DefView", null) != IntPtr.Zero) return root;
            foreach (string c in new[] { "Progman", "WorkerW" })
                for (IntPtr h = IntPtr.Zero; (h = FindWindowExW(IntPtr.Zero, h, c, null)) != IntPtr.Zero; )
                    if (FindWindowExW(h, IntPtr.Zero, "SHELLDLL_DefView", null) != IntPtr.Zero) return root = h;
            return root = IntPtr.Zero;
        }
        public static IntPtr IconList()
        {
            IntPtr r = Root();
            return r == IntPtr.Zero ? r : FindWindowExW(FindWindowExW(r, IntPtr.Zero, "SHELLDLL_DefView", null), IntPtr.Zero, "SysListView32", null);
        }

        [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
        // Explorer có thể chia hình nền thành vài cửa sổ WorkerW chồng nhau
        static bool Layer(IntPtr h) { StringBuilder s = new StringBuilder(32); GetClassNameW(h, s, 32); string c = s.ToString(); return c == "WorkerW" || c == "Progman"; }
        static bool Mine(IntPtr h) { uint p; GetWindowThreadProcessId(h, out p); return p == me; }

        // Cửa sổ nằm ngay trên desktop, để chèn widget vào giữa. 0 = desktop đang ở trên cùng
        public static bool Above(IntPtr self, out IntPtr up)
        {
            up = Root();
            if (up == IntPtr.Zero) return false;
            do up = GetWindow(up, 3); while (up != IntPtr.Zero && (up == self || Layer(up)));
            return true;
        }
        public static IntPtr Prev(IntPtr h) { return GetWindow(h, 3); }
        // Có lớp desktop nào nằm trên widget?
        public static bool Covers(IntPtr w)
        {
            while ((w = GetWindow(w, 3)) != IntPtr.Zero) if (Layer(w) && IsWindowVisible(w)) return true;
            return false;
        }
        // Từ widget nhìn xuống, cửa sổ hiện hình đầu tiên có phải là desktop?
        public static bool Beneath(IntPtr w)
        {
            IntPtr r = Root(), h = w;
            if (r == IntPtr.Zero) return true;
            while ((h = GetWindow(h, 2)) != IntPtr.Zero) { if (h == r) break; if (IsWindowVisible(h) && !Mine(h) && !Layer(h)) return false; }
            if (h == IntPtr.Zero) return false;
            return !Covers(w);
        }
    }

    // Một widget: cửa sổ trong suốt nằm sát hình nền, dưới mọi cửa sổ khác.
    abstract class Widget : Form
    {
        [StructLayout(LayoutKind.Sequential)] struct POINT { public int X, Y; }
        [StructLayout(LayoutKind.Sequential, Pack = 1)] struct BLEND { public byte Op, Flags, Alpha, Format; }
        [StructLayout(LayoutKind.Sequential)] struct WINDOWPOS { public IntPtr hwnd, after; public int x, y, cx, cy; public uint flags; }
        [DllImport("user32", SetLastError = true)]
        static extern bool UpdateLayeredWindow(IntPtr h, IntPtr dst, ref POINT pos, ref POINT size, IntPtr src, ref POINT from, int key, ref BLEND b, int flags);
        [DllImport("user32")] static extern IntPtr GetDC(IntPtr h);
        [DllImport("user32")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
        [DllImport("gdi32")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32")] static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32")] static extern IntPtr SelectObject(IntPtr dc, IntPtr o);
        [DllImport("gdi32")] static extern bool DeleteObject(IntPtr o);
        [DllImport("user32", EntryPoint = "SetWindowLongPtrW")] static extern IntPtr SetWindowLongPtr(IntPtr h, int i, IntPtr v);

        [DllImport("user32")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);

        class Zone { public Rectangle R; public string Id; public Action Click; public Action<Point> At; }

        public readonly string Id, Title;
        public float Z;
        protected Theme theme;
        protected readonly Host host;
        Size logical;
        Bitmap pane;
        readonly List<Zone> zones = new List<Zone>();
        readonly Dictionary<string, Font> fonts = new Dictionary<string, Font>();
        string hot, down;
        Point grab; bool moving, armed;
        Rectangle paneAt;

        protected Widget(Host host, string id, string title, int w, int h)
        {
            this.host = host; Id = id; Title = title; logical = new Size(w, h);
            FormBorderStyle = FormBorderStyle.None; StartPosition = FormStartPosition.Manual;
            AutoScaleMode = AutoScaleMode.None; Text = "SuperWidgets " + title;
            theme = Theme.Current();
            Z = host.Scale;
            base.Size = new Size(S(w) + 2 * Pad, S(h) + 2 * Pad);
        }

        protected int S(float v) { return (int)Math.Round(v * Z); }
        protected int Pad { get { return Shadow.Pad(Z); } }
        // Phần kính, không tính bóng đổ
        public Rectangle Card { get { return new Rectangle(Left + Pad, Top + Pad, Width - 2 * Pad, Height - 2 * Pad); } }
        public void PlaceCard(int x, int y) { Location = new Point(x - Pad, y - Pad); }
        protected virtual float Radius { get { return S(26); } }
        protected override bool ShowWithoutActivation { get { return true; } }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams p = base.CreateParams;
                p.ExStyle |= 0x80000 | 0x80 | 0x08000000; // layered, tool window (không lên taskbar), không giành bàn phím
                return p;
            }
        }

        // Bấm "Hiện desktop" (Win+D) thì Windows đưa cửa sổ desktop lên trên cùng; đi theo nó
        public void Sink()
        {
            IntPtr up;
            if (Desktop.Beneath(Handle) || !Desktop.Above(Handle, out up)) return;
            sinking = true;
            // Windows không cho chèn sát một số cửa sổ hệ thống; khi đó leo dần lên tới chỗ chèn được
            for (int i = 0; i < 60; i++)
            {
                SetWindowPos(Handle, up, 0, 0, 0, 0, 0x13);
                if (up == IntPtr.Zero || !Desktop.Covers(Handle)) break;
                up = Desktop.Prev(up);
            }
            sinking = false;
        }
        bool sinking;

        // Gắn vào cửa sổ desktop. WinForms xoá chủ sở hữu lúc hiện, nên phải gọi sau Show().
        public void Attach()
        {
            IntPtr desk = Desktop.Root();
            if (desk != IntPtr.Zero) SetWindowLongPtr(Handle, -8, desk);
        }

        protected override void WndProc(ref Message m)
        {
            if (m.Msg == 0x46) // WM_WINDOWPOSCHANGING: luôn nằm ngay trên hình nền, dưới mọi cửa sổ khác
            {
                WINDOWPOS p = (WINDOWPOS)Marshal.PtrToStructure(m.LParam, typeof(WINDOWPOS));
                IntPtr up;
                if (!sinking && Desktop.Above(Handle, out up)) { p.after = up; p.flags &= ~4u; }
                Marshal.StructureToPtr(p, m.LParam, false);
            }
            else if (m.Msg == 0x21) { m.Result = new IntPtr(3); return; } // WM_MOUSEACTIVATE: không kích hoạt
            base.WndProc(ref m);
        }

        // ---------- Vẽ ----------

        public abstract void Draw(Graphics g, Rectangle r);
        public virtual void Tick() { }                 // mỗi giây
        public virtual void Start() { }
        public virtual void Stop() { }

        public void ThemeChanged() { DropPane(); Redraw(); }
        public void DropPane() { if (pane != null) { pane.Dispose(); pane = null; } }

        protected virtual Bitmap MakePane()
        {
            Rectangle c = Card;
            int m = Glass.Margin(Z);
            using (Bitmap back = Wallpaper.Crop(Rectangle.Inflate(c, m, m)))
            {
                Theme sys = Theme.Current();
                string tone = Config.Get("tone", "auto");
                // Kính tự ngả tối trên nền tối và sáng trên nền sáng
                theme = Theme.Make(tone == "auto" ? sys.Solid ? sys.Dark : Brightness(back) < 118 : tone == "dark", sys.Solid);
                return new Glass(back, c.Width, c.Height, Z, theme).Render(c.Height, Radius);
            }
        }
        public static int Brightness(Bitmap b)
        {
            long sum = 0; int n = 0;
            for (int y = 0; y < b.Height; y += 12) for (int x = 0; x < b.Width; x += 12) { Color c = b.GetPixel(x, y); sum += (54 * c.R + 183 * c.G + 19 * c.B) >> 8; n++; }
            return (int)(sum / Math.Max(1, n));
        }
        protected Bitmap Pane()
        {
            if (pane == null || paneAt != Card) { DropPane(); pane = MakePane(); paneAt = Card; }
            return pane;
        }

        // Ảnh hoàn chỉnh của widget, có bóng và góc bo trong suốt
        public virtual Bitmap Compose()
        {
            Rectangle c = new Rectangle(0, 0, Width - 2 * Pad, Height - 2 * Pad);
            zones.Clear();
            Bitmap full = Shadow.Draw(c.Width, c.Height, Radius, Z);
            using (Bitmap face = (Bitmap)Pane().Clone())
            {
                using (Graphics g = Graphics.FromImage(face)) { g.SmoothingMode = SmoothingMode.AntiAlias; g.InterpolationMode = InterpolationMode.HighQualityBicubic; g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.AntiAlias; Draw(g, c); }
                using (Graphics g = Graphics.FromImage(full))
                using (TextureBrush t = new TextureBrush(face, WrapMode.Clamp))
                using (GraphicsPath p = Glass.Round(new RectangleF(Pad, Pad, c.Width, c.Height), Radius))
                {
                    g.SmoothingMode = SmoothingMode.AntiAlias; g.PixelOffsetMode = PixelOffsetMode.Half;
                    t.TranslateTransform(Pad, Pad);
                    g.FillPath(t, p);
                }
            }
            return full;
        }

        public void Redraw()
        {
            if (IsDisposed || !IsHandleCreated || !Visible) return;
            IntPtr screen = GetDC(IntPtr.Zero), dc = CreateCompatibleDC(screen), hb = IntPtr.Zero, old = IntPtr.Zero;
            try
            {
                using (Bitmap b = Compose())
                {
                    hb = b.GetHbitmap(Color.FromArgb(0));
                    old = SelectObject(dc, hb);
                    POINT pos = new POINT { X = Left, Y = Top }, size = new POINT { X = b.Width, Y = b.Height }, from = new POINT();
                    BLEND bl = new BLEND { Alpha = 255, Format = 1 };
                    UpdateLayeredWindow(Handle, screen, ref pos, ref size, dc, ref from, 0, ref bl, 2);
                }
            }
            finally
            {
                if (old != IntPtr.Zero) SelectObject(dc, old);
                if (hb != IntPtr.Zero) DeleteObject(hb);
                DeleteDC(dc); ReleaseDC(IntPtr.Zero, screen);
            }
        }

        protected Font F(float px, bool bold = false)
        {
            string k = px + (bold ? "b" : "");
            Font f;
            if (!fonts.TryGetValue(k, out f)) fonts[k] = f = new Font(bold ? "Segoe UI Semibold" : "Segoe UI", px * Z, GraphicsUnit.Pixel);
            return f;
        }

        // Chữ một dòng, canh giữa theo chiều dọc. Dùng GDI+ vì chữ GDI vẽ lên ảnh bị răng cưa.
        protected static void T(Graphics g, string s, Font f, Rectangle r, Color c, TextFormatFlags extra = 0)
        {
            using (StringFormat sf = new StringFormat(StringFormat.GenericTypographic))
            using (SolidBrush b = new SolidBrush(c))
            {
                sf.FormatFlags = StringFormatFlags.NoWrap; sf.Trimming = StringTrimming.EllipsisCharacter; sf.LineAlignment = StringAlignment.Center;
                sf.Alignment = (extra & TextFormatFlags.Right) != 0 ? StringAlignment.Far : (extra & TextFormatFlags.HorizontalCenter) != 0 ? StringAlignment.Center : StringAlignment.Near;
                g.DrawString(s, f, b, r, sf);
            }
        }
        // Chữ xuống dòng, chỉ vẽ trọn dòng nằm trong khung
        protected static void Wrap(Graphics g, string s, Font f, Rectangle r, Color c, bool center)
        {
            using (StringFormat sf = new StringFormat(StringFormat.GenericTypographic))
            using (SolidBrush b = new SolidBrush(c))
            {
                sf.FormatFlags = StringFormatFlags.LineLimit; sf.Trimming = StringTrimming.EllipsisCharacter;
                sf.Alignment = center ? StringAlignment.Center : StringAlignment.Near;
                g.DrawString(s, f, b, r, sf);
            }
        }

        // Vùng bấm được; vẽ nền khi rê chuột hoặc nhấn
        protected bool Hot(string id) { return hot == id; }
        protected bool Pressed(string id) { return down == id; }
        protected void Zone1(Rectangle r, string id, Action click) { zones.Add(new Zone { R = r, Id = id, Click = click }); }
        protected void ZoneAt(Rectangle r, string id, Action<Point> at) { zones.Add(new Zone { R = r, Id = id, At = at }); }
        protected void Button(Graphics g, Rectangle r, string id, Action click, bool on = false)
        {
            if (on || Hot(id) || Pressed(id))
                Glass.FillRound(g, theme.Dark ? Color.FromArgb(Pressed(id) ? 60 : on ? 44 : 26, 255, 255, 255) : Color.FromArgb(Pressed(id) ? 44 : on ? 30 : 16, 0, 0, 0), r, r.Height / 2f);
            Zone1(r, id, click);
        }
        protected void Bar(Graphics g, Rectangle r, double v, Color c)
        {
            Glass.FillRound(g, theme.Dark ? Color.FromArgb(38, 255, 255, 255) : Color.FromArgb(28, 0, 0, 0), r, r.Height / 2f);
            float w = (float)(r.Width * Math.Max(0, Math.Min(1, v)));
            if (w >= 1) Glass.FillRound(g, c, new RectangleF(r.X, r.Y, Math.Max(w, r.Height), r.Height), r.Height / 2f);
        }

        // ---------- Chuột ----------

        Point In(Point p) { return new Point(p.X - Pad, p.Y - Pad); }
        Zone Find(Point p) { for (int i = zones.Count - 1; i >= 0; i--) if (zones[i].R.Contains(p)) return zones[i]; return null; }

        // Widget con tự xử lý trước; trả true nếu đã nhận
        protected virtual bool Press(Point p, MouseEventArgs e) { return false; }
        protected virtual bool Drag(Point p, MouseEventArgs e) { return false; }
        protected virtual ContextMenuStrip MenuAt(Point p) { return host.BuildMenu(); }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e);
            Point p = In(e.Location);
            if (e.Button == MouseButtons.Right) return;
            if (e.Button != MouseButtons.Left) return;
            Zone z = Find(p);
            if (z != null)
            {
                down = z.Id;
                if (z.At != null) z.At(new Point(p.X - z.R.X, p.Y - z.R.Y));
                Redraw();
                return;
            }
            if (Press(p, e)) return;
            grab = e.Location; armed = !Config.On("lock", false);
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            base.OnMouseMove(e);
            Point p = In(e.Location);
            if (e.Button == MouseButtons.None && (down != null || moving || armed)) // mất chuột giữa chừng (UAC, menu…)
            {
                if (moving) host.SavePosition(this);
                down = null; moving = armed = false; Redraw();
            }
            if (down != null)
            {
                Zone d = zones.Find(delegate(Zone q) { return q.Id == down; });
                if (d != null && d.At != null) { d.At(new Point(p.X - d.R.X, p.Y - d.R.Y)); Redraw(); }
                return;
            }
            if (Drag(p, e)) return;
            if (armed && e.Button == MouseButtons.Left)
            {
                if (!moving && Math.Abs(e.X - grab.X) + Math.Abs(e.Y - grab.Y) < S(6)) return;
                moving = true;
                Point c = host.Snap(this, new Point(Left + e.X - grab.X + Pad, Top + e.Y - grab.Y + Pad));
                if (c.X - Pad == Left && c.Y - Pad == Top) return;
                PlaceCard(c.X, c.Y); Redraw();
                return;
            }
            Zone z = Find(p);
            string h = z == null ? null : z.Id;
            Cursor = z != null ? Cursors.Hand : Cursors.Default;
            if (h != hot) { hot = h; Redraw(); }
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            base.OnMouseUp(e);
            Point p = In(e.Location);
            if (e.Button == MouseButtons.Right) { host.Popup(MenuAt(p), PointToScreen(e.Location)); return; }
            if (moving) host.SavePosition(this);
            moving = armed = false;
            string was = down;
            down = null;
            if (was == null) return;
            Zone z = Find(p);
            if (z != null && z.Id == was && z.Click != null) z.Click();
            Redraw();
        }

        protected override void OnMouseLeave(EventArgs e) { base.OnMouseLeave(e); if (hot != null) { hot = null; Redraw(); } }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (e.CloseReason != CloseReason.WindowsShutDown && !host.Ending) { e.Cancel = true; return; } // Alt+F4 không được làm mất widget
            base.OnFormClosing(e);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing) { Stop(); DropPane(); foreach (Font f in fonts.Values) f.Dispose(); fonts.Clear(); }
            base.Dispose(disposing);
        }
    }

    // Cửa sổ ẩn quản lý khay hệ thống và mọi widget.
    class Host : Form
    {
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern int RegisterWindowMessageW(string s);
        [DllImport("user32")] static extern bool SetForegroundWindow(IntPtr h);
        [DllImport("user32")] static extern bool ShowWindow(IntPtr h, int c);
        [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);

        const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        public static readonly string[,] All = { { "big", "Đồng hồ lớn" }, { "clock", "Đồng hồ và lịch" }, { "music", "Nhạc" }, { "system", "Hệ thống" }, { "files", "File trên desktop" } };

        public readonly List<Widget> Widgets = new List<Widget>();
        public bool Ending;
        readonly NotifyIcon tray = new NotifyIcon();
        readonly System.Windows.Forms.Timer second = new System.Windows.Forms.Timer(), settle = new System.Windows.Forms.Timer();
        readonly int taskbarCreated = RegisterWindowMessageW("TaskbarCreated");
        readonly float dpi;
        string wall = "";
        delegate void WinEvent(IntPtr hook, uint ev, IntPtr h, int obj, int child, uint thread, uint time);
        [DllImport("user32")] static extern IntPtr SetWinEventHook(uint a, uint b, IntPtr mod, WinEvent cb, uint pid, uint tid, uint flags);
        [DllImport("user32")] static extern bool UnhookWinEvent(IntPtr h);
        WinEvent onFront; IntPtr hook; int chase;
        readonly System.Windows.Forms.Timer front = new System.Windows.Forms.Timer();
        bool iconsHidden;
        ContextMenuStrip open;

        public new float Scale { get { return dpi * Config.Int("scale", 100) / 100f; } }

        public Host()
        {
            using (Graphics g = Graphics.FromHwnd(IntPtr.Zero)) dpi = g.DpiX / 96f;
            Text = "SuperWidgets"; ShowInTaskbar = false; FormBorderStyle = FormBorderStyle.None;
            settle.Interval = 700; settle.Tick += delegate { settle.Stop(); Refresh2(); };
            second.Interval = 1000; second.Tick += delegate { OnSecond(); };
        }

        protected override void SetVisibleCore(bool v) { if (!IsHandleCreated) CreateHandle(); base.SetVisibleCore(false); }

        public void Begin()
        {
            CreateHandle();
            tray.Icon = MakeIcon(); tray.Text = "SuperWidgets"; tray.Visible = true;
            tray.MouseUp += delegate(object s, MouseEventArgs e) { Popup(BuildMenu(), Cursor.Position); };
            wall = Wallpaper.Stamp();
            Build();
            if (Config.On("hideicons", false)) ShowIcons(false);
            SystemEvents.DisplaySettingsChanged += delegate { Later(); };
            SystemEvents.UserPreferenceChanged += delegate { Later(); };
            second.Start();
            onFront = delegate { if (!Ending && IsHandleCreated) BeginInvoke((Action)delegate { chase = 6; front.Start(); }); };
            front.Interval = 60; front.Tick += delegate { if (--chase <= 0) front.Stop(); foreach (Widget w in Widgets) w.Sink(); }; // Explorer đổi lớp trong vài trăm ms
            hook = SetWinEventHook(3, 3, IntPtr.Zero, onFront, 0, 0, 2); // đổi cửa sổ chính
        }

        void Later() { if (IsHandleCreated && !Ending) BeginInvoke((Action)delegate { settle.Stop(); settle.Start(); }); }

        // Hình nền, giao diện sáng/tối hoặc màn hình vừa đổi
        void Refresh2()
        {
            Wallpaper.Reset(); wall = Wallpaper.Stamp();
            foreach (Widget w in Widgets) { Place(w); w.ThemeChanged(); }
        }

        int beat, rebuild;
        void OnSecond()
        {
            if (rebuild > 0 && (Desktop.IconList() != IntPtr.Zero || --rebuild == 0)) { rebuild = 0; Build(); if (Config.On("hideicons", false)) ShowIcons(false); }
            foreach (Widget w in Widgets) { w.Sink(); w.Tick(); }
            if (++beat % 5 == 0 && Wallpaper.Stamp() != wall) Refresh2();
        }

        public static Widget Create(Host h, string id)
        {
            switch (id)
            {
                case "big": return new BigClock(h);
                case "clock": return new ClockCard(h);
                case "music": return new MusicCard(h);
                case "system": return new SystemCard(h);
                default: return new FilesCard(h);
            }
        }

        void Build()
        {
            foreach (Widget w in Widgets) { bool c = Ending; Ending = true; w.Dispose(); Ending = c; }
            Widgets.Clear();
            foreach (string id in new[] { "clock", "music", "system", "big", "files" }) if (Config.On("on." + id, true)) Add(id);
        }

        public Widget Add(string id)
        {
            Widget w = Create(this, id);
            Place(w);
            Widgets.Add(w);
            if (!Config.ReadOnly) { w.Show(); w.Attach(); w.Redraw(); }
            w.Start();
            return w;
        }

        void Toggle(string id)
        {
            Widget w = Widgets.Find(delegate(Widget q) { return q.Id == id; });
            Config.Set("on." + id, w == null);
            if (w == null) { Add(id); return; }
            Widgets.Remove(w);
            w.Dispose();
        }

        // ---------- Vị trí ----------

        // Chỗ trống đầu tiên, dò từ góc trên bên phải xuống rồi sang trái; nhờ vậy màn hình nhỏ cũng không bị chồng
        Point Default(Widget w)
        {
            int gap = (int)(16 * Scale), edge = (int)(24 * Scale), step = Math.Max(4, gap / 2);
            Rectangle a = Rectangle.Inflate(Screen.PrimaryScreen.WorkingArea, -edge, -edge);
            Size s = w.Card.Size;
            List<Rectangle> busy = new List<Rectangle>();
            foreach (Widget o in Widgets) if (o != w) busy.Add(Rectangle.Inflate(o.Card, gap - 1, gap - 1));
            for (int x = a.Right - s.Width; x >= a.Left; x -= step)
                for (int y = a.Top; y + s.Height <= a.Bottom; y += step)
                {
                    Rectangle r = new Rectangle(x, y, s.Width, s.Height); int hit = busy.FindIndex(delegate(Rectangle b) { return b.IntersectsWith(r); });
                    if (hit < 0) return r.Location;
                    y = Math.Max(y, busy[hit].Bottom - step); // nhảy qua vật cản
                }
            return new Point(a.Left, a.Top);
        }

        public void Place(Widget w)
        {
            string[] p = Config.Get("pos." + w.Id, "").Split(',');
            int x, y;
            Point c = p.Length == 2 && int.TryParse(p[0], out x) && int.TryParse(p[1], out y) ? new Point(x, y) : Default(w);
            // Màn hình cũ đã rút: đưa về chỗ còn nhìn thấy
            Rectangle a = Screen.FromPoint(new Point(c.X + w.Card.Width / 2, c.Y + w.Card.Height / 2)).WorkingArea;
            c.X = Math.Max(a.Left, Math.Min(a.Right - w.Card.Width, c.X));
            c.Y = Math.Max(a.Top, Math.Min(a.Bottom - w.Card.Height, c.Y));
            w.PlaceCard(c.X, c.Y);
        }

        public void SavePosition(Widget w) { Config.Set("pos." + w.Id, w.Card.X + "," + w.Card.Y); }

        // Hít vào mép màn hình và mép các widget khác
        public Point Snap(Widget w, Point c)
        {
            int near = (int)(10 * Scale), edge = (int)(24 * Scale), gap = (int)(16 * Scale);
            Size s = w.Card.Size;
            Rectangle a = Screen.FromPoint(Cursor.Position).WorkingArea;
            List<int> xs = new List<int> { a.Left + edge, a.Right - edge - s.Width, a.Left + (a.Width - s.Width) / 2 };
            List<int> ys = new List<int> { a.Top + edge, a.Bottom - edge - s.Height };
            foreach (Widget o in Widgets)
            {
                if (o == w) continue;
                Rectangle r = o.Card;
                xs.AddRange(new[] { r.Left, r.Right - s.Width, r.Right + gap, r.Left - gap - s.Width });
                ys.AddRange(new[] { r.Top, r.Bottom - s.Height, r.Bottom + gap, r.Top - gap - s.Height });
            }
            return new Point(Pull(c.X, xs, near), Pull(c.Y, ys, near));
        }
        static int Pull(int v, List<int> to, int near)
        {
            int best = v, d = near + 1;
            foreach (int t in to) if (Math.Abs(t - v) < d) { d = Math.Abs(t - v); best = t; }
            return best;
        }

        // ---------- Menu ----------

        public ContextMenuStrip BuildMenu()
        {
            ContextMenuStrip m = new ContextMenuStrip();
            for (int i = 0; i < All.GetLength(0); i++)
            {
                string id = All[i, 0];
                Check(m.Items, All[i, 1], Widgets.Exists(delegate(Widget w) { return w.Id == id; }), delegate { Toggle(id); });
            }
            m.Items.Add(new ToolStripSeparator());
            ToolStripMenuItem size = new ToolStripMenuItem("Cỡ widget");
            foreach (int s in new[] { 85, 100, 115, 130 }) { int v = s; Check(size.DropDownItems, s + "%", Config.Int("scale", 100) == s, delegate { Config.Set("scale", v.ToString()); Build(); }); }
            m.Items.Add(size);
            ToolStripMenuItem tone = new ToolStripMenuItem("Màu kính");
            string[,] tones = { { "auto", "Tự động theo hình nền" }, { "light", "Sáng" }, { "dark", "Tối" } };
            for (int i = 0; i < 3; i++) { string t = tones[i, 0]; Check(tone.DropDownItems, tones[i, 1], Config.Get("tone", "auto") == t, delegate { Config.Set("tone", t); foreach (Widget w in Widgets) w.ThemeChanged(); }); }
            m.Items.Add(tone);
            Check(m.Items, "Khoá vị trí", Config.On("lock", false), delegate { Config.Set("lock", !Config.On("lock", false)); });
            m.Items.Add("Đưa về vị trí mặc định", null, delegate { ResetLayout(); });
            Check(m.Items, "Ẩn icon gốc của Windows", iconsHidden, delegate { Config.Set("hideicons", !iconsHidden); ShowIcons(iconsHidden); });
            Check(m.Items, "Khởi động cùng Windows", AutoStart, delegate { AutoStart = !AutoStart; });
            m.Items.Add(new ToolStripSeparator());
            m.Items.Add("Thoát", null, delegate { Quit(); });
            return m;
        }

        static void Check(ToolStripItemCollection c, string text, bool on, Action a)
        {
            ToolStripMenuItem i = new ToolStripMenuItem(text);
            i.Checked = on; i.Click += delegate { a(); };
            c.Add(i);
        }

        public void Popup(ContextMenuStrip m, Point at)
        {
            if (open != null) open.Dispose();
            open = m;
            SetForegroundWindow(Handle); // để menu tự đóng khi bấm ra ngoài
            m.Show(at);
        }

        void ResetLayout()
        {
            for (int i = 0; i < All.GetLength(0); i++) Config.Set("pos." + All[i, 0], null);
            Build();
        }

        static bool AutoStart
        {
            get { using (RegistryKey k = Registry.CurrentUser.OpenSubKey(RunKey)) return k != null && k.GetValue("SuperWidgets") != null; }
            set
            {
                using (RegistryKey k = Registry.CurrentUser.CreateSubKey(RunKey))
                    if (value) k.SetValue("SuperWidgets", "\"" + Application.ExecutablePath + "\""); else k.DeleteValue("SuperWidgets", false);
            }
        }

        public void Notify(string title, string text) { tray.ShowBalloonTip(5000, title, text, ToolTipIcon.Info); }

        // ---------- Icon gốc của desktop: chỉ ẩn cửa sổ danh sách, không đổi cài đặt Windows ----------

        void ShowIcons(bool show)
        {
            IntPtr l = Desktop.IconList();
            if (l != IntPtr.Zero && IsWindowVisible(l) != show) ShowWindow(l, show ? 5 : 0);
            iconsHidden = !show && l != IntPtr.Zero;
        }

        // ---------- Vòng đời ----------

        protected override void WndProc(ref Message m)
        {
            if (m.Msg == taskbarCreated && !Ending) // Explorer vừa khởi động lại
            {
                tray.Visible = false; tray.Visible = true;
                rebuild = 20; // đợi desktop dựng xong rồi mới gắn lại, tối đa 20 giây
            }
            else if (m.Msg == 0x16 && m.WParam != IntPtr.Zero) Restore(); // WM_ENDSESSION
            base.WndProc(ref m);
        }

        // Người dùng tự tắt icon trong Explorer thì không bật lại hộ
        public void Restore()
        {
            object off = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "HideIcons", 0);
            if (iconsHidden && !(off is int && (int)off == 1)) ShowIcons(true);
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            base.OnFormClosing(e);
            if (!Ending && e.CloseReason != CloseReason.WindowsShutDown) Quit();
        }

        public void Quit()
        {
            Ending = true;
            second.Stop(); settle.Stop(); front.Stop(); UnhookWinEvent(hook);
            Restore();
            tray.Visible = false;
            foreach (Widget w in Widgets) w.Dispose();
            Widgets.Clear();
            Application.Exit();
        }

        public static Icon MakeIcon()
        {
            using (Bitmap b = new Bitmap(32, 32))
            {
                using (Graphics g = Graphics.FromImage(b))
                {
                    g.SmoothingMode = SmoothingMode.AntiAlias;
                    Color c = Color.FromArgb(20, 98, 208);
                    Glass.FillRound(g, c, new RectangleF(1, 1, 17, 30), 6);
                    Glass.FillRound(g, Color.FromArgb(110, 170, 250), new RectangleF(20, 1, 11, 13), 5);
                    Glass.FillRound(g, Color.FromArgb(70, 140, 235), new RectangleF(20, 16, 11, 15), 5);
                }
                return Icon.FromHandle(b.GetHicon());
            }
        }
    }
}

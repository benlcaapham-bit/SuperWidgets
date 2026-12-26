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

    // Chụp một phần màn hình theo toạ độ của app. Màn hình có tỉ lệ phóng khác màn hình chính thì toạ độ app thấy
    // không phải điểm ảnh thật, nên phải quy đổi rồi mới chụp, nếu không ảnh sẽ lệch chỗ.
    static class Capture
    {
        [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
        [StructLayout(LayoutKind.Sequential)] struct MONITORINFO { public int cb; public RECT All, Work; public int flags; }
        [DllImport("user32")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
        [DllImport("user32")] static extern IntPtr MonitorFromPoint(Point p, int f);
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern bool GetMonitorInfoW(IntPtr m, ref MONITORINFO i);
        [DllImport("user32")] static extern IntPtr GetDC(IntPtr h);
        [DllImport("user32")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
        [DllImport("gdi32")] static extern int SetStretchBltMode(IntPtr dc, int m);
        [DllImport("gdi32")] static extern bool BitBlt(IntPtr to, int x, int y, int w, int h, IntPtr from, int sx, int sy, int op);
        [DllImport("gdi32")] static extern bool StretchBlt(IntPtr to, int x, int y, int w, int h, IntPtr from, int sx, int sy, int sw, int sh, int op);

        // ok = false: màn hình đang khoá, ảnh trả về màu đen
        public static Bitmap Take(Rectangle r, out bool ok)
        {
            Rectangle s = System.Windows.Forms.Screen.FromRectangle(r).Bounds; IntPtr m = MonitorFromPoint(new Point(s.X + s.Width / 2, s.Y + s.Height / 2), 2);
            Bitmap b = new Bitmap(r.Width, r.Height, PixelFormat.Format32bppRgb);
            using (Graphics g = Graphics.FromImage(b))
            {
                IntPtr to = g.GetHdc(), old = SetThreadDpiAwarenessContext(new IntPtr(-4)), dc = IntPtr.Zero; // -4: thấy điểm ảnh thật của từng màn hình
                try
                {
                    MONITORINFO i = new MONITORINFO(); i.cb = Marshal.SizeOf(typeof(MONITORINFO)); ok = GetMonitorInfoW(m, ref i);
                    double kx = (i.All.R - i.All.L) / (double)s.Width, ky = (i.All.B - i.All.T) / (double)s.Height;
                    dc = GetDC(IntPtr.Zero);
                    if (kx == 1 && ky == 1) ok = ok && BitBlt(to, 0, 0, r.Width, r.Height, dc, i.All.L + r.X - s.X, i.All.T + r.Y - s.Y, 0xCC0020);
                    else { SetStretchBltMode(to, 4); ok = ok && StretchBlt(to, 0, 0, r.Width, r.Height, dc, i.All.L + (int)Math.Round((r.X - s.X) * kx), i.All.T + (int)Math.Round((r.Y - s.Y) * ky), (int)Math.Round(r.Width * kx), (int)Math.Round(r.Height * ky), 0xCC0020); }
                }
                finally { if (dc != IntPtr.Zero) ReleaseDC(IntPtr.Zero, dc); if (old != IntPtr.Zero) SetThreadDpiAwarenessContext(old); g.ReleaseHdc(to); }
            }
            return b;
        }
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
        [DllImport("user32")] static extern IntPtr WindowFromPoint(long p);
        // Có phần nào của vùng này lộ ra không? Xem ở vài điểm là đủ
        public static bool Seen(Rectangle r)
        {
            for (int i = 1; i < 4; i++) for (int j = 1; j < 4; j++)
            {
                IntPtr h = WindowFromPoint(((long)(r.Y + r.Height * j / 4) << 32) | (uint)(r.X + r.Width * i / 4));
                if (h == IntPtr.Zero || Mine(h) || Layer(h) || Layer(GetAncestor(h, 2))) return true;
            }
            return false;
        }
        [DllImport("user32")] static extern IntPtr GetAncestor(IntPtr h, uint f);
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
}

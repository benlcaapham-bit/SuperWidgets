using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace SuperWidgets
{
    // Taskbar gốc: chỉ làm nó trong suốt và chuyển sang chế độ tự ẩn, không tắt hay sửa gì trong Explorer.
    // Trạng thái ban đầu được ghi ra file trước khi đụng vào, để lần sau hoặc tiến trình canh chừng trả lại đúng như cũ.
    static class Taskbar
    {
        [StructLayout(LayoutKind.Sequential)] public struct ABD { public int cb; public IntPtr h; public uint msg, edge; public int L, T, R, B; public IntPtr lp; }
        [DllImport("shell32")] public static extern IntPtr SHAppBarMessage(int m, ref ABD d);
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string t);
        [DllImport("user32")] static extern int GetWindowLongW(IntPtr h, int i);
        [DllImport("user32")] static extern int SetWindowLongW(IntPtr h, int i, int v);
        [DllImport("user32")] static extern bool SetLayeredWindowAttributes(IntPtr h, int key, byte a, int f);
        [DllImport("user32")] static extern bool GetLayeredWindowAttributes(IntPtr h, out int key, out byte a, out int f);
        [DllImport("user32")] static extern bool SetForegroundWindow(IntPtr h);

        static readonly string file = Path.Combine(Config.Dir, "taskbar.state");
        static bool hidden, peek; static int was; static DateTime peekAt;
        public static bool Hidden { get { return hidden; } }

        static List<IntPtr> Bars()
        {
            List<IntPtr> l = new List<IntPtr>();
            foreach (string c in new[] { "Shell_TrayWnd", "Shell_SecondaryTrayWnd" }) for (IntPtr h = IntPtr.Zero; (h = FindWindowExW(IntPtr.Zero, h, c, null)) != IntPtr.Zero; ) l.Add(h);
            return l;
        }
        static ABD Data() { ABD d = new ABD(); d.cb = Marshal.SizeOf(typeof(ABD)); return d; }
        static int State { get { ABD d = Data(); return SHAppBarMessage(4, ref d).ToInt32(); } set { ABD d = Data(); d.h = FindWindowExW(IntPtr.Zero, IntPtr.Zero, "Shell_TrayWnd", null); d.lp = new IntPtr(value); SHAppBarMessage(10, ref d); } }

        static void Alpha(byte a)
        {
            foreach (IntPtr h in Bars())
            {
                int ex = GetWindowLongW(h, -20), k, f; byte now;
                if ((ex & 0x80000) != 0 && GetLayeredWindowAttributes(h, out k, out now, out f) && now == a) continue;
                if ((ex & 0x80000) == 0) SetWindowLongW(h, -20, ex | 0x80000);
                SetLayeredWindowAttributes(h, 0, a, 2);
            }
        }

        // Trả false nếu không ghi được file khôi phục: khi đó giữ nguyên taskbar
        public static bool Hide()
        {
            if (hidden) return true;
            if (File.Exists(file)) int.TryParse(File.ReadAllText(file), out was);
            else
            {
                was = State;
                try { Directory.CreateDirectory(Config.Dir); File.WriteAllText(file, was.ToString()); }
                catch (IOException) { return false; }
                catch (UnauthorizedAccessException) { return false; }
            }
            hidden = true; peek = false;
            State = State | 1; Alpha(0);
            Guard();
            return true;
        }

        static DateTime asked; static int asking;
        [DllImport("user32")] static extern bool IsHungAppWindow(IntPtr h);
        static IntPtr Main { get { return FindWindowExW(IntPtr.Zero, IntPtr.Zero, "Shell_TrayWnd", null); } }
        [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
        [DllImport("user32")] static extern bool GetWindowRect(IntPtr h, out RECT r);
        // Mép trên của taskbar gốc nếu nó đang hiện ở cạnh dưới màn hình, không thì trả về mép dưới
        public static int Floor(System.Drawing.Rectangle screen)
        {
            if (hidden) return screen.Bottom;
            foreach (IntPtr h in Bars())
            {
                RECT r; if (!GetWindowRect(h, out r) || r.L >= screen.Right || r.R <= screen.Left) continue; // taskbar của màn hình khác
                if (r.R - r.L > r.B - r.T && r.T > screen.Top + screen.Height / 2 && r.T < screen.Bottom - 8) return r.T;
            }
            return screen.Bottom;
        }

        // Gọi định kỳ: Explorer khởi động lại sẽ tạo taskbar mới
        public static void Keep(bool cursorNear)
        {
            if (!hidden) return;
            if (peek)
            {
                if (cursorNear || (DateTime.UtcNow - peekAt).TotalSeconds < 2.5) { if (cursorNear) peekAt = DateTime.UtcNow.AddSeconds(-1.7); return; }
                peek = false;
            }
            Alpha(0);
            // Hỏi Explorer có thể phải chờ, nên làm thưa và ở luồng nền
            if ((DateTime.UtcNow - asked).TotalSeconds < 2 || System.Threading.Interlocked.Exchange(ref asking, 1) == 1) return;
            asked = DateTime.UtcNow;
            System.Threading.ThreadPool.QueueUserWorkItem(delegate { try { if (hidden && !IsHungAppWindow(Main) && (State & 1) == 0) State = State | 1; } finally { System.Threading.Interlocked.Exchange(ref asking, 0); } });
        }

        // Cho xem taskbar gốc một lúc, để dùng các icon ở khay
        public static void Peek()
        {
            if (!hidden) return;
            peek = true; peekAt = DateTime.UtcNow; Alpha(255);
            SetForegroundWindow(FindWindowExW(IntPtr.Zero, IntPtr.Zero, "Shell_TrayWnd", null));
        }
        public static bool Peeking { get { return peek; } }

        public static void Show()
        {
            bool mine = hidden, saved = File.Exists(file);
            hidden = peek = false;
            if (!mine && !saved) return;
            if (saved) try { int.TryParse(File.ReadAllText(file), out was); } catch (IOException) { } catch (UnauthorizedAccessException) { }
            foreach (IntPtr h in Bars())
            {
                int ex = GetWindowLongW(h, -20);
                if ((ex & 0x80000) == 0) continue;
                SetLayeredWindowAttributes(h, 0, 255, 2); SetWindowLongW(h, -20, ex & ~0x80000);
            }
            State = was;
            if (Main == IntPtr.Zero || (State & 1) != (was & 1)) return; // Explorer chưa sẵn sàng: giữ file để lần sau trả lại
            try { File.Delete(file); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }

        // ---------- Canh chừng: app chết đột ngột thì trả lại taskbar và icon desktop ----------

        static Process guard;
        static void Guard()
        {
            try
            {
                if (guard != null) return; // tiến trình canh sống tới khi app thoát
                guard = Process.Start(new ProcessStartInfo(System.Reflection.Assembly.GetExecutingAssembly().Location, "--spawn " + Process.GetCurrentProcess().Id) { UseShellExecute = false, CreateNoWindow = true });
            }
            catch (System.ComponentModel.Win32Exception) { }
        }

        // Tiến trình trung gian: để tiến trình canh không nằm trong cây tiến trình của app
        public static int Spawn(string pid) { Process.Start(new ProcessStartInfo(System.Reflection.Assembly.GetExecutingAssembly().Location, "--guard " + pid) { UseShellExecute = false, CreateNoWindow = true }); return 0; }

        // --restore khi app đang chạy: nhờ chính app trả lại và thôi ẩn
        public static int Ask()
        {
            System.Threading.EventWaitHandle e;
            if (System.Threading.EventWaitHandle.TryOpenExisting(@"Local\SuperWidgets.Restore", out e)) 
            {
                e.Set(); e.Close();
                for (int i = 0; i < 30 && File.Exists(file); i++) System.Threading.Thread.Sleep(100);
                if (!File.Exists(file)) return 0; // không thì app đang treo: tự trả lại luôn
            }
            RestoreAll(); return 0;
        }

        public static int Watch(int pid)
        {
            try { using (Process p = Process.GetProcessById(pid)) p.WaitForExit(); } catch (ArgumentException) { }
            System.Threading.Thread.Sleep(500);
            // Bản khác vừa chạy lên thay thì để bản đó lo
            System.Threading.Mutex m;
            if (System.Threading.Mutex.TryOpenExisting(@"Local\SuperWidgets", out m)) { m.Close(); return 0; }
            for (int i = 0; i < 30; i++) { RestoreAll(); if (!File.Exists(file)) break; System.Threading.Thread.Sleep(2000); }
            return 0;
        }

        public static void RestoreAll()
        {
            bool had = File.Exists(file);
            Show();
            Config.Load();
            if (had && Config.On("hideicons", false)) { IntPtr l = Desktop.IconList(); if (l != IntPtr.Zero) ShowWindow(l, 5); }
        }
        [DllImport("user32")] static extern bool ShowWindow(IntPtr h, int c);
    }

    class Win { public IntPtr H; public string Title, Aumid, Exe; }

    // Danh sách cửa sổ như trên taskbar: có tiêu đề, không bị ẩn, không phải cửa sổ con.
    static class Windows0
    {
        delegate bool EnumProc(IntPtr h, IntPtr l);
        [DllImport("user32")] static extern bool EnumWindows(EnumProc p, IntPtr l);
        [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr h);
        [DllImport("user32")] public static extern bool IsWindow(IntPtr h);
        [DllImport("user32")] public static extern bool IsIconic(IntPtr h);
        [DllImport("user32")] static extern bool IsHungAppWindow(IntPtr h);
        [DllImport("user32")] static extern bool IsZoomed(IntPtr h);
        // Cửa sổ phóng to bình thường (còn thanh tiêu đề) không phải là toàn màn hình
        public static bool Maximized(IntPtr h) { return IsZoomed(h) && (GetWindowLongW(h, -16) & 0xC00000) == 0xC00000; }
        [DllImport("user32")] static extern IntPtr GetWindow(IntPtr h, uint c);
        [DllImport("user32")] static extern int GetWindowLongW(IntPtr h, int i);
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
        [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
        [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
        [DllImport("user32")] static extern bool SetForegroundWindow(IntPtr h);
        [DllImport("user32")] static extern bool ShowWindowAsync(IntPtr h, int c);
        [DllImport("user32")] static extern bool PostMessageW(IntPtr h, int m, IntPtr w, IntPtr l);
        [DllImport("dwmapi")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int cb);
        [DllImport("dwmapi")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT v, int cb);
        [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
        [DllImport("user32")] static extern bool GetWindowRect(IntPtr h, out RECT r);
        [DllImport("user32")] static extern bool PrintWindow(IntPtr h, IntPtr dc, int f);
        [DllImport("kernel32", SetLastError = true)] static extern IntPtr OpenProcess(int a, bool i, uint p);
        [DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
        [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern bool QueryFullProcessImageNameW(IntPtr p, int f, StringBuilder s, ref int n);

        [StructLayout(LayoutKind.Sequential, Pack = 4)] struct KEY { public Guid G; public int Id; public KEY(string g, int i) { G = new Guid(g); Id = i; } }
        [StructLayout(LayoutKind.Explicit, Size = 24)] struct VAR { [FieldOffset(0)] public short Type; [FieldOffset(8)] public IntPtr P; }
        [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IStore { [PreserveSig] int GetCount(out int n); [PreserveSig] int GetAt(int i, out KEY k); [PreserveSig] int GetValue(ref KEY k, out VAR v); }
        [DllImport("shell32")] static extern int SHGetPropertyStoreForWindow(IntPtr h, ref Guid iid, out IStore s);
        [DllImport("shell32", CharSet = CharSet.Unicode)] static extern int SHGetPropertyStoreFromParsingName(string p, IntPtr bc, int f, ref Guid iid, out IStore s);
        [DllImport("ole32")] static extern int PropVariantClear(ref VAR v);

        static string Value(IStore s, KEY k)
        {
            VAR v; if (s.GetValue(ref k, out v) != 0) return "";
            string r = v.Type == 31 && v.P != IntPtr.Zero ? Marshal.PtrToStringUni(v.P) : "";
            PropVariantClear(ref v); return r;
        }
        static readonly KEY AppId = new KEY("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3", 5), Target = new KEY("B9B4B3FC-2B51-4A42-B5D8-324146AFCF25", 2);

        // AppUserModelID và file đích của một lối tắt
        public static void ReadLink(string path, out string aumid, out string exe)
        {
            aumid = exe = ""; Guid g = typeof(IStore).GUID; IStore s;
            if (SHGetPropertyStoreFromParsingName(path, IntPtr.Zero, 0, ref g, out s) != 0) return;
            aumid = Value(s, AppId); exe = Value(s, Target); Marshal.ReleaseComObject(s);
        }

        static readonly Dictionary<IntPtr, Win> known = new Dictionary<IntPtr, Win>();
        static readonly uint me = (uint)Process.GetCurrentProcess().Id;

        public static List<Win> List()
        {
            List<Win> l = new List<Win>(); HashSet<IntPtr> live = new HashSet<IntPtr>();
            EnumWindows(delegate(IntPtr h, IntPtr x)
            {
                if (!IsWindowVisible(h)) return true;
                int ex = GetWindowLongW(h, -20), cloak;
                if ((ex & 0x80) != 0 || ((ex & 0x40000) == 0 && (GetWindow(h, 4) != IntPtr.Zero || (ex & 0x08000000) != 0))) return true;
                if (DwmGetWindowAttribute(h, 14, out cloak, 4) == 0 && cloak != 0) return true;
                StringBuilder t = new StringBuilder(256);
                if (GetWindowTextW(h, t, 256) == 0) return true;
                Win w;
                if (!known.TryGetValue(h, out w))
                {
                    uint pid; GetWindowThreadProcessId(h, out pid);
                    if (pid == me) return true;
                    w = new Win { H = h, Exe = ExeOf(pid), Aumid = "" };
                    Guid g = typeof(IStore).GUID; IStore s;
                    if (SHGetPropertyStoreForWindow(h, ref g, out s) == 0) { w.Aumid = Value(s, AppId); Marshal.ReleaseComObject(s); }
                    if (w.Aumid.Length == 0 && w.Exe.EndsWith("\\explorer.exe", StringComparison.OrdinalIgnoreCase)) w.Aumid = "Microsoft.Windows.Explorer";
                    known[h] = w;
                }
                w.Title = t.ToString(); live.Add(h); l.Add(w);
                return true;
            }, IntPtr.Zero);
            foreach (IntPtr h in new List<IntPtr>(known.Keys)) if (!live.Contains(h) && !IsWindow(h)) known.Remove(h);
            return l;
        }

        static string ExeOf(uint pid)
        {
            IntPtr p = OpenProcess(0x1000, false, pid);
            if (p == IntPtr.Zero) return "";
            StringBuilder s = new StringBuilder(1024); int n = 1024;
            bool ok = QueryFullProcessImageNameW(p, 0, s, ref n); CloseHandle(p);
            return ok ? s.ToString() : "";
        }

        public static void Activate(IntPtr h) { if (IsIconic(h)) ShowWindowAsync(h, 9); SetForegroundWindow(h); }
        public static void Minimize(IntPtr h) { ShowWindowAsync(h, 6); }
        public static void Close(IntPtr h) { PostMessageW(h, 0x112, new IntPtr(0xF060), IntPtr.Zero); }

        // Cửa sổ đại diện cho h trong danh sách: hộp thoại thì là cửa sổ chính, trừ khi hộp thoại có thẻ riêng
        public static IntPtr Owner(IntPtr h)
        {
            h = GetAncestor(h, 2);
            for (IntPtr o; h != IntPtr.Zero && (GetWindowLongW(h, -20) & 0x40000) == 0 && (o = GetWindow(h, 4)) != IntPtr.Zero; ) h = o;
            return h;
        }
        [DllImport("user32")] static extern IntPtr GetAncestor(IntPtr h, uint f);
        public static bool Mine(IntPtr h) { uint p; GetWindowThreadProcessId(h, out p); return p == me; }
        // Cửa sổ trên cùng đang nằm ở màn hình này
        public static IntPtr TopOn(System.Drawing.Rectangle screen) { foreach (Win w in List()) if (!IsIconic(w.H) && !Mine(w.H) && Bounds(w.H).IntersectsWith(screen)) return w.H; return IntPtr.Zero; }
        public static System.Drawing.Rectangle Bounds(IntPtr h)
        {
            RECT r; if (DwmGetWindowAttribute(h, 9, out r, 16) != 0) GetWindowRect(h, out r);
            return System.Drawing.Rectangle.FromLTRB(r.L, r.T, r.R, r.B);
        }

        // Đang phủ kín màn hình (xem phim, chơi game). DWM trả toạ độ thật, chỉ khớp với toạ độ của app ở màn hình chính;
        // màn hình khác tỉ lệ phóng thì phải dùng GetWindowRect, vốn đã được Windows quy đổi.
        public static bool Fills(IntPtr h, System.Drawing.Rectangle screen, bool primary)
        {
            if (Maximized(h)) return false;
            if (primary) return Bounds(h).Contains(screen);
            RECT r; return GetWindowRect(h, out r) && System.Drawing.Rectangle.FromLTRB(r.L - 2, r.T - 2, r.R + 2, r.B + 2).Contains(screen);
        }

        // Ảnh nhỏ của cửa sổ. Gọi ở luồng nền; cửa sổ treo hoặc đang thu nhỏ thì trả null.
        public static System.Windows.Media.Imaging.BitmapSource Shot(IntPtr h, int maxW, int maxH)
        {
            // DWM trả toạ độ thật, còn GetWindowRect và PrintWindow theo toạ độ của luồng: phải cùng một hệ,
            // nếu không cửa sổ ở màn hình khác tỉ lệ phóng sẽ bị cắt lệch và dính mảng đen
            IntPtr old = SetThreadDpiAwarenessContext(new IntPtr(-4));
            try { return Shoot(h, maxW, maxH); }
            finally { if (old != IntPtr.Zero) SetThreadDpiAwarenessContext(old); }
        }
        [DllImport("user32")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
        static System.Windows.Media.Imaging.BitmapSource Shoot(IntPtr h, int maxW, int maxH)
        {
            if (IsIconic(h) || IsHungAppWindow(h)) return null;
            RECT r; if (!GetWindowRect(h, out r) || r.R - r.L < 8 || r.B - r.T < 8) return null;
            System.Drawing.Rectangle vis = Bounds(h); int w = r.R - r.L, t = r.B - r.T;
            using (System.Drawing.Bitmap b = new System.Drawing.Bitmap(w, t, System.Drawing.Imaging.PixelFormat.Format32bppRgb))
            {
                using (System.Drawing.Graphics g = System.Drawing.Graphics.FromImage(b)) { IntPtr dc = g.GetHdc(); bool ok = PrintWindow(h, dc, 2); g.ReleaseHdc(dc); if (!ok) return null; }
                double k = Math.Min(1, Math.Min(maxW / (double)vis.Width, maxH / (double)vis.Height)); int sw = Math.Max(1, (int)(vis.Width * k)), sh = Math.Max(1, (int)(vis.Height * k));
                using (System.Drawing.Bitmap s = new System.Drawing.Bitmap(sw, sh, System.Drawing.Imaging.PixelFormat.Format32bppRgb))
                {
                    using (System.Drawing.Graphics g = System.Drawing.Graphics.FromImage(s)) { g.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBilinear; g.DrawImage(b, new System.Drawing.Rectangle(0, 0, sw, sh), vis.X - r.L, vis.Y - r.T, vis.Width, vis.Height, System.Drawing.GraphicsUnit.Pixel); }
                    System.Drawing.Imaging.BitmapData d = s.LockBits(new System.Drawing.Rectangle(0, 0, sw, sh), System.Drawing.Imaging.ImageLockMode.ReadOnly, System.Drawing.Imaging.PixelFormat.Format32bppRgb);
                    System.Windows.Media.Imaging.BitmapSource o = System.Windows.Media.Imaging.BitmapSource.Create(sw, sh, 96, 96, System.Windows.Media.PixelFormats.Bgr32, null, d.Scan0, d.Stride * sh, d.Stride);
                    s.UnlockBits(d); o.Freeze(); return o;
                }
            }
        }
    }
}

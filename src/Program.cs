using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Windows;
using System.Windows.Media;

[assembly: AssemblyTitle("SuperWidgets")]
[assembly: AssemblyVersion("2.0.0.0")]

namespace SuperWidgets
{
    static class Program
    {
        // --test                       kiểm thử
        // --restore                    trả lại taskbar và icon desktop của Windows
        // --find                       tìm file, do tiến trình chính mở và ra lệnh qua stdin
        // --index <file>               quét toàn máy rồi thoát (chạy với quyền quản trị)
        // --guard <pid>                canh tiến trình chính, tự chạy khi ẩn taskbar
        // --shader <Glass.hlsl> <Glass.ps>   biên dịch lại shader sau khi sửa
        [STAThread]
        static int Main(string[] args)
        {
            if (args.Length > 0 && args[0] == "--test") return Tests.Run();
            if (args.Length == 1 && args[0] == "--find") return SuperFind.Finder.Run();
            if (args.Length == 2 && args[0] == "--index") return SuperFind.Engine.BuildFull(args[1]);
            if (args.Length == 2 && args[0] == "--guard") return Taskbar.Watch(int.Parse(args[1]));
            if (args.Length > 0 && args[0] == "--restore") return Taskbar.Ask();
            if (args.Length == 2 && args[0] == "--spawn") return Taskbar.Spawn(args[1]);
            if (args.Length == 3 && args[0] == "--shader") return Shader.Compile(args[1], args[2]);
            bool first;
            using (Mutex m = new Mutex(true, @"Local\SuperWidgets", out first))
            {
                if (!first) return 0;
                Config.Load();
                Application app = new Application(); app.ShutdownMode = ShutdownMode.OnExplicitShutdown;
                Host h = new Host();
                app.DispatcherUnhandledException += delegate(object s, System.Windows.Threading.DispatcherUnhandledExceptionEventArgs e) { Log(e.Exception); e.Handled = true; };
                AppDomain.CurrentDomain.UnhandledException += delegate(object s, UnhandledExceptionEventArgs e) { h.Restore(); Log(e.ExceptionObject as Exception); };
                app.SessionEnding += delegate { h.Restore(); };
                app.Startup += delegate { h.Begin(); };
                EventWaitHandle back = new EventWaitHandle(false, EventResetMode.AutoReset, @"Local\SuperWidgets.Restore");
                ThreadPool.RegisterWaitForSingleObject(back, delegate { app.Dispatcher.BeginInvoke((Action)delegate { Config.Set("hidebar", false); h.HideTaskbar(); }); }, null, -1, false);
                app.Run();
                GC.KeepAlive(m);
            }
            return 0;
        }

        static void Log(Exception ex)
        {
            try { Directory.CreateDirectory(Config.Dir); File.WriteAllText(Path.Combine(Config.Dir, "error.log"), DateTime.Now + "\r\n" + ex); }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }
    }

    static class Shader
    {
        [System.Runtime.InteropServices.DllImport("d3dcompiler_47", CharSet = System.Runtime.InteropServices.CharSet.Ansi)]
        static extern int D3DCompile(byte[] src, IntPtr n, string name, IntPtr def, IntPtr inc, string entry, string target, int f1, int f2, out IntPtr code, out IntPtr err);
        [System.Runtime.InteropServices.UnmanagedFunctionPointer(System.Runtime.InteropServices.CallingConvention.StdCall)] delegate IntPtr Get(IntPtr self);
        static byte[] Blob(IntPtr b)
        {
            IntPtr v = System.Runtime.InteropServices.Marshal.ReadIntPtr(b); Get p = Fn(v, 3), n = Fn(v, 4); byte[] r = new byte[n(b).ToInt32()];
            System.Runtime.InteropServices.Marshal.Copy(p(b), r, 0, r.Length); return r;
        }
        static Get Fn(IntPtr v, int i) { return (Get)System.Runtime.InteropServices.Marshal.GetDelegateForFunctionPointer(System.Runtime.InteropServices.Marshal.ReadIntPtr(v, i * IntPtr.Size), typeof(Get)); }
        public static int Compile(string from, string to)
        {
            byte[] s = File.ReadAllBytes(from); IntPtr c, e;
            int hr = D3DCompile(s, new IntPtr(s.Length), "Glass", IntPtr.Zero, IntPtr.Zero, "main", "ps_3_0", 1 << 15, 0, out c, out e);
            if (hr != 0) { File.WriteAllBytes(to + ".log", e == IntPtr.Zero ? new byte[0] : Blob(e)); return 1; }
            File.WriteAllBytes(to, Blob(c)); return 0;
        }
    }

    static class Tests
    {
        static int fails;
        static void Check(bool ok, string s) { Console.WriteLine((ok ? "PASS  " : "FAIL  ") + s); if (!ok) fails++; }

        static void Moon(int y, int m, int d, int ld, int lm, int ly, bool leap, string why)
        {
            Lunar l = Lunar.From(new DateTime(y, m, d));
            Check(l.Day == ld && l.Month == lm && l.Year == ly && l.Leap == leap, "âm lịch " + d + "/" + m + "/" + y + " = " + l.Day + "/" + l.Month + (l.Leap ? " nhuận" : "") + "/" + l.Year + " (" + why + ")");
        }

        public static int Run()
        {
            Console.SetOut(new StreamWriter(Console.OpenStandardOutput(), new System.Text.UTF8Encoding(false)) { AutoFlush = true }); // app không có cửa sổ dòng lệnh, chỉ ghi khi được chuyển hướng
            Moon(2024, 2, 10, 1, 1, 2024, false, "Tết Giáp Thìn"); Moon(2025, 1, 29, 1, 1, 2025, false, "Tết Ất Tỵ"); Moon(2026, 2, 17, 1, 1, 2026, false, "Tết Bính Ngọ");
            Moon(2007, 2, 17, 1, 1, 2007, false, "Tết Việt Nam sớm hơn Trung Quốc một ngày"); Moon(1985, 1, 21, 1, 1, 1985, false, "Tết Việt Nam sớm hơn Trung Quốc một tháng");
            Moon(2023, 3, 22, 1, 2, 2023, true, "tháng 2 nhuận"); Moon(2025, 7, 25, 1, 6, 2025, true, "tháng 6 nhuận"); Moon(2025, 9, 6, 15, 7, 2025, false, "rằm tháng bảy");
            Check(Lunar.From(new DateTime(2026, 12, 25)).YearName == "Bính Ngọ", "tên năm: " + Lunar.From(new DateTime(2026, 12, 25)).YearName);
            // Mỗi ngày phải nối tiếp ngày trước trong suốt 1901–2099
            DateTime d = new DateTime(1901, 1, 1); Lunar p = Lunar.From(d); bool chain = true; string bad = "";
            for (d = d.AddDays(1); d.Year < 2100; d = d.AddDays(1))
            {
                Lunar l = Lunar.From(d);
                bool ok = l.Day == p.Day + 1 ? l.Month == p.Month && l.Year == p.Year && l.Leap == p.Leap && l.Day <= 30
                    : l.Day == 1 && p.Day >= 29 && (l.Leap ? l.Month == p.Month && !p.Leap : l.Month == p.Month % 12 + 1) && l.Year == p.Year + (l.Month == 1 && !l.Leap ? 1 : 0);
                if (!ok && chain) { chain = false; bad = d.ToString("d/M/yyyy") + ": " + p.Day + "/" + p.Month + "/" + p.Year + " -> " + l.Day + "/" + l.Month + "/" + l.Year; }
                p = l;
            }
            Check(chain, "âm lịch liên tục 1901–2099 " + bad);
            Check(SystemCard.Bytes(1536) == "1.5 KB" && SystemCard.Bytes(16.0 * 1024 * 1024 * 1024) == "16 GB" && SystemCard.Bytes(0) == "0 B", "định dạng dung lượng");
            Check(FilesCard.RenameTarget(@"C:\a\Chrome.lnk", "Chrome", "Web") == @"C:\a\Web.lnk", "đổi tên lối tắt giữ đuôi .lnk");
            Check(FilesCard.RenameTarget(@"C:\a\b.txt", "b.txt", "c.md") == @"C:\a\c.md", "đổi tên file thường");
            foreach (string s in new[] { "", "  ", @"..\x", "a:b", "a/b" }) { bool threw = false; try { FilesCard.RenameTarget(@"C:\a\b.txt", "b.txt", s); } catch (ArgumentException) { threw = true; } Check(threw, "từ chối tên \"" + s + "\""); }
            // Đổi tên thật, chỉ trong thư mục test-work
            string w = Path.Combine(Path.GetFullPath("test-work"), "t" + DateTime.Now.ToString("HHmmssfff"));
            Directory.CreateDirectory(w + @"\photos"); File.WriteAllText(w + @"\photos\a.txt", "a"); File.WriteAllText(w + @"\b.txt", "b"); File.WriteAllText(w + @"\c.txt", "c");
            FilesCard.MoveTo(w + @"\photos", w + @"\Photos", true);
            Check(new DirectoryInfo(w).GetDirectories()[0].Name == "Photos" && File.Exists(w + @"\Photos\a.txt"), "đổi hoa/thường tên thư mục, giữ nội dung");
            bool kept = false; try { FilesCard.MoveTo(w + @"\b.txt", w + @"\c.txt", false); } catch (IOException) { kept = true; }
            Check(kept && File.ReadAllText(w + @"\b.txt") == "b" && File.ReadAllText(w + @"\c.txt") == "c", "không ghi đè file trùng tên");
            FilesCard.MoveTo(w + @"\b.txt", w + @"\d.txt", false); Check(File.ReadAllText(w + @"\d.txt") == "b", "đổi tên file");
            using (System.Drawing.Bitmap pic = new System.Drawing.Bitmap(300, 200))
            {
                for (int y = 0; y < 200; y++) for (int x = 0; x < 300; x++) pic.SetPixel(x, y, System.Drawing.Color.FromArgb(x % 256, y, (x * 7 + y * 3) % 256));
                Backdrop bd = new Backdrop(pic, new System.Drawing.Rectangle(0, 0, 300, 200)); int bw = 300 + 2 * Backdrop.Pad, bh = 200 + 2 * Backdrop.Pad; int[] got = new int[bw * bh]; bd.Sharp.CopyPixels(got, bw * 4, 0); int wrong = 0;
                for (int y = 0; y < bh; y++) for (int x = 0; x < bw; x++) if ((got[y * bw + x] & 0xFFFFFF) != (pic.GetPixel(Backdrop.Flip(x - Backdrop.Pad, 300), Backdrop.Flip(y - Backdrop.Pad, 200)).ToArgb() & 0xFFFFFF)) wrong++;
                Check(wrong == 0 && Backdrop.Flip(-1, 9) == 0 && Backdrop.Flip(9, 9) == 8, "nền kính lặp đối xứng ở mép");
            }
            WeakReference gone = Released(); GC.Collect(); GC.WaitForPendingFinalizers(); GC.Collect();
            Check(!gone.IsAlive, "kính đã đóng không bị giữ lại trong bộ nhớ");
            Readable(); Springs(); TabTests.Run(Check);
            float v; bool m; Check(Volume.Read(out v, out m), "đọc âm lượng: " + (v * 100).ToString("0"));
            fails += SuperFind.Tests.Run("test-work");
            Console.WriteLine(fails == 0 ? "TẤT CẢ ĐẠT" : fails + " LỖI");
            return fails;
        }

        // Chữ phải đọc được trên mọi hình nền, ở cả kính sáng và kính tối, kể cả trên nút
        [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
        static WeakReference Released() { GlassFx f = new GlassFx(); f.Release(); return new WeakReference(f); }

        static void Readable()
        {
            System.Drawing.Color[][] walls = {
                new[] { System.Drawing.Color.White, System.Drawing.Color.White }, new[] { System.Drawing.Color.Black, System.Drawing.Color.Black }, new[] { System.Drawing.Color.Black, System.Drawing.Color.White },
                new[] { System.Drawing.Color.Blue, System.Drawing.Color.Yellow }, new[] { System.Drawing.Color.Red, System.Drawing.Color.Cyan }, new[] { System.Drawing.Color.Lime, System.Drawing.Color.Magenta }, new[] { System.Drawing.Color.Gray, System.Drawing.Color.DarkOrange } };
            foreach (bool dark in new[] { false, true })
            {
                double worst = 99; long ms = 0;
                foreach (System.Drawing.Color[] c in walls)
                    using (System.Drawing.Bitmap b = new System.Drawing.Bitmap(900, 700, System.Drawing.Imaging.PixelFormat.Format32bppRgb))
                    {
                        using (System.Drawing.Graphics g = System.Drawing.Graphics.FromImage(b)) using (System.Drawing.SolidBrush br = new System.Drawing.SolidBrush(c[1])) { g.Clear(c[0]); g.FillRectangle(br, 300, 200, 300, 260); }
                        Stopwatch sw = Stopwatch.StartNew();
                        System.Drawing.Rectangle all = new System.Drawing.Rectangle(0, 0, 900, 700), card = new System.Drawing.Rectangle(170, 120, 560, 446);
                        Backdrop k = new Backdrop(b, all); ms = sw.ElapsedMilliseconds;
                        double a = Tone.Alpha(k.Histogram(card), dark); Color tint = dark ? Tone.DarkGlass : Tone.LightGlass, fill = Palette.FillOf(dark);
                        for (int y = card.Top + 30; y < card.Bottom - 30; y += 7) for (int x = card.Left + 30; x < card.Right - 30; x += 7)
                        {
                            int s = k.SoftAt(x, y), l = Tone.Luma(s); double q = 1.45;
                            Color v = Color.FromRgb(Sat((s >> 16) & 255, l, q), Sat((s >> 8) & 255, l, q), Sat(s & 255, l, q));
                            Color p = Tone.Mix(v, tint, a), on = Tone.Mix(p, Color.FromRgb(fill.R, fill.G, fill.B), fill.A / 255.0);
                            foreach (Color ink in Palette.Inks(dark)) worst = Math.Min(worst, Math.Min(Tone.Contrast(ink, p), Tone.Contrast(ink, on)));
                        }
                    }
                Check(worst >= 4.5, "chữ trên kính " + (dark ? "tối" : "sáng") + ": tương phản thấp nhất " + worst.ToString("0.0") + ":1 (dựng nền " + ms + " ms)");
            }
        }
        static byte Sat(int v, int l, double k) { return (byte)Math.Max(0, Math.Min(255, l + (v - l) * k)); }

        static void Springs()
        {
            MethodInfo step = typeof(Spring).GetMethod("Step", BindingFlags.NonPublic | BindingFlags.Instance);
            foreach (int hz in new[] { 30, 60, 144 })
            {
                double top = 0; Spring s = new Spring(0, 0.35, 1, delegate(double v) { top = Math.Max(top, v); }); s.Target = 100; int n = 0;
                while ((bool)step.Invoke(s, new object[] { 1.0 / hz }) && n++ < 5000) { }
                Check(s.Value == 100 && s.Velocity == 0 && top < 100.5 && n / (double)hz < 1.2, "lò xo " + hz + " khung/giây: dừng đúng đích sau " + (n / (double)hz).ToString("0.00") + " s, không vọt quá");
            }
        }
    }
}

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Windows.Forms;

[assembly: AssemblyTitle("SuperWidgets")]
[assembly: AssemblyVersion("1.0.0.0")]

namespace SuperWidgets
{
    static class Program
    {
        // --snap <png> [focus]   chụp thử mọi widget trên hình nền hiện tại, không hiện gì lên màn hình
        // --test                 kiểm thử
        [STAThread]
        static int Main(string[] args)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            if (args.Length > 0 && args[0] == "--test") return Tests.Run();
            if (args.Length > 1 && args[0] == "--snap") return Snap(args);
            bool first;
            using (Mutex m = new Mutex(true, @"Local\SuperWidgets", out first))
            {
                if (!first) return 0;
                Config.Load();
                Application.ThreadException += delegate(object s, ThreadExceptionEventArgs e) { Log(e.Exception); };
                Host h = new Host();
                AppDomain.CurrentDomain.UnhandledException += delegate(object s, UnhandledExceptionEventArgs e) { h.Restore(); Log(e.ExceptionObject as Exception); };
                h.Begin();
                Application.Run();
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

        static int Snap(string[] a)
        {
            Config.ReadOnly = true;
            Host h = new Host();
            List<Widget> all = new List<Widget>();
            foreach (string id in new[] { "clock", "music", "system", "big", "files" }) { Widget w = h.Add(id); IntPtr force = w.Handle; all.Add(w); }
            if (a.Length > 2) ((ClockCard)all[0]).ShowFocus(17 * 60 + 23);
            Stopwatch sw = Stopwatch.StartNew(); int tick = 0;
            Rectangle scr = Screen.PrimaryScreen.Bounds;
            foreach (Widget w in all) w.Compose().Dispose();
            while (sw.ElapsedMilliseconds < 6000)
            {
                Application.DoEvents(); Thread.Sleep(20);
                if (sw.ElapsedMilliseconds / 250 > tick) { tick++; ((SystemCard)all[2]).Sample(); }
                if (((FilesCard)all[4]).Waiting == 0 && ((MusicCard)all[1]).Ready && sw.ElapsedMilliseconds > 4000) break;
            }
            using (Bitmap b = new Bitmap(Wallpaper.For(scr)))
            {
                using (Graphics g = Graphics.FromImage(b))
                    foreach (Widget w in all) { Stopwatch t = Stopwatch.StartNew(); using (Bitmap c = w.Compose()) g.DrawImageUnscaled(c, w.Left - scr.X, w.Top - scr.Y); Console.WriteLine(w.Id + " " + t.ElapsedMilliseconds + " ms"); }
                b.Save(a[1], ImageFormat.Png);
            }
            return 0;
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
            float v; bool m; Check(Volume.Read(out v, out m), "đọc âm lượng: " + (v * 100).ToString("0"));
            Console.WriteLine(fails == 0 ? "TẤT CẢ ĐẠT" : fails + " LỖI");
            return fails;
        }
    }
}

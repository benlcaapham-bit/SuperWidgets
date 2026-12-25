using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using Path = System.IO.Path;

namespace SuperWidgets
{
    // Mở app, trang cài đặt hoặc địa chỉ web. Luôn chạy ở luồng riêng vì có thể phải chờ lâu.
    static class Launch
    {
        public static void Run(string what, bool admin = false, string args = null)
        {
            Thread t = new Thread(delegate()
            {
                try
                {
                    ProcessStartInfo si = new ProcessStartInfo(what) { UseShellExecute = true };
                    if (args != null) si.Arguments = args;
                    if (admin) si.Verb = "runas";
                    else if (what.StartsWith("shell:", StringComparison.OrdinalIgnoreCase)) si = new ProcessStartInfo("explorer.exe", what) { UseShellExecute = false };
                    using (Process.Start(si)) { }
                }
                catch (System.ComponentModel.Win32Exception ex) { if (ex.NativeErrorCode != 1223) Say(ex); } // 1223: bấm Không ở hộp thoại quyền
                catch (FileNotFoundException ex) { Say(ex); }
                catch (InvalidOperationException ex) { Say(ex); }
            });
            t.SetApartmentState(ApartmentState.STA); t.IsBackground = true; t.Start();
        }
        static void Say(Exception ex) { Application.Current.Dispatcher.BeginInvoke((Action)delegate { GlassDialog.Say(ex.Message); }); }
    }

    // Phím Windows bấm một mình thì mở menu của app. Mọi tổ hợp Win + phím khác vẫn như cũ.
    // Móc bàn phím chạy ở luồng riêng, chỉ nhìn đúng hai phím Windows, không ghi lại gì.
    static class WinKey
    {
        delegate IntPtr Proc(int code, IntPtr w, IntPtr l);
        [DllImport("user32", SetLastError = true)] static extern IntPtr SetWindowsHookExW(int id, Proc p, IntPtr mod, uint tid);
        [DllImport("user32")] static extern bool UnhookWindowsHookEx(IntPtr h);
        [DllImport("user32")] static extern IntPtr CallNextHookEx(IntPtr h, int code, IntPtr w, IntPtr l);
        [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern IntPtr GetModuleHandleW(string n);
        [DllImport("user32")] static extern int GetMessageW(out MSG m, IntPtr h, uint a, uint b);
        [DllImport("user32")] static extern bool PostThreadMessageW(uint tid, uint m, IntPtr w, IntPtr l);
        [DllImport("kernel32")] static extern uint GetCurrentThreadId();
        [DllImport("user32")] static extern void keybd_event(byte vk, byte scan, int f, IntPtr x);
        [DllImport("user32")] static extern bool RegisterHotKey(IntPtr h, int id, uint mod, uint vk);
        [DllImport("user32")] static extern bool UnregisterHotKey(IntPtr h, int id);
        [StructLayout(LayoutKind.Sequential)] struct MSG { public IntPtr h; public uint msg; public IntPtr w, l; public uint t; public int x, y; }
        static byte signal; // phím chức năng ảo không bàn phím nào có, dùng để tự báo cho mình

        static Proc keep; static uint thread; static bool alone;
        public const int HotId = 0x5357;

        // hear: cửa sổ nhận WM_HOTKEY. Đi vòng qua phím nóng để Windows cho phép menu giành bàn phím.
        public static void On(IntPtr hear)
        {
            if (thread != 0) return;
            signal = 0;
            foreach (byte k in new byte[] { 0x86, 0x84, 0x83, 0x82, 0x87 }) if (RegisterHotKey(hear, HotId, 0x4008, k)) { signal = k; break; } // Win + F23, F21, F20… tuỳ cái nào còn trống
            if (signal == 0) return;
            Thread t = new Thread(delegate()
            {
                thread = GetCurrentThreadId(); keep = Key;
                IntPtr h = SetWindowsHookExW(13, keep, GetModuleHandleW(null), 0);
                MSG m; while (h != IntPtr.Zero && GetMessageW(out m, IntPtr.Zero, 0, 0) > 0) { }
                if (h != IntPtr.Zero) UnhookWindowsHookEx(h);
                thread = 0;
            });
            t.IsBackground = true; t.Priority = ThreadPriority.Highest; t.Start();
        }
        public static void Off(IntPtr hear) { if (thread == 0) return; UnregisterHotKey(hear, HotId); PostThreadMessageW(thread, 0x12, IntPtr.Zero, IntPtr.Zero); }

        static IntPtr Key(int code, IntPtr w, IntPtr l)
        {
            if (code == 0)
            {
                int vk = Marshal.ReadInt32(l), flags = Marshal.ReadInt32(l, 8); bool up = (flags & 0x80) != 0, fake = (flags & 0x10) != 0;
                if (!fake)
                {
                    if (vk != 0x5B && vk != 0x5C) alone = false;
                    else if (!up) { if (!alone) alone = !AnyDown(); }
                    else if (alone)
                    {
                        alone = false;
                        // Chèn phím ảo vào giữa lúc phím Windows còn giữ, rồi mới thả: Windows coi đây là tổ hợp nên không mở Start gốc
                        keybd_event(signal, 0, 0, IntPtr.Zero); keybd_event(signal, 0, 2, IntPtr.Zero); keybd_event((byte)vk, 0, 3, IntPtr.Zero);
                        return new IntPtr(1);
                    }
                }
            }
            return CallNextHookEx(IntPtr.Zero, code, w, l);
        }
        [DllImport("user32")] static extern short GetAsyncKeyState(int vk);
        // Đang giữ Ctrl, Shift, Alt hoặc chuột thì không tính là bấm một mình
        static bool AnyDown() { foreach (int k in new[] { 0x10, 0x11, 0x12, 1, 2 }) if (GetAsyncKeyState(k) < 0) return true; return false; }
    }

    class AppInfo { public string Name, Id, Fold; public string Initials; public bool Minor; public string Launch { get { return "shell:AppsFolder\\" + Id; } } }

    // Mọi app đã cài, kể cả app từ Microsoft Store.
    static class AppList
    {
        static volatile List<AppInfo> all = new List<AppInfo>(); static volatile List<AppInfo> recent = new List<AppInfo>();
        static DateTime at = DateTime.MinValue; static int busy;
        public static event Action Loaded;
        public static List<AppInfo> All { get { return all; } }
        public static List<AppInfo> Recent { get { return recent; } }

        public static string Plain(string s)
        {
            StringBuilder b = new StringBuilder();
            foreach (char c in s.Normalize(NormalizationForm.FormD)) if (System.Globalization.CharUnicodeInfo.GetUnicodeCategory(c) != System.Globalization.UnicodeCategory.NonSpacingMark) b.Append(c == 'đ' || c == 'Đ' ? 'd' : char.ToLowerInvariant(c));
            return b.ToString();
        }

        public static void Refresh()
        {
            if ((DateTime.UtcNow - at).TotalMinutes < 3 || Interlocked.Exchange(ref busy, 1) == 1) return;
            Thread t = new Thread(delegate()
            {
                try { bool fresh = Load(); at = DateTime.UtcNow; Action l = Loaded; if (fresh && l != null) l(); }
                catch (COMException) { }
                catch (Microsoft.CSharp.RuntimeBinder.RuntimeBinderException) { }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
                finally { Interlocked.Exchange(ref busy, 0); }
            });
            t.SetApartmentState(ApartmentState.STA); t.IsBackground = true; t.Start();
        }

        static bool Load()
        {
            dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("Shell.Application"));
            List<AppInfo> l = new List<AppInfo>(); Dictionary<string, AppInfo> byName = new Dictionary<string, AppInfo>();
            foreach (dynamic it in shell.NameSpace("shell:AppsFolder").Items())
            {
                string n = (string)it.Name, id = (string)it.Path;
                if (string.IsNullOrEmpty(n) || string.IsNullOrEmpty(id)) continue;
                AppInfo a = new AppInfo { Name = n, Id = id, Fold = Plain(n), Initials = "" };
                foreach (string w in a.Fold.Split(new[] { ' ', '-', '.' }, StringSplitOptions.RemoveEmptyEntries)) a.Initials += w[0];
                // Trình gỡ, tài liệu, trang web: chỉ hiện khi tìm
                a.Minor = id.StartsWith("http", StringComparison.OrdinalIgnoreCase) || a.Fold.Contains("uninstall") || a.Fold.Contains("readme") || a.Fold.Contains("release notes") || a.Fold.StartsWith("go cai dat") || a.Fold.EndsWith(" help") || a.Fold.EndsWith(" website") || a.Fold.EndsWith(" documentation") || a.Fold.EndsWith(" manual");
                l.Add(a); byName[n] = a;
            }
            l.Sort(delegate(AppInfo a, AppInfo b) { return string.Compare(a.Name, b.Name, StringComparison.CurrentCultureIgnoreCase); });
            // Mới cài: lối tắt Start Menu tạo trong 30 ngày qua
            List<FileInfo> f = new List<FileInfo>();
            foreach (Environment.SpecialFolder s in new[] { Environment.SpecialFolder.CommonPrograms, Environment.SpecialFolder.Programs })
                try { f.AddRange(new DirectoryInfo(Environment.GetFolderPath(s)).GetFiles("*.lnk", SearchOption.AllDirectories)); } catch (IOException) { } catch (UnauthorizedAccessException) { }
            f.Sort(delegate(FileInfo a, FileInfo b) { return b.CreationTimeUtc.CompareTo(a.CreationTimeUtc); });
            List<AppInfo> r = new List<AppInfo>();
            foreach (FileInfo x in f) { AppInfo a; if (r.Count == 6 || (DateTime.UtcNow - x.CreationTimeUtc).TotalDays > 30) break; if (byName.TryGetValue(Path.GetFileNameWithoutExtension(x.Name), out a) && !a.Minor && !r.Contains(a)) r.Add(a); }
            // Không đổi gì thì thôi, để danh sách đang xem không bị dựng lại
            StringBuilder key = new StringBuilder(); foreach (AppInfo a in l) key.Append(a.Id).Append("|"); key.Append("#"); foreach (AppInfo a in r) key.Append(a.Id).Append('|');
            bool same = key.ToString() == sign; sign = key.ToString(); all = l; recent = r;
            return !same;
        }
        static string sign;

        // Điểm khớp; 0 = không khớp
        static int Score(AppInfo a, string q, string[] words)
        {
            foreach (string w in words) if (!a.Fold.Contains(w)) return words.Length == 1 && q.Length > 1 && a.Initials.StartsWith(q, StringComparison.Ordinal) ? 300 : 0;
            int i = a.Fold.IndexOf(q, StringComparison.Ordinal);
            int s = a.Fold == q ? 1000 : i == 0 ? 700 : i > 0 && !char.IsLetterOrDigit(a.Fold[i - 1]) ? 500 : i > 0 ? 250 : 200;
            return Math.Max(1, s - Math.Min(60, a.Fold.Length) - (a.Minor ? 600 : 0));
        }
        public static List<AppInfo> Find(string text)
        {
            string q = Plain(text).Trim(); string[] words = q.Split(new[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);
            List<KeyValuePair<int, AppInfo>> l = new List<KeyValuePair<int, AppInfo>>();
            if (words.Length > 0) foreach (AppInfo a in all) { int s = Score(a, q, words); if (s > 0) l.Add(new KeyValuePair<int, AppInfo>(s, a)); }
            l.Sort(delegate(KeyValuePair<int, AppInfo> a, KeyValuePair<int, AppInfo> b) { int c = b.Key.CompareTo(a.Key); return c != 0 ? c : string.Compare(a.Value.Name, b.Value.Name, StringComparison.CurrentCultureIgnoreCase); });
            List<AppInfo> r = new List<AppInfo>(); foreach (KeyValuePair<int, AppInfo> k in l) r.Add(k.Value); return r;
        }
    }

    // Vùng cuộn mềm: chỉ dựng những hàng đang thấy.
    class Sheet : Grid
    {
        public class Row { public double Y, H; public Func<FrameworkElement> Make; public FrameworkElement Now; }
        readonly double w, h; readonly Canvas canvas = new Canvas(); readonly TranslateTransform at = new TranslateTransform(); readonly Spring scroll, gripShow; readonly Border grip = new Border();
        readonly GradientStop top = new GradientStop(Colors.Black, 0), bottom = new GradientStop(Colors.Black, 1); List<Row> rows = new List<Row>(); double total;

        public Sheet(Palette pal, double w, double h)
        {
            this.w = w; this.h = h; Width = w; Height = h; Background = Brushes.Transparent;
            Grid view = new Grid(); view.ClipToBounds = true; canvas.RenderTransform = at; view.Children.Add(canvas); Children.Add(view);
            LinearGradientBrush m = new LinearGradientBrush(); m.StartPoint = new Point(0, 0); m.EndPoint = new Point(0, 1); double e = 22 / h;
            m.GradientStops.Add(top); m.GradientStops.Add(new GradientStop(Colors.Black, e)); m.GradientStops.Add(new GradientStop(Colors.Black, 1 - e)); m.GradientStops.Add(bottom); view.OpacityMask = m;
            grip.Width = 4; grip.CornerRadius = new CornerRadius(2); grip.Background = pal.Dim; grip.HorizontalAlignment = HorizontalAlignment.Right; grip.VerticalAlignment = VerticalAlignment.Top; grip.IsHitTestVisible = false; grip.Opacity = 0; Children.Add(grip);
            scroll = new Spring(0, 0.34, 1, delegate { Lay(); });
            gripShow = new Spring(0, 0.4, 1, delegate(double v) { grip.Opacity = 0.55 * Math.Max(0, Math.Min(1, v)); });
            MouseEnter += delegate { if (Max > 0) gripShow.To(1); }; MouseLeave += delegate { gripShow.To(0); };
            MouseWheel += delegate(object s, MouseWheelEventArgs a)
            {
                a.Handled = true; double to = Math.Max(0, Math.Min(Max, scroll.Target - a.Delta / 120.0 * 110));
                if (to == scroll.Target && Math.Abs(scroll.Value - to) < 2) { scroll.Damping = 0.7; scroll.To(to, -Math.Sign(a.Delta) * 260); } else { scroll.Damping = 1; scroll.To(to); }
            };
        }
        double Max { get { return Math.Max(0, total - h); } }
        public void Set(List<Row> r)
        {
            canvas.Children.Clear(); rows = r; total = 0;
            foreach (Row x in r) { x.Y = total; total += x.H; }
            scroll.Jump(0); Lay();
        }
        public void Reveal(int i) { if (i < 0 || i >= rows.Count) return; Row r = rows[i]; scroll.Damping = 1; if (r.Y < scroll.Target + 10) scroll.To(Math.Max(0, r.Y - 10)); else if (r.Y + r.H > scroll.Target + h - 10) scroll.To(Math.Min(Max, r.Y + r.H - h + 10)); }
        void Lay()
        {
            double y = scroll.Value; at.Y = -y;
            foreach (Row r in rows)
            {
                bool on = r.Y + r.H > y - 60 && r.Y < y + h + 60;
                if (on && r.Now == null) { r.Now = r.Make(); r.Now.Width = w; r.Now.Height = r.H; Canvas.SetTop(r.Now, r.Y); canvas.Children.Add(r.Now); }
                else if (!on && r.Now != null) { canvas.Children.Remove(r.Now); r.Now = null; }
            }
            double max = Max;
            top.Color = Color.FromArgb((byte)(255 * (1 - Math.Max(0, Math.Min(1, y / 24)))), 0, 0, 0); bottom.Color = Color.FromArgb((byte)(255 * (1 - Math.Max(0, Math.Min(1, (max - y) / 24)))), 0, 0, 0);
            double g = max <= 0 ? 0 : Math.Max(28, h * h / total); grip.Height = g; grip.Margin = new Thickness(0, max <= 0 ? 0 : (h - g) * Math.Max(0, Math.Min(1, y / max)), 2, 0);
        }
    }

    // Menu Start kính: ô tìm, app ghim, mọi app, và các nút nguồn.
    class StartMenu : GlassPopup
    {
        const double W = 648, Side = 24, Tile = 100, TileH = 94; const int Cols = 6;
        static readonly string file = Path.Combine(Config.Dir, "start.txt");
        static Thumbs icons; static event Action IconReady;
        readonly Host host; readonly TextBox box = new TextBox(); readonly TextBlock cue; readonly Segments tabs; readonly Grid page = new Grid(); readonly double bodyH;
        readonly List<KeyValuePair<Image, string>> waiting = new List<KeyValuePair<Image, string>>();
        List<string> pins; Sheet sheet; readonly List<Tap> hits = new List<Tap>(); readonly List<Action> acts = new List<Action>(); readonly List<string> names = new List<string>(); int sel; bool finding;

        public static double Tall(double free) { return Math.Max(420, Math.Min(660, free)); }

        public StartMenu(Host h, double height) : base(W, height, 34)
        {
            host = h; Title = "SuperWidgets Start"; bodyH = height - 76 - 44 - 72;
            if (icons == null) icons = new Thumbs((int)Math.Round(44 * Dpi), delegate { Application.Current.Dispatcher.BeginInvoke((Action)delegate { if (IconReady != null) IconReady(); }); }, 4);
            pins = ReadPins();

            Border b = Ui.At(Root, new Border(), Side, 20, W - 2 * Side, 44); b.CornerRadius = new CornerRadius(22); b.Background = Pal.Fill; b.IsHitTestVisible = false;
            Path0(Side + 16, 34);
            cue = Ui.At(Root, Ui.Text("Tìm ứng dụng, cài đặt hoặc trên web", 15.5, false, Pal.Dim), Side + 46, 20, 440, 43);
            box.Background = Brushes.Transparent; box.BorderThickness = new Thickness(0); box.FontSize = 15.5; box.Foreground = Pal.Text; box.CaretBrush = Pal.Text; box.VerticalContentAlignment = VerticalAlignment.Center; box.FocusVisualStyle = null;
            Ui.At(Root, box, Side + 42, 20, W - 2 * Side - 60, 44);
            box.TextChanged += delegate { cue.Visibility = box.Text.Length == 0 ? Visibility.Visible : Visibility.Hidden; Search(); };

            tabs = Ui.At(Root, new Segments(Pal, new[] { "Đã ghim", "Tất cả" }, 0, 220, 32, 12.5), Side, 78, 220, 32);
            tabs.Changed += delegate(int i) { Show(i == 0 ? Pinned() : Everything(), i == 0 ? -60 : 60); box.Focus(); };
            Ui.At(Root, page, 0, 120, W, bodyH);
            Foot(height - 62);
            Show(Pinned(), 0);

            Action ready = delegate { Fill(); }; Action loaded = delegate { Dispatcher.BeginInvoke((Action)delegate { if (Leaving) return; if (box.Text.Length > 0) { string was = sel < names.Count ? names[sel] : null; Search(); int i = names.IndexOf(was); if (i > 0) Mark(i); } else Show(tabs.Selected == 0 ? Pinned() : Everything(), 0); }); };
            IconReady += ready; AppList.Loaded += loaded; Closed += delegate { IconReady -= ready; AppList.Loaded -= loaded; };
            Loaded += delegate { box.Focus(); }; Activated += delegate { box.Focus(); };
            AppList.Refresh();
            PreviewKeyDown += Keys;
        }
        void Path0(double x, double y) { System.Windows.Shapes.Path p = Ui.Icon("M6.5,0 A6.5,6.5 0 1 1 6.4,0 M11.3,11.3 L16.5,16.5", Pal.Dim, 2.1); Ui.At(Root, p, x, y, 18, 18); }

        // ---------- Trang ----------

        void Show(List<Sheet.Row> rows, double dx)
        {
            waiting.Clear(); sheet = new Sheet(Pal, W - 8, bodyH); sheet.HorizontalAlignment = HorizontalAlignment.Left; sheet.Set(rows);
            Ui.Swap(page, sheet, dx, 0); Fill();
        }

        Sheet.Row Head(string s) { return new Sheet.Row { H = 30, Make = delegate { TextBlock t = Ui.Text(s, 12.5, true, Pal.Dim); t.Margin = new Thickness(Side + 6, 4, 0, 0); return t; } }; }

        void Tiles(List<Sheet.Row> rows, List<AppInfo> l)
        {
            for (int i = 0; i < l.Count; i += Cols)
            {
                List<AppInfo> part = l.GetRange(i, Math.Min(Cols, l.Count - i));
                rows.Add(new Sheet.Row { H = TileH, Make = delegate { Canvas c = new Canvas(); for (int k = 0; k < part.Count; k++) { FrameworkElement t = TileOf(part[k]); Canvas.SetLeft(t, Side + k * Tile); c.Children.Add(t); } Fill(); return c; } });
            }
        }

        List<Sheet.Row> Pinned()
        {
            List<Sheet.Row> r = new List<Sheet.Row>(); List<AppInfo> all = AppList.All, p = new List<AppInfo>();
            foreach (string id in pins) { AppInfo a = all.Find(delegate(AppInfo q) { return q.Id == id; }); if (a != null) p.Add(a); }
            if (p.Count == 0 && all.Count > 0) r.Add(new Sheet.Row { H = 60, Make = delegate { TextBlock t = Ui.Text("Chưa ghim gì. Sang thẻ Tất cả, nhấp phải vào app rồi chọn Ghim vào Start.", 13, false, Pal.Dim); t.TextAlignment = TextAlignment.Center; return t; } });
            Tiles(r, p);
            if (AppList.Recent.Count > 0) { r.Add(Head("Mới cài gần đây")); Tiles(r, AppList.Recent); }
            return r;
        }

        List<Sheet.Row> Everything()
        {
            List<Sheet.Row> r = new List<Sheet.Row>(); string letter = null; List<AppInfo> group = new List<AppInfo>();
            foreach (AppInfo a in AppList.All)
            {
                if (a.Minor) continue;
                string c = char.IsLetter(a.Fold.Length > 0 ? a.Fold[0] : '#') ? a.Fold.Substring(0, 1).ToUpperInvariant() : "#";
                if (c != letter) { if (group.Count > 0) { r.Add(Head(letter)); Tiles(r, group); } letter = c; group = new List<AppInfo>(); }
                group.Add(a);
            }
            if (group.Count > 0) { r.Add(Head(letter)); Tiles(r, group); }
            return r;
        }

        Tap TileOf(AppInfo a)
        {
            Tap t = new Tap(Pal.Fill, 18, 0); t.Width = Tile - 4; t.Height = TileH - 4;
            Image i = Ui.At(t, Pic(a, 42), (Tile - 4 - 42) / 2, 9, 42, 42);
            TextBlock n = Ui.At(t, Ui.Text(a.Name, 11.5, false, Pal.Text), 5, 56, Tile - 14, 32); n.Padding = new Thickness(0); n.TextWrapping = TextWrapping.Wrap; n.TextAlignment = TextAlignment.Center; n.VerticalAlignment = VerticalAlignment.Top; n.LineHeight = 15; n.LineStackingStrategy = LineStackingStrategy.BlockLineHeight;
            t.Click += delegate { Open(a, false); };
            t.MouseRightButtonUp += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; Menu(a); };
            return t;
        }
        Image Pic(AppInfo a, double size)
        {
            Image i = new Image(); i.Width = i.Height = size; i.IsHitTestVisible = false; RenderOptions.SetBitmapScalingMode(i, BitmapScalingMode.HighQuality);
            waiting.Add(new KeyValuePair<Image, string>(i, a.Launch)); return i;
        }
        void Fill()
        {
            for (int k = waiting.Count - 1; k >= 0; k--) { BitmapSource b = icons.Get(waiting[k].Value, 0); if (b == null) continue; Image i = waiting[k].Key; waiting.RemoveAt(k); i.Source = b; }
        }

        // ---------- Tìm ----------

        static readonly string[,] settings = {
            { "Cài đặt Windows", "cai dat settings", "ms-settings:" }, { "Màn hình", "man hinh display do phan giai", "ms-settings:display" }, { "Âm thanh", "am thanh sound loa mic", "ms-settings:sound" }, { "Wi-Fi", "wifi mang khong day", "ms-settings:network-wifi" },
            { "Bluetooth", "bluetooth tai nghe thiet bi", "ms-settings:bluetooth" }, { "Ứng dụng đã cài", "ung dung da cai go cai dat uninstall apps", "ms-settings:appsfeatures" }, { "Windows Update", "cap nhat update", "ms-settings:windowsupdate" }, { "Hình nền", "hinh nen wallpaper background", "ms-settings:personalization-background" },
            { "Dung lượng lưu trữ", "dung luong luu tru storage o dia", "ms-settings:storagesense" }, { "Ngôn ngữ và bàn phím", "ngon ngu ban phim language keyboard", "ms-settings:regionlanguage" }, { "Máy in", "may in printer", "ms-settings:printers" }, { "Bảng điều khiển", "bang dieu khien control panel", "control.exe" }, { "Trình quản lý tác vụ", "quan ly tac vu task manager", "taskmgr.exe" } };

        void Search()
        {
            string q = box.Text.Trim(); bool on = q.Length > 0;
            if (!on) { if (finding) { finding = false; tabs.IsHitTestVisible = true; Ui.Fade(tabs, 1, 0.2); Show(tabs.Selected == 0 ? Pinned() : Everything(), 0); } return; }
            if (!finding) { finding = true; tabs.IsHitTestVisible = false; Ui.Fade(tabs, 0.35, 0.2); }
            hits.Clear(); acts.Clear(); names.Clear(); waiting.Clear(); sel = 0; Canvas list = new Canvas(); double y = 0; string f = AppList.Plain(q);
            List<AppInfo> l = AppList.Find(q); int room = (int)(bodyH / 52) - 3;
            for (int i = 0; i < Math.Min(l.Count, Math.Max(2, room)); i++) { AppInfo a = l[i]; Tap t = Line(list, ref y, a.Name, "Ứng dụng", Pic(a, 32), delegate { Open(a, false); }); t.MouseRightButtonUp += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; Menu(a); }; }
            for (int i = 0; i < settings.GetLength(0) && y + 52 * 3 <= bodyH; i++) { if (f.Length < 2 || !settings[i, 1].Contains(f)) continue; string to = settings[i, 2]; Line(list, ref y, settings[i, 0], "Cài đặt", Glyph("M8,0 V4 M8,12 V16 M0,8 H4 M12,8 H16 M8,4.6 A3.4,3.4 0 1 1 7.9,4.6"), delegate { Go(to); }); }
            if (y + 52 <= bodyH && FindFiles.Ready) Line(list, ref y, "Tìm file “" + Cut(q) + "”", "SuperFind", Glyph("M2,0 H9 L13,4 V15 H2 Z M9,0 V4 H13"), delegate { Dismiss(); FindFiles.Open(q); });
            if (y + 52 <= bodyH) Line(list, ref y, "Tìm “" + Cut(q) + "” trên web", "Google", Glyph("M7.5,0 A7.5,7.5 0 1 1 7.4,0 M0,7.5 H15 M7.5,0 C2.5,4 2.5,11 7.5,15 M7.5,0 C12.5,4 12.5,11 7.5,15"), delegate { Go("https://www.google.com/search?q=" + Uri.EscapeDataString(q)); });
            page.Children.Clear(); page.Children.Add(list); Fill(); Mark(0);
        }
        static string Cut(string s) { return s.Length > 32 ? s.Substring(0, 30) + "…" : s; }
        FrameworkElement Glyph(string d) { Grid g = new Grid { Width = 32, Height = 32 }; g.Children.Add(Ui.Icon(d, Pal.Accent, 1.8)); return g; }
        Tap Line(Canvas host0, ref double y, string name, string kind, FrameworkElement icon, Action act)
        {
            Tap t = new Tap(Pal.Fill, 16, 0); t.Width = W - 2 * Side; t.Height = 48; Canvas.SetLeft(t, Side); Canvas.SetTop(t, y); y += 52;
            Ui.At(t, icon, 12, 8, 32, 32); Ui.At(t, Ui.Text(name, 14.5, false, Pal.Text), 58, 0, 400, 48); TextBlock k = Ui.At(t, Ui.Text(kind, 12, false, Pal.Dim), W - 2 * Side - 136, 0, 120, 48); k.TextAlignment = TextAlignment.Right;
            t.Click += act; host0.Children.Add(t); hits.Add(t); acts.Add(act); names.Add(name); return t;
        }
        void Mark(int i) { if (hits.Count == 0) return; sel = Math.Max(0, Math.Min(hits.Count - 1, i)); for (int k = 0; k < hits.Count; k++) hits[k].SetRest(k == sel ? 1 : 0); }

        void Keys(object s, KeyEventArgs e)
        {
            if (Leaving) return;
            if (e.Key == Key.Down && finding) { e.Handled = true; Mark(sel + 1); }
            else if (e.Key == Key.Up && finding) { e.Handled = true; Mark(sel - 1); }
            else if (e.Key == Key.Enter && finding && sel < acts.Count) { e.Handled = true; acts[sel](); }
            else if (e.Key == Key.Tab && !finding) { e.Handled = true; tabs.Select(1 - tabs.Selected); Show(tabs.Selected == 0 ? Pinned() : Everything(), tabs.Selected == 0 ? -60 : 60); }
        }

        // ---------- Hành động ----------

        void Go(string what) { Dismiss(); Launch.Run(what); }
        void Open(AppInfo a, bool admin) { Dismiss(); Launch.Run(a.Launch, admin); }

        static KeyValuePair<string, Action> Do(string s, Action a) { return new KeyValuePair<string, Action>(s, a); }
        protected override void Escape() { if (box.Text.Length > 0) box.Clear(); else Dismiss(); }
        // Đóng Start thì menu con (nhất là menu nguồn) phải đóng theo
        public override void Dismiss() { GlassMenu m = sub; sub = null; if (m != null) m.Dismiss(); base.Dismiss(); }
        GlassMenu sub;
        // Mở menu con mà không làm Start đóng lại; bấm ra ngoài cả hai thì đóng cả hai
        void Sub(List<KeyValuePair<string, Action>> l, System.Drawing.Point at)
        {
            Sticky = true; if (sub != null) sub.Dismiss(); GlassMenu m = sub = new GlassMenu(l);
            m.Closed += delegate { if (sub != m) return; sub = null; Sticky = false; if (Leaving) return; if (m.Outside && !IsActive) Dismiss(); else { Activate(); box.Focus(); } };
            m.Popup(at);
        }
        void Menu(AppInfo a)
        {
            bool on = pins.Contains(a.Id);
            Sub(new List<KeyValuePair<string, Action>> {
                Do("Mở", delegate { Open(a, false); }), Do("Chạy với quyền quản trị", delegate { Open(a, true); }),
                Do(on ? "Bỏ ghim khỏi Start" : "Ghim vào Start", delegate { if (on) pins.Remove(a.Id); else pins.Add(a.Id); SavePins(); if (!finding && tabs.Selected == 0) Show(Pinned(), 0); }),
                Do("Ghim vào dock", host.DockOn ? delegate { host.PinToDock(a.Id, a.Name); } : (Action)null),
                Do("Gỡ cài đặt…", delegate { Go("ms-settings:appsfeatures"); }) }, System.Windows.Forms.Cursor.Position);
        }

        void Foot(double y)
        {
            Border line = Ui.At(Root, new Border(), Side, y - 6, W - 2 * Side, 1); line.Background = Pal.Fill;
            string user = Environment.UserName;
            Border face = Ui.At(Root, new Border(), Side + 4, y + 8, 34, 34); face.CornerRadius = new CornerRadius(17); face.Background = Pal.Accent; TextBlock l = Ui.Text(user.Substring(0, 1).ToUpperInvariant(), 15, true, Pal.OnAccent); l.HorizontalAlignment = HorizontalAlignment.Center; face.Child = l;
            Ui.At(Root, Ui.Text(user, 13.5, true, Pal.Text), Side + 48, y + 8, 180, 34);
            string home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile); double x = W - Side - 38 * 5 - 16;
            Small(x, y + 6, "M1,0 H9 L13,4 V16 H1 Z M4,8 H10 M4,11.5 H10", "Tài liệu", delegate { Go(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments)); });
            Small(x + 40, y + 6, "M7,0 V10 M2.5,6 L7,10.5 L11.5,6 M0,14.5 H14", "Tải xuống", delegate { Go(Path.Combine(home, "Downloads")); });
            Small(x + 80, y + 6, "M0,0 H16 V13 H0 Z M0,10 L5,5.5 L9,9 L11.5,7 L16,11", "Ảnh", delegate { Go(Environment.GetFolderPath(Environment.SpecialFolder.MyPictures)); });
            Small(x + 120, y + 6, "M0,3 H7 M11,3 H16 M9,1 V5 M0,8 H3 M7,8 H16 M5,6 V10 M0,13 H9 M13,13 H16 M11,11 V15", "Cài đặt Windows", delegate { Go("ms-settings:"); });
            Tap p = Small(x + 164, y + 6, "M4.5,2.5 A7,7 0 1 0 11.5,2.5 M8,0 V7", "Nguồn", null);
            p.Click += delegate
            {
                Point at = p.PointToScreen(new Point(0, 0));
                Sub(new List<KeyValuePair<string, Action>> {
                    Do("Khoá máy", delegate { Dismiss(); LockWorkStation(); }), Do("Ngủ", delegate { Dismiss(); System.Windows.Forms.Application.SetSuspendState(System.Windows.Forms.PowerState.Suspend, false, false); }),
                    Do("Đăng xuất", delegate { Dismiss(); Launch.Run("shutdown.exe", false, "/l"); }), Do("Khởi động lại", delegate { Dismiss(); Launch.Run("shutdown.exe", false, "/r /t 0"); }), Do("Tắt máy", delegate { Dismiss(); Launch.Run("shutdown.exe", false, "/s /hybrid /t 0"); }) },
                    new System.Drawing.Point((int)at.X, (int)(at.Y - (16 + 5 * 34 + 8) * Dpi)));
            };
        }
        [DllImport("user32")] static extern bool LockWorkStation();
        Tap Small(double x, double y, string icon, string tip, Action act)
        {
            Tap t = Ui.At(Root, new Tap(Pal.Fill, 19, 0), x, y, 38, 38); t.Children.Add(Ui.Icon(icon, Pal.Text, 1.7)); if (act != null) t.Click += act;
            TextBlock b = Ui.Text(tip, 11.5, true, Pal.Dim); b.Opacity = 0; b.TextAlignment = TextAlignment.Right; Ui.At(Root, b, W - Side - 38 * 5 - 16 - 134, y, 124, 38);
            t.MouseEnter += delegate { Ui.Fade(b, 1, 0.12); }; t.MouseLeave += delegate { Ui.Fade(b, 0, 0.12); };
            return t;
        }

        // ---------- App ghim ----------

        static List<string> ReadPins()
        {
            try { if (File.Exists(file)) return new List<string>(File.ReadAllLines(file)); } catch (IOException) { } catch (UnauthorizedAccessException) { }
            // Lần đầu: vài app thường dùng nếu máy có
            List<string> r = new List<string>(); string[] want = { "chrome", "coc coc", "microsoft edge", "zalo", "capcut", "canva", "word 20", "excel", "powerpoint", "outlook", "photos", "calculator", "microsoft store", "settings", "file explorer", "notepad", "snipping tool", "paint" };
            foreach (string w in want) { List<AppInfo> l = AppList.Find(w); if (l.Count > 0 && !l[0].Minor && l[0].Fold.Contains(w) && !r.Contains(l[0].Id)) r.Add(l[0].Id); }
            return r;
        }
        void SavePins() { try { Directory.CreateDirectory(Config.Dir); File.WriteAllLines(file, pins.ToArray()); } catch (IOException) { } catch (UnauthorizedAccessException) { } }
    }

    // Chuyển câu tìm sang SuperFind: gọi cửa sổ lên rồi gõ hộ
    static class FindFiles
    {
        [DllImport("user32")] static extern bool AllowSetForegroundWindow(int pid);
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
        [StructLayout(LayoutKind.Sequential)] struct INPUT { public int type; int pad; public short vk, scan; public int flags, time; int pad2; public IntPtr extra; long pad3; }
        [DllImport("user32")] static extern uint SendInput(uint n, INPUT[] i, int cb);
        public static bool Ready { get { EventWaitHandle e; if (!EventWaitHandle.TryOpenExisting(@"Local\SuperFind.Show", out e)) return false; e.Close(); return true; } }
        public static void Open(string q)
        {
            Thread t = new Thread(delegate()
            {
                EventWaitHandle e; if (!EventWaitHandle.TryOpenExisting(@"Local\SuperFind.Show", out e)) return;
                AllowSetForegroundWindow(-1); e.Set(); e.Close();
                for (int i = 0; i < 40; i++)
                {
                    Thread.Sleep(50); StringBuilder s = new StringBuilder(64); GetWindowTextW(Windows0.GetForegroundWindow(), s, 64);
                    if (s.ToString() != "SuperFind") continue; // chỉ gõ khi đúng cửa sổ SuperFind đang nhận phím
                    Thread.Sleep(60); List<INPUT> l = new List<INPUT>();
                    foreach (char c in q) { l.Add(new INPUT { type = 1, scan = (short)c, flags = 4 }); l.Add(new INPUT { type = 1, scan = (short)c, flags = 6 }); }
                    SendInput((uint)l.Count, l.ToArray(), Marshal.SizeOf(typeof(INPUT))); return;
                }
            });
            t.IsBackground = true; t.Start();
        }
    }
}

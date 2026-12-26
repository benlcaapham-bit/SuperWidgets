using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Net.NetworkInformation;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Threading;
using Forms = System.Windows.Forms;
using Path = System.IO.Path;
using Point = System.Windows.Point;
using Rectangle = System.Drawing.Rectangle;
using Color = System.Windows.Media.Color;
using Brushes = System.Windows.Media.Brushes;
using Image = System.Windows.Controls.Image;

namespace SuperWidgets
{
    // Thanh dock kính ở mép dưới, mỗi màn hình một thanh: app ghim, cửa sổ đang mở, giờ, mạng, âm lượng.
    class Dock : GlassWindow
    {
        [DllImport("user32")] static extern void keybd_event(byte vk, byte scan, int f, IntPtr x);
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);

        class App
        {
            public IntPtr Lone; public string Aumid = "", Exe = "", Launch = "", Name = ""; public bool Pinned;
            public List<Win> Wins = new List<Win>();
            public Grid Box; public Image Pic; public Border Dot; public ScaleTransform Zoom; public TranslateTransform At;
            public Spring X, Size, DotW, Jump, Show; public double Home; public bool Down, Gone;
        }

        const double H = 60, Cell = 50, IconW = 38, Room = 84, Side = 12, StartW = 48;
        static readonly string pins = Path.Combine(Config.Dir, "pins.txt");
        readonly Host host; readonly Thumbs icons;
        readonly List<App> apps = new List<App>();
        readonly Canvas row = new Canvas(); readonly Grid right = new Grid(); readonly Border line = new Border(), bubble = new Border(); readonly TextBlock bubbleText;
        readonly Tap start; readonly Roll time; readonly TextBlock date; readonly System.Windows.Shapes.Path net, sound; readonly TextBlock power; double rightW;
        readonly Spring width, slide, bubbleShow, bubbleX;
        readonly DispatcherTimer soon = new DispatcherTimer(), watch = new DispatcherTimer(), rest = new DispatcherTimer(), look = new DispatcherTimer();
        double mouse = -1; App over; Preview preview; bool shown = true, reserved, live; Rectangle screen; readonly bool main;
        IntPtr front;

        public Dock(Host h, Forms.Screen on) : base(600, H, 24, 1, (on.Bounds.Width / Dpi - 600) / 2, Room)
        {
            host = h; Topmost = true; Title = "SuperWidgets dock"; screen = on.Bounds; main = on.Primary;
            icons = new Thumbs((int)Math.Round(IconW * 1.36 * Dpi), delegate { Dispatcher.BeginInvoke((Action)Pictures); }, 4);
            Root.ClipToBounds = false; row.IsHitTestVisible = true;
            row.HorizontalAlignment = HorizontalAlignment.Left; Root.Children.Add(row);

            start = Ui.At(Root, new Tap(Pal.Fill, 15, 0), Side, 6, StartW, 48);
            Grid win = new Grid(); win.IsHitTestVisible = false; win.Children.Add(Ui.Icon("M0,0 H9 V9 H0 Z M11,0 H20 V9 H11 Z M0,11 H9 V20 H0 Z M11,11 H20 V20 H11 Z", Pal.Accent, 0)); start.Children.Add(win);
            start.Click += delegate { if (!host.ToggleStart(this)) Key(0x5B); };
            start.MouseRightButtonUp += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; Key(0x5B, 0x58); }; // Win + X

            line.Width = 1; line.Background = Pal.Track; line.IsHitTestVisible = false; Ui.At(Root, line, 0, 14, 1, 32);
            right.HorizontalAlignment = HorizontalAlignment.Right; right.VerticalAlignment = VerticalAlignment.Top; right.Height = H; right.Margin = new Thickness(0, 0, Side, 0); Root.Children.Add(right);
            Tap tray = Ui.At(right, new Tap(Pal.Fill, 14, 0), 0, 13, 28, 34); tray.Children.Add(Ui.Icon("M0,5 L5,0 L10,5", Pal.Text, 1.9)); tray.Click += Taskbar.Peek; Hint(tray, "Khay hệ thống");
            Tap wifi = Ui.At(right, new Tap(Pal.Fill, 14, 0), 28, 13, 32, 34); net = Ui.Icon("M0,0", Pal.Text, 1.8); wifi.Children.Add(net); wifi.Click += delegate { host.ToggleQuick(this); }; Hint(wifi, "Cài đặt nhanh");
            Tap vol = Ui.At(right, new Tap(Pal.Fill, 14, 0), 60, 13, 34, 34); sound = Ui.Icon("M0,0", Pal.Text, 1.6); sound.Width = 17; sound.Height = 15; vol.Children.Add(sound); Hint(vol, "Âm lượng: cuộn để chỉnh, bấm để mở khay");
            vol.Click += delegate { host.ToggleQuick(this); };
            vol.MouseWheel += delegate(object s, MouseWheelEventArgs e) { e.Handled = true; float v; bool m; if (Volume.Read(out v, out m)) { Volume.Set(v + Math.Sign(e.Delta) * 0.02f); Speaker(); Bubble(vol, "Âm lượng " + (int)Math.Round(Math.Max(0, Math.Min(1, v + Math.Sign(e.Delta) * 0.02)) * 100)); } };
            power = Ui.Text("", 12.5, true, Pal.Text);
            Tap clock = Ui.At(right, new Tap(Pal.Fill, 14, 0), 96, 8, 66, 44); StackPanel two = new StackPanel(); two.VerticalAlignment = VerticalAlignment.Center; two.IsHitTestVisible = false; clock.Children.Add(two);
            time = new Roll(15, true, Pal.Text); time.HorizontalAlignment = HorizontalAlignment.Center; date = Ui.Text("", 11, false, Pal.Dim); date.HorizontalAlignment = HorizontalAlignment.Center; two.Children.Add(time); two.Children.Add(date);
            clock.Click += delegate { Key(0x5B, 0x41); }; Hint(clock, "Trung tâm thông báo"); // Win + A
            rightW = 162;

            // Nhãn tên bay phía trên
            bubble.CornerRadius = new CornerRadius(11); bubble.Background = new SolidColorBrush(Color.FromArgb(232, 28, 30, 36)); bubble.Height = 28; bubble.Padding = new Thickness(12, 0, 12, 1); bubble.IsHitTestVisible = false; bubble.HorizontalAlignment = HorizontalAlignment.Left; bubble.VerticalAlignment = VerticalAlignment.Top; bubble.Opacity = 0;
            bubbleText = Ui.Text("", 12.5, true, Brushes.White); bubble.Child = bubbleText; TranslateTransform bt = new TranslateTransform(0, -50); bubble.RenderTransform = bt; Root.Children.Add(bubble);
            bubbleShow = new Spring(0, 0.26, 0.85, delegate(double v) { bubble.Opacity = Math.Max(0, Math.Min(1, v)); bt.Y = -44 - 6 * v; });
            bubbleX = new Spring(0, 0.2, 1, delegate(double v) { bt.X = v; });

            width = new Spring(600, 0.34, 0.9, delegate(double v) { Widen(v); Canvas.SetLeft(row, 0); line.Margin = new Thickness(CardW - rightW - Side - 10, 14, 0, 0); });
            slide = new Spring(0, 0.4, 0.9, delegate(double v) { MoveCard(X, (int)Math.Round(HomeY + v)); });

            Root.MouseMove += delegate(object s, MouseEventArgs e) { mouse = e.GetPosition(Root).X; Hover(e.GetPosition(Root)); };
            Root.MouseLeave += delegate { mouse = -1; Arrange(0.24); Over(null); bubbleShow.To(0); };
            Root.MouseRightButtonUp += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; new GlassMenu(new List<KeyValuePair<string, Action>> { Do("Cài đặt SuperWidgets", host.OpenPanel), Do("Trình quản lý tác vụ", delegate { SuperWidgets.Launch.Run("taskmgr.exe"); }), Do("Hiện taskbar Windows một lúc", Taskbar.Hidden ? Taskbar.Peek : (Action)null) }).Popup(Forms.Cursor.Position); };

            soon.Interval = TimeSpan.FromMilliseconds(70); soon.Tick += delegate { soon.Stop(); Sync(); };
            watch.Interval = TimeSpan.FromMilliseconds(140); watch.Tick += delegate { Watch(); };
            look.Interval = TimeSpan.FromMilliseconds(30); look.Tick += delegate { Look(); };
            rest.Interval = TimeSpan.FromMilliseconds(320); rest.Tick += delegate { rest.Stop(); OpenPreview(over); };
        }

        static KeyValuePair<string, Action> Do(string s, Action a) { return new KeyValuePair<string, Action>(s, a); }
        static void Key(byte a, byte b = 0) { keybd_event(a, 0, 0, IntPtr.Zero); if (b != 0) { keybd_event(b, 0, 0, IntPtr.Zero); keybd_event(b, 0, 2, IntPtr.Zero); } keybd_event(a, 0, 2, IntPtr.Zero); }
        void Hint(Tap t, string s) { t.MouseEnter += delegate { Bubble(t, s); }; t.MouseLeave += delegate { bubbleShow.To(0); }; }
        void Bubble(FrameworkElement at, string s) { Say(s, at.TranslatePoint(new Point(at.ActualWidth / 2, 0), Root).X); }
        void Say(string s, double x)
        {
            if (host.QuickOpen) return;
            bubbleText.Text = s.Length > 60 ? s.Substring(0, 58) + "…" : s; bubble.Measure(new System.Windows.Size(600, 40));
            double to = x - bubble.DesiredSize.Width / 2;
            if (bubbleShow.Value < 0.05) bubbleX.Jump(to); else bubbleX.To(to);
            bubbleShow.To(1);
        }

        protected override int ExStyle { get { return 0x80 | 0x08000000; } }

        // ---------- Vị trí ----------

        int Gap { get { return (int)Math.Round(8 * Dpi); } }
        int Bottom { get { return Taskbar.Floor(screen); } }
        public static void Notices() { Key(0x5B, 0x41); } // Win + A
        // Góc dưới bên phải của khay cài đặt nhanh
        public System.Drawing.Point QuickAt { get { return new System.Drawing.Point(X + CardPx.Width, HomeY - (int)(12 * Dpi)); } }
        public System.Drawing.Point StartAt { get { return new System.Drawing.Point(X, HomeY - (int)(12 * Dpi)); } }
        public Rectangle Area { get { return Forms.Screen.FromRectangle(screen).WorkingArea; } }
        public bool Under(System.Drawing.Point p) { return screen.Contains(p); }
        int HomeY { get { return Bottom - Gap - (int)Math.Round(H * Dpi); } }
        bool Auto { get { return Config.On("dockhide", true); } }

        public void Begin()
        {
            X = screen.X + (int)((screen.Width - CardW * Dpi) / 2); Y = HomeY;
            Show(); MoveCard(X, Y);
            LoadPins(); Sync(); live = true;
            used = DateTime.UtcNow.AddSeconds(1.5); Place();
            if (Filled()) { shown = false; slide.Jump(Away); See(false); } // dựng lại giữa lúc xem phim, chơi game: không chớp ra
            Tick(); Appear(); watch.Start();
        }

        // Giữ chỗ ở mép dưới để cửa sổ phóng to không đè lên dock
        void Reserve(bool on)
        {
            Taskbar.ABD d = new Taskbar.ABD(); d.cb = Marshal.SizeOf(typeof(Taskbar.ABD)); d.h = Hwnd; d.msg = 0x8123;
            if (!on) { if (reserved) Taskbar.SHAppBarMessage(1, ref d); reserved = false; return; }
            if (!reserved) { if (Taskbar.SHAppBarMessage(0, ref d) == IntPtr.Zero) return; reserved = true; }
            d.edge = 3; d.L = screen.Left; d.R = screen.Right; d.B = Bottom; d.T = d.B - (int)Math.Round((H + 16) * Dpi);
            Taskbar.SHAppBarMessage(2, ref d); d.T = d.B - (int)Math.Round((H + 16) * Dpi); Taskbar.SHAppBarMessage(3, ref d);
        }

        public void Forget() { reserved = false; } // Explorer mới không biết chỗ đã giữ trước đó
        public void Place()
        {
            if (Hwnd == IntPtr.Zero || Leaving) return;
            Reserve(!Auto);
            if (shown) MoveCard(X, HomeY); else if (!slide.Moving) slide.Jump(Away);
            if (!(Auto && shown && caught)) SetBackdrop(host.WallAt(CardPx)); // đang nổi trên một cửa sổ thì giữ nền đã chụp
            if (!Auto) Slide(true);
            look.IsEnabled = Auto;
        }

        // Tính từ mép dưới thật của màn hình, vì taskbar Windows có thể vẫn đang hiện bên dưới dock
        double Away { get { return screen.Bottom - HomeY + 22 * Dpi; } }
        bool caught;
        // Cất xong thì ẩn hẳn, vì phía dưới có thể là một màn hình khác
        void See(bool on) { ((UIElement)Content).Visibility = on ? Visibility.Visible : Visibility.Hidden; }
        bool Filled() { IntPtr f = Windows0.GetForegroundWindow(); return !Shellish(f) && Windows0.Fills(f, screen, main); }
        // Cất nhãn tên trước khi mở bảng kính, để nhãn không lọt vào ảnh nền của kính
        public void Quiet(Action then)
        {
            if (bubble.Opacity <= 0) { then(); return; }
            bubbleShow.Jump(0); DispatcherTimer w = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(45) }; w.Tick += delegate { w.Stop(); then(); }; w.Start();
        }

        void Slide(bool show)
        {
            if (show == shown) return;
            shown = show; int my = ++turn;
            if (show && Auto && slide.Value > H * 0.9 * Dpi) // còn thấy dock thì ảnh chụp sẽ dính chính nó
            {
                // Dock sắp trượt lên trên một cửa sổ: lấy đúng hình đang ở dưới nó làm nền kính
                Rectangle r = Rectangle.Intersect(Rectangle.Inflate(new Rectangle(X, HomeY, CardPx.Width, CardPx.Height), 200, 80), screen);
                // Chụp và làm mờ mất vài chục mili giây nên làm ở luồng nền, xong mới trượt lên
                System.Threading.ThreadPool.QueueUserWorkItem(delegate
                {
                    Backdrop back = null; bool ok;
                    try { using (Bitmap b = Capture.Take(r, out ok)) if (ok) back = new Backdrop(b, r); }
                    catch (Exception) { } // thiếu bộ nhớ, màn hình vừa đổi…: giữ nền cũ
                    Dispatcher.BeginInvoke((Action)delegate { if (my != turn || Leaving) return; if (back != null) { SetBackdrop(back); caught = true; } Move(true); });
                });
                return;
            }
            Move(show);
        }
        int turn; // lần đổi hiện/ẩn mới nhất; ảnh chụp cho lần cũ thì bỏ

        void Move(bool show)
        {
            slide.Damping = show ? 0.82 : 1;
            if (show) See(true); slide.Done = null; slide.To(show ? 0 : Away);
            if (!show) { if (slide.Moving) slide.Done = delegate { if (!shown) See(false); }; else See(false); }
            if (!show) { Over(null); bubbleShow.To(0); }
        }

        public static bool Shellish(IntPtr h) { System.Text.StringBuilder s = new System.Text.StringBuilder(64); GetClassNameW(h, s, 64); string c = s.ToString(); return h == IntPtr.Zero || c == "Progman" || c == "WorkerW" || c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd" || c == "MultitaskingViewFrame" || c == "ForegroundStaging"; }

        void Watch()
        {
            GlassWindow.POINT p; GetCursorPos(out p);
            // Taskbar gốc là chung cho mọi màn hình nên chỉ một dock trông nó
            if (main) Taskbar.Keep(Taskbar.Peeking && p.Y > Forms.Screen.FromPoint(new System.Drawing.Point(p.X, p.Y)).Bounds.Bottom - 70 * Dpi);
            IntPtr f = Windows0.GetForegroundWindow(); bool shell = Shellish(f);
            bool full = !shell && Windows0.Fills(f, screen, main), edge = p.Y >= screen.Bottom - Brim && p.X >= screen.Left && p.X < screen.Right;
            Rectangle me = new Rectangle(X - 10, HomeY - 10, CardPx.Width + 20, screen.Bottom - HomeY + 10);
            bool busy = IsMouseOver || (preview != null && !preview.Leaving) || (shown && me.Contains(p.X, p.Y));
            if (Taskbar.Peeking) Slide(false);
            else if (!Auto) Slide(!full); // đang xem phim, chơi game toàn màn hình thì cất đi
            else
            {
                // Tự ẩn: chỉ hiện khi đang dùng, rời ra một nhịp mới trượt xuống
                filled = full;
                bool starting = host.StartOpenAt(this);
                if ((shown && (busy || edge)) || starting || (shown && GlassPopup.Any)) used = DateTime.UtcNow;
                if (starting) Slide(true); else if ((DateTime.UtcNow - used).TotalMilliseconds > 450) Slide(false);
            }
        }

        int Brim { get { return main ? 2 : 4; } } // màn hình khác tỉ lệ phóng: toạ độ chuột bị quy đổi nên có thể hụt một hai điểm
        DateTime used, edgeAt = DateTime.MaxValue; bool filled;
        // Đẩy chuột xuống mép dưới là gọi dock lên ngay; đang toàn màn hình thì phải giữ một nhịp để không bật nhầm
        void Look()
        {
            if (shown || Taskbar.Peeking) { edgeAt = DateTime.MaxValue; return; }
            GlassWindow.POINT p; GetCursorPos(out p);
            if (p.Y < screen.Bottom - Brim || p.Y >= screen.Bottom || p.X < screen.Left || p.X >= screen.Right || Forms.Control.MouseButtons != Forms.MouseButtons.None) { // đang kéo thả thì không bật
                edgeAt = DateTime.MaxValue; return; }
            if (edgeAt == DateTime.MaxValue) edgeAt = DateTime.UtcNow;
            if (filled && (DateTime.UtcNow - edgeAt).TotalMilliseconds < 400) return;
            edgeAt = DateTime.MaxValue; used = DateTime.UtcNow; Slide(true);
        }

        // ---------- App và cửa sổ ----------

        void LoadPins() { apps.AddRange(ReadPins().ConvertAll<App>(Make)); }
        // Dock ở màn hình khác vừa đổi app ghim: xếp lại theo file, giữ nguyên icon đang có
        public void Repin()
        {
            List<App> next = new List<App>();
            foreach (App p in ReadPins())
            {
                App a = apps.Find(delegate(App q) { return !q.Gone && !next.Contains(q) && q.Launch == p.Launch && q.Aumid == p.Aumid; });
                if (a == null) { a = Make(p); a.Show.Jump(0); a.Show.To(1); }
                a.Pinned = true; next.Add(a);
            }
            foreach (App a in apps) if (!next.Contains(a)) { a.Pinned = false; next.Add(a); }
            apps.Clear(); apps.AddRange(next); Sync();
        }
        static List<App> ReadPins()
        {
            List<App> r = new List<App>(); string[] l = null;
            try { if (File.Exists(pins)) l = File.ReadAllLines(pins); } catch (IOException) { } catch (UnauthorizedAccessException) { }
            if (l == null)
            {
                // Lần đầu: lấy những app đang ghim trên taskbar Windows
                List<string> f = new List<string>(); string dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), @"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
                if (Directory.Exists(dir)) foreach (string p in Directory.GetFiles(dir, "*.lnk")) { string a, x; Windows0.ReadLink(p, out a, out x); f.Add(a + "|" + x + "|" + p + "|" + Path.GetFileNameWithoutExtension(p)); }
                l = f.ToArray();
            }
            foreach (string s in l) { string[] p = s.Split('|'); if (p.Length == 4 && p[2].Length > 0) r.Add(new App { Aumid = p[0], Exe = p[1], Launch = p[2], Name = p[3], Pinned = true }); }
            return r;
        }
        public void Pin(string id, string name)
        {
            string launch = "shell:AppsFolder\\" + id;
            string aumid, exe; Windows0.ReadLink("shell:AppsFolder\\" + id, out aumid, out exe);
            if (aumid.Length > 0) id = aumid;
            App a = apps.Find(delegate(App q) { return !q.Gone && string.Equals(q.Aumid, id, StringComparison.OrdinalIgnoreCase); });
            if (a == null && exe.Length > 0 && !Web(id) && !Carrier(exe)) a = apps.Find(delegate(App q) { return !q.Gone && !Web(q.Aumid) && string.Equals(q.Exe, exe, StringComparison.OrdinalIgnoreCase); });
            if (a != null) { if (a.Pinned) { Bounce(a, 1); return; } a.Pinned = true; }
            else { a = Make(new App { Aumid = id, Exe = exe, Launch = launch, Name = name, Pinned = true }); apps.Add(a); a.Show.Jump(0); a.Show.To(1); }
            SavePins(); Sync();
        }
        void SavePins()
        {
            List<string> l = new List<string>(); foreach (App a in apps) if (a.Pinned) l.Add(a.Aumid + "|" + a.Exe + "|" + a.Launch + "|" + a.Name.Replace('|', ' '));
            try { Directory.CreateDirectory(Config.Dir); File.WriteAllLines(pins, l.ToArray()); host.PinsChanged(this); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }

        static bool Web(string aumid) { return aumid.IndexOf("_crx_", StringComparison.OrdinalIgnoreCase) >= 0; }
        // Chương trình chạy hộ app khác: trùng file chạy không có nghĩa là cùng một app
        static bool Carrier(string exe) { return Array.IndexOf(new[] { "chrome_proxy.exe", "msedge_proxy.exe", "brave_proxy.exe", "cmd.exe", "powershell.exe", "mmc.exe", "javaw.exe", "java.exe", "wscript.exe", "rundll32.exe", "explorer.exe", "control.exe" }, Path.GetFileName(exe).ToLowerInvariant()) >= 0; }
        static bool Same(App a, Win w)
        {
            if (w.Aumid.Length == 0 && w.Exe.Length == 0) return a.Lone == w.H; // app của tài khoản khác: không đọc được gì, nhận theo cửa sổ
            // Mỗi hồ sơ Chrome/Edge/Brave có mã riêng nhưng vẫn là một trình duyệt; app web cài từ trình duyệt thì đứng riêng
            string exe = Path.GetFileName(w.Exe).ToLowerInvariant();
            if ((exe == "chrome.exe" || exe == "msedge.exe" || exe == "brave.exe") && !Web(w.Aumid) && !Web(a.Aumid)) return string.Equals(a.Exe, w.Exe, StringComparison.OrdinalIgnoreCase);
            // Zalo, Discord…: lối tắt trỏ tới bản khởi động, còn cửa sổ thuộc bản cùng tên trong thư mục con theo phiên bản
            if (a.Exe.Length > 0 && exe.Length > 0 && !Web(w.Aumid) && !Web(a.Aumid) && string.Equals(Path.GetFileName(a.Exe), exe, StringComparison.OrdinalIgnoreCase) && w.Exe.StartsWith(Path.GetDirectoryName(a.Exe) + "\\", StringComparison.OrdinalIgnoreCase)) return true;
            if (a.Aumid.Length > 0 && w.Aumid.Length > 0) return string.Equals(a.Aumid, w.Aumid, StringComparison.OrdinalIgnoreCase);
            return a.Exe.Length > 0 && string.Equals(a.Exe, w.Exe, StringComparison.OrdinalIgnoreCase);
        }

        public void Poke() { if (!soon.IsEnabled) soon.Start(); }
        public void Flash(IntPtr h) { App a = apps.Find(delegate(App q) { return q.Wins.Exists(delegate(Win w) { return w.H == h; }); }); if (a != null && h != Windows0.GetForegroundWindow()) Bounce(a, 3); }
        void Bounce(App a, int times) { a.Jump.Velocity = -260; a.Jump.Done = times > 1 ? delegate { Bounce(a, times - 1); } : (Action)null; a.Jump.To(0); }

        void Sync()
        {
            if (Leaving) return;
            IntPtr f = Windows0.GetForegroundWindow(); if (!Shellish(f)) front = f; else if (f != IntPtr.Zero) front = IntPtr.Zero;
            foreach (App a in apps) a.Wins.Clear();
            List<Win> all = Windows0.List(); all.Sort(delegate(Win a, Win b) { return a.H.ToInt64().CompareTo(b.H.ToInt64()); });
            foreach (Win w in all)
            {
                App a = apps.Find(delegate(App q) { return !q.Gone && Same(q, w); });
                if (a == null)
                {
                    a = Make(new App { Lone = w.H, Aumid = w.Aumid, Exe = w.Exe, Name = NameOf(w), Launch = Web(w.Aumid) || w.Exe.EndsWith("ApplicationFrameHost.exe", StringComparison.OrdinalIgnoreCase) || w.Exe.Length == 0 ? "shell:AppsFolder\\" + w.Aumid : w.Exe });
                    apps.Add(a); a.Show.Jump(0); a.Show.To(1);
                }
                a.Wins.Add(w);
            }
            foreach (App a in apps.ToArray())
                if (a.Wins.Count == 0 && !a.Pinned && !a.Gone) { App x = a; x.Gone = true; x.Show.Done = delegate { row.Children.Remove(x.Box); apps.Remove(x); }; x.Show.To(0); }
            foreach (App a in apps)
            {
                bool on = a.Wins.Exists(delegate(Win w) { return w.H == front; });
                a.DotW.To(a.Wins.Count == 0 ? 0 : on ? 18 : a.Wins.Count > 1 ? 9 : 5);
                a.Dot.Background = on ? Pal.Accent : Pal.Dim;
            }
            Pictures(); Arrange(0.34);
            if (preview != null && !preview.Leaving) preview.Update();
        }

        static string NameOf(Win w)
        {
            try { if (w.Exe.Length > 0 && !w.Exe.EndsWith("ApplicationFrameHost.exe", StringComparison.OrdinalIgnoreCase)) { string s = FileVersionInfo.GetVersionInfo(w.Exe).FileDescription; if (!string.IsNullOrEmpty(s)) return s; return Path.GetFileNameWithoutExtension(w.Exe); } }
            catch (IOException) { }
            return w.Title;
        }

        App Make(App a)
        {
            Grid g = a.Box = new Grid(); g.Width = Cell; g.Height = H; g.Background = Brushes.Transparent; g.Cursor = Cursors.Hand;
            a.Pic = new Image(); a.Pic.Width = a.Pic.Height = IconW; a.Pic.IsHitTestVisible = false; a.Pic.Margin = new Thickness(0, 0, 0, 4); a.Pic.VerticalAlignment = VerticalAlignment.Center; RenderOptions.SetBitmapScalingMode(a.Pic, BitmapScalingMode.HighQuality);
            a.Zoom = new ScaleTransform(1, 1); a.At = new TranslateTransform(); TransformGroup t = new TransformGroup(); t.Children.Add(a.Zoom); t.Children.Add(a.At); a.Pic.RenderTransform = t; a.Pic.RenderTransformOrigin = new Point(0.5, 1);
            a.Dot = new Border(); a.Dot.Height = 4; a.Dot.CornerRadius = new CornerRadius(2); a.Dot.VerticalAlignment = VerticalAlignment.Bottom; a.Dot.Margin = new Thickness(0, 0, 0, 5); a.Dot.Width = 0; a.Dot.IsHitTestVisible = false; a.Dot.Background = Pal.Dim;
            g.Children.Add(a.Pic); g.Children.Add(a.Dot); row.Children.Add(g);
            a.X = new Spring(-1, 0.34, 0.9, delegate(double v) { Canvas.SetLeft(g, v); });
            a.Size = new Spring(1, 0.14, 1, delegate(double v) { double k = v * (0.4 + 0.6 * a.Show.Value) * (a.Down ? 0.88 : 1); a.Zoom.ScaleX = a.Zoom.ScaleY = k; });
            a.Show = new Spring(1, 0.36, 0.72, delegate(double v) { g.Opacity = Math.Max(0, Math.Min(1, v)); a.Size.Changed(a.Size.Value); });
            a.DotW = new Spring(0, 0.3, 0.75, delegate(double v) { a.Dot.Width = Math.Max(0, v); });
            a.Jump = new Spring(0, 0.42, 0.45, delegate(double v) { a.At.Y = Math.Min(0, v); });
            g.MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; a.Down = true; a.Size.Changed(a.Size.Value); g.CaptureMouse(); };
            g.MouseLeftButtonUp += delegate(object s, MouseButtonEventArgs e)
            {
                if (!a.Down) return;
                e.Handled = true; a.Down = false; g.ReleaseMouseCapture(); a.Size.Changed(a.Size.Value);
                Point p = e.GetPosition(g); if (p.X >= 0 && p.X <= Cell && p.Y > -30 && p.Y <= H) Click(a, Keyboard.Modifiers == ModifierKeys.Shift);
            };
            g.LostMouseCapture += delegate { a.Down = false; a.Size.Changed(a.Size.Value); };
            g.MouseDown += delegate(object s, MouseButtonEventArgs e) { if (e.ChangedButton == MouseButton.Middle) { e.Handled = true; Start(a); } };
            g.MouseRightButtonUp += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; ItemMenu(a); };
            return a;
        }

        void Pictures()
        {
            foreach (App a in apps)
            {
                BitmapSource b = null;
                if (a.Pinned && a.Launch.Length > 0) b = icons.Get(a.Launch, 0);
                else { if (a.Aumid.Length > 0) b = icons.Get("shell:AppsFolder\\" + a.Aumid, 0); if (b == null && a.Exe.Length > 0) b = icons.Get(a.Exe, 0); }
                if (b != null && a.Pic.Source != b) { bool first = a.Pic.Source == null; a.Pic.Source = b; if (first) { a.Pic.Opacity = 0; Ui.Fade(a.Pic, 1, 0.2); } }
            }
        }

        // Xếp chỗ: icon gần con trỏ to lên và đẩy nhẹ các icon hai bên
        void Arrange(double response)
        {
            int n = 0; foreach (App a in apps) if (!a.Gone) n++;
            double x0 = Side + StartW + 4, x = x0, total = 0; int i = 0; double[] extra = new double[apps.Count];
            for (int k = 0; k < apps.Count; k++)
            {
                if (apps[k].Gone) continue;
                double c = x0 + i++ * Cell + Cell / 2, w = mouse < 0 ? 0 : Math.Exp(-Math.Pow((mouse - c) / 62, 2));
                apps[k].Size.Response = mouse < 0 ? 0.26 : 0.13; apps[k].Size.To(1 + 0.34 * w);
                extra[k] = 9 * w; total += extra[k];
            }
            double run = -total / 2;
            for (int k = 0; k < apps.Count; k++)
            {
                App a = apps[k]; if (a.Gone) continue;
                a.Home = x; double to = x + run + extra[k] / 2; run += extra[k]; x += Cell;
                if (a.X.Value < 0) a.X.Jump(to); else { a.X.Response = mouse < 0 ? response : 0.16; a.X.To(to); }
            }
            double full = x0 + n * Cell + 14 + rightW + Side + 6;
            if (Math.Abs(width.Target - full) > 0.5) { if (!live) width.Jump(full); else width.To(full); }
        }

        void Hover(Point p)
        {
            Arrange(0.3);
            App a = apps.Find(delegate(App q) { return !q.Gone && p.X >= q.Home && p.X < q.Home + Cell; });
            Over(p.Y < -20 ? null : a);
        }
        void Over(App a)
        {
            if (a == over) return;
            over = a; rest.Stop();
            if (a == null) { if (mouse >= 0) bubbleShow.To(0); return; }
            if (a.Wins.Count > 0) { if (preview != null && !preview.Leaving) OpenPreview(a); else rest.Start(); }
            else if (preview != null) preview.Dismiss();
            Say(a.Name, a.Home + Cell / 2);
        }
        void OpenPreview(App a)
        {
            if (a == null || a.Wins.Count == 0 || Leaving || !shown) return;
            if (preview != null) preview.Dismiss();
            if (bubble.Opacity > 0) // cất nhãn tên trước, để nó không lọt vào ảnh nền của kính
            {
                bubbleShow.Jump(0);
                DispatcherTimer w = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(45) };
                w.Tick += delegate { w.Stop(); if (over == a) OpenPreview(a); }; w.Start();
                return;
            }
            preview = new Preview(a.Name, a.Wins, icons, a.Pic.Source, new System.Drawing.Point(X + (int)((a.Home + Cell / 2) * Dpi), HomeY - (int)(14 * Dpi)), screen, delegate { return IsMouseOver && over != null; });
        }

        void Click(App a, bool fresh)
        {
            rest.Stop();
            if (fresh || a.Wins.Count == 0) { Start(a); return; }
            if (a.Wins.Count > 1) { OpenPreview(a); return; }
            if (preview != null) preview.Dismiss();
            Win w = a.Wins[0];
            if (w.H == front && !Windows0.IsIconic(w.H)) Windows0.Minimize(w.H); else Windows0.Activate(w.H);
            Poke();
        }

        void Start(App a) { Bounce(a, 2); SuperWidgets.Launch.Run(a.Launch); }
        void ItemMenu(App a)
        {
            if (preview != null) preview.Dismiss(); rest.Stop(); bubbleShow.To(0);
            List<KeyValuePair<string, Action>> l = new List<KeyValuePair<string, Action>>();
            l.Add(Do(a.Wins.Count > 0 ? "Mở cửa sổ mới" : "Mở", delegate { Start(a); }));
            l.Add(Do(a.Pinned ? "Bỏ ghim khỏi dock" : "Ghim vào dock", delegate { a.Pinned = !a.Pinned; SavePins(); Sync(); }));
            int i = apps.IndexOf(a);
            if (a.Pinned) { l.Add(Do("Chuyển sang trái", i > 0 ? delegate { Swap(i, i - 1); } : (Action)null)); l.Add(Do("Chuyển sang phải", i < apps.Count - 1 ? delegate { Swap(i, i + 1); } : (Action)null)); }
            if (a.Wins.Count > 0) { List<Win> w = new List<Win>(a.Wins); l.Add(Do(w.Count > 1 ? "Đóng " + w.Count + " cửa sổ" : "Đóng cửa sổ", delegate { foreach (Win x in w) Windows0.Close(x.H); })); }
            GlassMenu m = new GlassMenu(l); m.Popup(new System.Drawing.Point(X + (int)((a.Home + Cell / 2 - 114) * Dpi), HomeY - (int)(14 * Dpi) - m.CardPx.Height));
        }
        void Swap(int i, int j) { if (i >= apps.Count || j >= apps.Count) return; App a = apps[i]; apps[i] = apps[j]; apps[j] = a; SavePins(); Arrange(0.34); }

        // ---------- Mỗi giây ----------

        int beat, netKind = -1, volKind = -1; volatile int netNow = 2;
        public void Tick()
        {
            DateTime n = DateTime.Now; time.Set(n.ToString("HH:mm")); date.Text = n.ToString("dd/MM");
            if (beat++ % 5 == 0) ThreadPool.QueueUserWorkItem(delegate { netNow = Network(); });
            if (netNow != netKind)
            {
                netKind = netNow;
                net.Data = Geometry.Parse(netKind == 0 ? "M0,0 L14,12 M14,0 L0,12" : netKind == 1 ? "M0,4.5 A11,11 0 0 1 16,4.5 M3,8 A7,7 0 0 1 13,8 M6,11.3 A3,3 0 0 1 10,11.3 M8,14 V14.1" : "M0,0 H16 V10 H0 Z M8,10 V14 M4,14 H12");
            }
            Speaker(); Poke();
        }
        // 0 mất mạng, 1 Wi-Fi, 2 dây
        public static int Network()
        {
            try { foreach (NetworkInterface i in NetworkInterface.GetAllNetworkInterfaces()) if (i.OperationalStatus == OperationalStatus.Up && i.NetworkInterfaceType != NetworkInterfaceType.Loopback && i.GetIPProperties().GatewayAddresses.Count > 0) return i.NetworkInterfaceType == NetworkInterfaceType.Wireless80211 ? 1 : 2; }
            catch (NetworkInformationException) { }
            return 0;
        }
        void Speaker()
        {
            float v; bool m; int k = !Volume.Read(out v, out m) || m ? 0 : v > 0.5 ? 2 : 1;
            if (k == volKind) return;
            volKind = k; const string box = "M0,5.5 H3 L7,2 V14 L3,10.5 H0 Z ";
            sound.Data = Geometry.Parse(box + (k == 0 ? "M11,5.5 L16,10.5 M16,5.5 L11,10.5" : k == 1 ? "M10.5,5 A4.2,4.2 0 0 1 10.5,11" : "M10.5,5 A4.2,4.2 0 0 1 10.5,11 M13,2.5 A7.4,7.4 0 0 1 13,13.5"));
        }

        public void End() { watch.Stop(); look.Stop(); soon.Stop(); rest.Stop(); icons.Stop(); if (preview != null) preview.Dismiss(); Reserve(false); Leave(null); }
    }

    // Ảnh xem trước các cửa sổ của một app, hiện phía trên icon.
    class Preview : GlassWindow
    {
        const double TW = 196, TH = 122, Head = 30;
        readonly List<Win> wins; readonly Func<bool> held; readonly DispatcherTimer t = new DispatcherTimer(); DateTime away = DateTime.MaxValue;
        readonly Dictionary<IntPtr, Tap> cards = new Dictionary<IntPtr, Tap>();
        const double RowH = TH + Head + 12;
        static int Fits(Rectangle s) { return Math.Max(1, (int)((s.Width / Dpi - 60) / (TW + 8))); }
        static int Across(List<Win> w, Rectangle s) { return Math.Min(w.Count, Fits(s)); }
        static int Down(List<Win> w, Rectangle s) { return Math.Min((w.Count + Fits(s) - 1) / Fits(s), Math.Max(1, (int)((s.Height / Dpi - 160) / RowH))); }

        public Preview(string name, List<Win> list, Thumbs icons, ImageSource icon, System.Drawing.Point at, Rectangle s, Func<bool> held) : base(16 + Across(list, s) * (TW + 8), Down(list, s) * RowH + 14, 26, 1)
        {
            wins = new List<Win>(list); this.held = held; Topmost = true; Title = "SuperWidgets preview"; int Fit = Fits(s);
            for (int i = 0; i < Math.Min(wins.Count, Fit * Down(wins, s)); i++)
            {
                Win w = wins[i]; Tap c = Ui.At(Root, new Tap(Pal.Fill, 18, 0), 12 + i % Fit * (TW + 8), 9 + i / Fit * RowH, TW, TH + Head + 8); cards[w.H] = c;
                TextBlock l = Ui.At(c, Ui.Text(w.Title, 12.5, true, Pal.Text), 12, 3, TW - 46, Head);
                Border pic = Ui.At(c, new Border(), 6, Head + 2, TW - 12, TH); pic.CornerRadius = new CornerRadius(12); pic.IsHitTestVisible = false; pic.Background = Pal.Fill;
                Image small = new Image { Source = icon, Width = 44, Height = 44 }; pic.Child = small;
                Tap x = Ui.At(c, new Tap(Pal.Track, 11, 0), TW - 32, 6, 24, 24); x.Children.Add(Ui.Icon("M0,0 L8,8 M8,0 L0,8", Pal.Text, 1.7)); x.Click += delegate { Windows0.Close(w.H); };
                c.Click += delegate { Windows0.Activate(w.H); Dismiss(); };
                ThreadPool.QueueUserWorkItem(delegate
                {
                    BitmapSource b = null;
                    try { b = Windows0.Shot(w.H, (int)((TW - 12) * Dpi * 1.5), (int)(TH * Dpi * 1.5)); } catch (Exception) { } // thiếu bộ nhớ, cửa sổ vừa đóng…: giữ icon
                    if (b == null) return;
                    Dispatcher.BeginInvoke((Action)delegate { if (Leaving) return; ImageBrush i2 = new ImageBrush(b); i2.Stretch = Stretch.Uniform; pic.Child = null; pic.Background = i2; pic.Opacity = 0; Ui.Fade(pic, 1, 0.18); });
                });
            }
            System.Drawing.Size z = CardPx.Size;
            X = Math.Max(s.Left + 10, Math.Min(s.Right - 10 - z.Width, at.X - z.Width / 2)); Y = at.Y - z.Height;
            Rectangle r = Rectangle.Intersect(Rectangle.Inflate(CardPx, 60, 60), s);
            bool ok; using (Bitmap b = Capture.Take(r, out ok)) SetBackdrop(new Backdrop(b, r));
            Show(); MoveCard(X, Y); Appear();
            t.Interval = TimeSpan.FromMilliseconds(80); t.Tick += delegate { Check(); }; t.Start();
        }

        // Rời chuột khỏi cả icon lẫn ảnh xem trước một nhịp thì đóng
        void Check()
        {
            POINT p; GetCursorPos(out p); Rectangle c = CardPx; c.Height += (int)(18 * Dpi);
            if (c.Contains(p.X, p.Y) || held()) away = DateTime.MaxValue; else if (away == DateTime.MaxValue) away = DateTime.UtcNow; else if ((DateTime.UtcNow - away).TotalMilliseconds > 260) Dismiss();
        }
        public void Update()
        {
            int left = 0; foreach (KeyValuePair<IntPtr, Tap> k in cards) if (!Windows0.IsWindow(k.Key)) { k.Value.IsHitTestVisible = false; Ui.Fade(k.Value, 0.25, 0.2); } else left++;
            if (left == 0) Dismiss();
        }
        public void Dismiss() { t.Stop(); if (!Leaving) Leave(null); }
    }
}

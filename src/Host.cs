using System;
using System.Collections.Generic;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Interop;
using System.Windows.Threading;
using Microsoft.Win32;
using Forms = System.Windows.Forms;

namespace SuperWidgets
{
    // Quản lý khay hệ thống, bố cục và vòng đời của mọi widget.
    class Host
    {
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern int RegisterWindowMessageW(string s);
        [DllImport("user32")] static extern bool ShowWindow(IntPtr h, int c);
        [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
        delegate void WinEvent(IntPtr hook, uint ev, IntPtr h, int obj, int child, uint thread, uint time);
        [DllImport("user32")] static extern IntPtr SetWinEventHook(uint a, uint b, IntPtr mod, WinEvent cb, uint pid, uint tid, uint flags);
        [DllImport("user32")] static extern bool UnhookWinEvent(IntPtr h);

        const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        public static readonly string[,] All = { { "clock", "Đồng hồ và lịch" }, { "music", "Nhạc" }, { "system", "Hệ thống" }, { "big", "Đồng hồ lớn" }, { "files", "File trên desktop" } };

        static readonly Size[] Sizes = { new Size(300, 372), new Size(300, 164), new Size(300, 300), new Size(540, 206), new Size(560, 446) };

        public readonly List<Widget> Widgets = new List<Widget>();
        public bool Ending;
        readonly Forms.NotifyIcon tray = new Forms.NotifyIcon();
        readonly DispatcherTimer second = new DispatcherTimer(), settle = new DispatcherTimer(), front = new DispatcherTimer();
        readonly int taskbarCreated = RegisterWindowMessageW("TaskbarCreated");
        readonly Dictionary<Rectangle, Backdrop> walls = new Dictionary<Rectangle, Backdrop>();
        [DllImport("user32")] static extern bool RegisterShellHookWindow(IntPtr h);
        readonly int shellHook = RegisterWindowMessageW("SHELLHOOK");
        readonly List<Dock> docks = new List<Dock>(); string docksFor = ""; // mỗi màn hình một dock, màn hình chính đứng đầu
        HwndSource ear; WinEvent onFront; IntPtr hook;
        string wall = ""; int beat, rebuild, chase;
        public bool IconsHidden; bool usable = GlassFx.Usable;
        SettingsPanel panel;

        public bool DockOn { get { return Config.On("on.dock", true); } }
        public void RebuildDock()
        {
            foreach (Dock d in docks) d.End();
            docks.Clear(); docksFor = Screens(); quickAt = startAt = null;
            if (DockOn)
            {
                List<Forms.Screen> all = new List<Forms.Screen>(Forms.Screen.AllScreens); all.Sort(delegate(Forms.Screen a, Forms.Screen b) { return b.Primary.CompareTo(a.Primary); });
                foreach (Forms.Screen s in all) docks.Add(new Dock(this, s));
                foreach (Dock d in docks) d.Begin();
            }
            HideTaskbar();
        }
        static string Screens() { string r = ""; foreach (Forms.Screen s in Forms.Screen.AllScreens) r += s.DeviceName + s.Bounds + s.Primary + ";"; return r; }
        // Cắm, rút hoặc đổi độ phân giải màn hình thì dựng lại dock cho đúng
        public void PlaceDock() { if (DockOn && docksFor != Screens()) { RebuildDock(); return; } foreach (Dock d in docks) d.Place(); }
        public void PinsChanged(Dock by) { foreach (Dock d in docks) if (d != by) d.Repin(); }
        Dock DockUnderMouse() { Point p = Forms.Cursor.Position; return docks.Find(delegate(Dock d) { return d.Under(p); }) ?? (docks.Count > 0 ? docks[0] : null); }
        // Chỉ ẩn taskbar gốc khi đã có dock thay thế
        public void HideTaskbar() { if (DockOn && Config.On("hidebar", true)) Taskbar.Hide(); else Taskbar.Show(); PlaceDock(); }
        public void PinToDock(string id, string name) { if (docks.Count > 0) docks[0].Pin(id, name); }

        // ---------- Menu Start ----------

        public readonly Player Player = new Player();
        Island island;
        public void RebuildIsland()
        {
            if (island != null) { island.End(); island = null; }
            if (Config.On("on.island", true)) { island = new Island(this); island.Begin(); }
        }
        // Con trỏ đang ở trên widget hoặc dock của app (người dùng đang tự chỉnh ở đó nên không cần báo thêm)
        public bool PointerInside { get { if (docks.Exists(delegate(Dock d) { return d.IsMouseOver; }) || (quick != null && !quick.Leaving)) return true; foreach (Widget w in Widgets) if (w.IsMouseOver) return true; return false; } }

        QuickPanel quick; Dock quickAt;
        public bool QuickOpen { get { return quick != null && !quick.Leaving; } }
        public void ToggleQuick(Dock at)
        {
            if (quick != null && !quick.Leaving) { quick.Dismiss(); return; }
            if ((DateTime.UtcNow - GlassPopup.LostAt).TotalMilliseconds < 400) return;
            quickAt = at; at.Quiet(OpenQuick);
        }
        void OpenQuick()
        {
            if (QuickOpen || quickAt == null) return;
            Rectangle a = quickAt.Area; Point at = quickAt.QuickAt; quick = new QuickPanel(this); Rectangle c = quick.CardPx;
            quick.OpenAt(Math.Max(a.Left + 8, Math.Min(a.Right - 8, at.X) - c.Width), at.Y - c.Height);
        }

        StartMenu start; Dock startAt;
        public bool StartOpen { get { return start != null && !start.Leaving; } }
        public bool StartOpenAt(Dock d) { return StartOpen && startAt == d; }
        public void UseStart() { if (Config.On("start", true)) WinKey.On(ear.Handle); else WinKey.Off(ear.Handle); }
        // Trả false nếu người dùng muốn dùng Start gốc. Bấm phím Windows thì mở ở màn hình đang có con trỏ.
        public bool ToggleStart(Dock from = null)
        {
            if (!Config.On("start", true)) return false;
            if (start != null && !start.Leaving) { start.Dismiss(); return true; }
            startAt = from ?? DockUnderMouse();
            Rectangle a = startAt != null ? startAt.Area : Forms.Screen.PrimaryScreen.WorkingArea; double d = GlassWindow.Dpi;
            Point at = startAt != null ? startAt.StartAt : new Point(a.X + (int)(16 * d), a.Bottom - (int)(12 * d));
            start = new StartMenu(this, StartMenu.Tall((at.Y - a.Top) / d - 16)); Rectangle c = start.CardPx;
            start.OpenAt(Math.Max(a.Left + 8, Math.Min(a.Right - 8 - c.Width, at.X)), at.Y - c.Height);
            return true;
        }

        public void UseFind() { if (Config.On("find", true)) FindFiles.On(); else FindFiles.Off(); }

        // ---------- Alt + Tab ----------

        Switcher tabs; Thumbs tabIcons;
        public void UseTabs()
        {
            if (!Config.On("alttab", true)) { TabKey.Off(); if (tabs != null) { tabs.End(); tabs = null; } return; }
            if (tabIcons == null) tabIcons = new Thumbs((int)Math.Round(44 * GlassWindow.Dpi), delegate { ear.Dispatcher.BeginInvoke((Action)delegate { if (tabs != null) tabs.Pictures(); }); }, 4);
            if (tabs == null) { Switcher t = tabs = new Switcher(tabIcons); ear.Dispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle, (Action)t.Warm); }
            TabKey.On(ear.Handle);
        }
        void OnTabs(bool hot)
        {
            if (tabs == null) return;
            tabs.Sync(); if (tabs.Busy) return;
            TabRun r = TabKey.Next(hot); if (r != null) tabs.Begin(r);
        }

        public double Zoom { get { return Config.Int("scale", 100) / 100.0; } }
        double Px { get { return Zoom * GlassWindow.Dpi; } }

        public void Begin()
        {
            using (Graphics g = Graphics.FromHwnd(IntPtr.Zero)) GlassWindow.Dpi = g.DpiX / 96.0;
            // Cửa sổ ẩn để nghe Explorer khởi động lại và lúc tắt máy
            ear = new HwndSource(new HwndSourceParameters("SuperWidgets") { WindowStyle = unchecked((int)0x80000000), Width = 0, Height = 0 });
            ear.AddHook(Hear);
            tray.Icon = MakeIcon(); tray.Text = "SuperWidgets"; tray.Visible = true;
            tray.MouseUp += delegate { OpenPanel(); };
            wall = Wallpaper.Stamp();
            RegisterShellHookWindow(ear.Handle);
            Player.Start(); Focus0.Ended += Rang;
            RebuildDock(); RebuildIsland();
            UseStart(); UseTabs(); AppList.Refresh();
            UseFind();
            Build();
            if (Config.On("hideicons", false)) ShowIcons(false);
            SystemEvents.DisplaySettingsChanged += delegate { Later(); };
            SystemEvents.UserPreferenceChanged += delegate { Later(); };
            settle.Interval = TimeSpan.FromMilliseconds(700); settle.Tick += delegate { settle.Stop(); Refresh(); };
            second.Interval = TimeSpan.FromSeconds(1); second.Tick += delegate { OnSecond(); }; second.Start();
            front.Interval = TimeSpan.FromMilliseconds(60); front.Tick += delegate { if (--chase <= 0) front.Stop(); foreach (Widget w in Widgets) w.Sink(); };
            onFront = delegate(IntPtr k, uint ev, IntPtr h, int obj, int child, uint thread, uint time) { chase = 6; front.Start(); Recent.Seen(h); }; // Explorer đổi lớp trong vài trăm ms sau khi bấm Win+D
            hook = SetWinEventHook(3, 3, IntPtr.Zero, onFront, 0, 0, 2);
        }

        void Later() { if (!Ending) ear.Dispatcher.BeginInvoke((Action)delegate { settle.Stop(); settle.Start(); }); }

        public Backdrop WallAt(Rectangle card)
        {
            Rectangle s = Forms.Screen.FromRectangle(card).Bounds;
            Backdrop b;
            if (!walls.TryGetValue(s, out b)) { walls[s] = b = new Backdrop(Wallpaper.For(s), s); Wallpaper.Reset(); }
            return b;
        }

        // Hình nền, giao diện hoặc màn hình vừa đổi
        void Refresh()
        {
            string now = Wallpaper.Stamp();
            if (now != wall) { walls.Clear(); Wallpaper.Reset(); wall = now; }
            if (GlassFx.Usable != usable) { usable = GlassFx.Usable; Build(); RebuildDock(); RebuildIsland(); if (tabs != null) { tabs.End(); tabs = null; } UseTabs(); return; }
            PlaceDock();
            if (island != null) island.Place();
            foreach (Widget w in Widgets) { Point p = Spot(w); if (p.X != w.X || p.Y != w.Y) w.Glide(p); w.SetBackdrop(WallAt(w.CardPx)); }
        }

        void OnSecond()
        {
            if (rebuild > 0 && (Desktop.IconList() != IntPtr.Zero || --rebuild == 0)) { rebuild = 0; if (docks.Count > 0) { foreach (Dock d in docks) d.Forget(); RebuildDock(); } Build(); if (Config.On("hideicons", false)) ShowIcons(false); }
            Focus0.Tick(); FindFiles.Tick();
            foreach (Dock d in docks) d.Tick();
            if (island != null) island.Tick();
            foreach (Widget w in Widgets.ToArray()) {
                w.Sink();
                Spring.Instant = !Desktop.Seen(w.CardPx);
                try { w.Tick(); } finally { Spring.Instant = false; }
                w.SetBackdrop(WallAt(w.CardPx));
            }
            if (++beat % 5 == 0) CheckWall();
        }

        // Hỏi hình nền có lúc phải chờ Explorer hoặc ổ đĩa, nên không làm ở luồng giao diện
        int checking;
        void CheckWall()
        {
            if (System.Threading.Interlocked.Exchange(ref checking, 1) == 1) return;
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                string now = null;
                try { now = Wallpaper.Stamp(); } catch (System.IO.IOException) { } catch (UnauthorizedAccessException) { } catch (System.Security.SecurityException) { }
                finally { System.Threading.Interlocked.Exchange(ref checking, 0); }
                if (now != null) ear.Dispatcher.BeginInvoke((Action)delegate { if (!Ending && now != wall) Refresh(); });
            });
        }

        Widget Create(string id)
        {
            switch (id)
            {
                case "clock": return new ClockCard(this);
                case "music": return new MusicCard(this);
                case "system": return new SystemCard(this);
                case "big": return new BigClock(this);
                default: return new FilesCard(this);
            }
        }

        public void Build()
        {
            foreach (Widget w in Widgets) { w.Stop(); w.Leave(null); }
            Widgets.Clear();
            int n = 0;
            for (int i = 0; i < All.GetLength(0); i++)
            {
                if (!Config.On("on." + All[i, 0], true)) continue;
                Widget w = Add(All[i, 0]);
                // Hiện lần lượt, cách nhau một nhịp ngắn
                DispatcherTimer t = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(60 + 70 * n++) };
                t.Tick += delegate { t.Stop(); w.Appear(); };
                t.Start();
            }
        }

        Widget Add(string id)
        {
            Widget w = Create(id);
            w.ToneMode = Config.Get("tone", "auto");
            Point p = Spot(w);
            w.X = p.X; w.Y = p.Y;
            Widgets.Add(w);
            w.Show();
            w.MoveCard(p.X, p.Y); w.SetBackdrop(WallAt(w.CardPx)); w.Attach(); w.Start();
            return w;
        }

        public bool IsOn(string id) { return Widgets.Exists(delegate(Widget w) { return w.Id == id; }); }
        public void Toggle(string id, bool on)
        {
            Config.Set("on." + id, on);
            Widget w = Widgets.Find(delegate(Widget q) { return q.Id == id; });
            if (on && w == null) Add(id).Appear();
            else if (!on && w != null) { Widgets.Remove(w); w.Leave(null); }
        }
        public void SetTone(string t) { Config.Set("tone", t); foreach (Widget w in Widgets) { w.ToneMode = t; w.Retone(); } }
        // Đổi cỡ thì khoảng cách giữa các widget cũng giãn theo, tính từ mép màn hình gần nhất
        public void SetScale(int s)
        {
            double k = s / 100.0 / Zoom;
            foreach (Widget w in Widgets)
            {
                Rectangle c = w.CardPx, a = Forms.Screen.FromRectangle(c).WorkingArea; int cw = (int)(c.Width * k), ch = (int)(c.Height * k);
                int x = c.X + c.Width / 2 > a.X + a.Width / 2 ? a.Right - (int)((a.Right - c.Right) * k) - cw : a.X + (int)((c.X - a.X) * k);
                int y = c.Y + c.Height / 2 > a.Y + a.Height * 2 / 3 ? a.Bottom - (int)((a.Bottom - c.Bottom) * k) - ch : a.Y + (int)((c.Y - a.Y) * k);
                Config.Set("pos." + w.Id, x + "," + y);
            }
            Config.Set("scale", s.ToString()); Build();
        }
        public void ResetLayout()
        {
            for (int i = 0; i < All.GetLength(0); i++) Config.Set("pos." + All[i, 0], null);
            List<Widget> all = new List<Widget>(Widgets); List<Rectangle> busy = new List<Rectangle>();
            for (int i = 0; i < All.GetLength(0); i++)
            {
                Widget w = all.Find(delegate(Widget q) { return q.Id == All[i, 0]; });
                if (w == null) continue;
                Point p = Free(w.CardPx.Size, busy);
                busy.Add(new Rectangle(p, w.CardPx.Size)); w.Glide(p);
            }
        }

        // ---------- Vị trí ----------

        Point Spot(Widget w)
        {
            string[] p = Config.Get("pos." + w.Id, "").Split(',');
            int x, y; Size s = w.CardPx.Size; Point c;
            if (p.Length == 2 && int.TryParse(p[0], out x) && int.TryParse(p[1], out y)) c = new Point(x, y);
            else
            {
                List<Rectangle> busy = new List<Rectangle>();
                foreach (Widget o in Widgets) if (o != w) busy.Add(o.CardPx);
                // Chừa chỗ cho những widget đã có vị trí riêng nhưng chưa được dựng
                for (int i = 0; i < All.GetLength(0); i++)
                {
                    string id = All[i, 0]; string[] q = Config.Get("pos." + id, "").Split(',');
                    if (id != w.Id && !IsOn(id) && Config.On("on." + id, true) && q.Length == 2 && int.TryParse(q[0], out x) && int.TryParse(q[1], out y)) busy.Add(new Rectangle(x, y, (int)(Sizes[i].Width * Px), (int)(Sizes[i].Height * Px)));
                }
                if (Widgets.Contains(w)) return Keep(new Point(w.X, w.Y), s);
                c = Free(s, busy);
                Config.Set("pos." + w.Id, c.X + "," + c.Y); // giữ nguyên chỗ này cho những lần sau
            }
            return Keep(c, s);
        }

        // Màn hình cũ đã rút hoặc kéo quá mép: đưa về chỗ còn nhìn thấy
        static Point Keep(Point c, Size s)
        {
            Rectangle a = Forms.Screen.FromPoint(new Point(c.X + s.Width / 2, c.Y + s.Height / 2)).WorkingArea;
            return new Point(Math.Max(a.Left, Math.Min(a.Right - s.Width, c.X)), Math.Max(a.Top, Math.Min(a.Bottom - s.Height, c.Y)));
        }

        // Chỗ trống đầu tiên, dò từ góc trên bên phải xuống rồi sang trái
        Point Free(Size s, List<Rectangle> busy)
        {
            int gap = (int)(16 * Px), edge = (int)(24 * Px), step = Math.Max(4, gap / 2);
            Rectangle a = Rectangle.Inflate(Forms.Screen.PrimaryScreen.WorkingArea, -edge, -edge);
            for (int x = a.Right - s.Width; x >= a.Left; x -= step)
                for (int y = a.Top; y + s.Height <= a.Bottom; y += step)
                {
                    Rectangle r = new Rectangle(x, y, s.Width, s.Height);
                    int hit = busy.FindIndex(delegate(Rectangle b) { return Rectangle.Inflate(b, gap - 1, gap - 1).IntersectsWith(r); });
                    if (hit < 0) return r.Location;
                    y = Math.Max(y, busy[hit].Bottom + gap - 1 - step);
                }
            return a.Location;
        }

        // Nơi widget sẽ dừng: hít vào mép màn hình và mép các widget khác nếu ở gần
        public Point Snap(Widget w, Point c)
        {
            int near = (int)(18 * Px), edge = (int)(24 * Px), gap = (int)(16 * Px);
            Size s = w.CardPx.Size;
            c = Keep(c, s);
            Rectangle a = Forms.Screen.FromPoint(new Point(c.X + s.Width / 2, c.Y + s.Height / 2)).WorkingArea;
            List<int> xs = new List<int> { a.Left + edge, a.Right - edge - s.Width, a.Left + (a.Width - s.Width) / 2 }, ys = new List<int> { a.Top + edge, a.Bottom - edge - s.Height };
            foreach (Widget o in Widgets)
            {
                if (o == w) continue;
                Rectangle r = o.CardPx;
                xs.AddRange(new[] { r.Left, r.Right - s.Width, r.Right + gap, r.Left - gap - s.Width });
                ys.AddRange(new[] { r.Top, r.Bottom - s.Height, r.Bottom + gap, r.Top - gap - s.Height });
            }
            return Keep(new Point(Pull(c.X, xs, near), Pull(c.Y, ys, near)), s);
        }
        static int Pull(int v, List<int> to, int near) { int best = v, d = near + 1; foreach (int t in to) if (Math.Abs(t - v) < d) { d = Math.Abs(t - v); best = t; } return best; }

        // ---------- Hệ thống ----------

        public void OpenPanel()
        {
            if (panel != null && !panel.Leaving) { panel.Dismiss(); return; }
            if ((DateTime.UtcNow - GlassPopup.LostAt).TotalMilliseconds < 400) return; // cú bấm này vừa làm bảng cũ đóng lại
            panel = new SettingsPanel(this);
            panel.Popup(Forms.Cursor.Position);
        }

        public bool AutoStart
        {
            get { using (RegistryKey k = Registry.CurrentUser.OpenSubKey(RunKey)) return k != null && k.GetValue("SuperWidgets") != null; }
            set
            {
                using (RegistryKey k = Registry.CurrentUser.CreateSubKey(RunKey))
                    if (value) k.SetValue("SuperWidgets", "\"" + Forms.Application.ExecutablePath + "\""); else k.DeleteValue("SuperWidgets", false);
            }
        }

        void Rang(int length)
        {
            System.Media.SystemSounds.Exclamation.Play();
            if (island == null || island.Full) Notify("Hết giờ", length >= 20 * 60 ? "Bạn đã tập trung " + length / 60 + " phút. Nghỉ một chút nhé." : "Hết giờ nghỉ, quay lại thôi.");
        }
        public void Notify(string title, string text) { tray.ShowBalloonTip(5000, title, text, Forms.ToolTipIcon.Info); }

        // Chỉ ẩn cửa sổ danh sách icon, không đổi cài đặt Windows
        public void ShowIcons(bool show)
        {
            IntPtr l = Desktop.IconList();
            if (l != IntPtr.Zero && IsWindowVisible(l) != show) ShowWindow(l, show ? 5 : 0);
            IconsHidden = !show && l != IntPtr.Zero;
        }

        // Người dùng tự tắt icon trong Explorer thì không bật lại hộ
        public void Restore()
        {
            object off = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "HideIcons", 0);
            Taskbar.Show();
            if (IconsHidden && !(off is int && (int)off == 1)) ShowIcons(true);
        }

        IntPtr Hear(IntPtr h, int msg, IntPtr w, IntPtr l, ref bool done)
        {
            if (msg == taskbarCreated && !Ending) { tray.Visible = false; tray.Visible = true; rebuild = 20; } // đợi desktop dựng xong, tối đa 20 giây
            else if (msg == 0x312 && w.ToInt32() == WinKey.HotId) { ToggleStart(); done = true; }
            else if (msg == 0x312 && (w.ToInt32() == TabKey.HotId || w.ToInt32() == TabKey.HotId + 1)) { OnTabs(true); done = true; }
            else if (msg == TabKey.Msg) { OnTabs(false); done = true; }
            else if (msg == shellHook) { int c = w.ToInt32() & 0xFFFF; foreach (Dock d in docks) if (c == 0x8006) d.Flash(l); else d.Poke(); }
            else if (msg == 0x16 && w != IntPtr.Zero) Restore();
            else if (msg == 0x10) { done = true; Quit(); }
            return IntPtr.Zero;
        }

        public void Quit()
        {
            if (Ending) return;
            Ending = true;
            second.Stop(); settle.Stop(); front.Stop(); UnhookWinEvent(hook);
            if (island != null) island.End(); Player.Stop();
            Restore(); Bright.Clear(); FindFiles.Off();
            tray.Visible = false; tray.Dispose(); WinKey.Off(ear.Handle); TabKey.Off(); if (tabs != null) tabs.End(); if (tabIcons != null) tabIcons.Stop();
            foreach (Dock d in docks) d.End();
            foreach (Widget w in Widgets) { w.Stop(); w.Leave(null); }
            // Để widget tan đi rồi mới thoát
            DispatcherTimer t = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(420) };
            t.Tick += delegate { System.Windows.Application.Current.Shutdown(); };
            t.Start();
        }

        static Icon MakeIcon() { return Icon.ExtractAssociatedIcon(Forms.Application.ExecutablePath); }
    }
}

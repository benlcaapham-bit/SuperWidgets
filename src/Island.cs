using System;
using System.Collections.Generic;
using System.Net.NetworkInformation;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Threading;
using Forms = System.Windows.Forms;
using Rectangle = System.Drawing.Rectangle;

namespace SuperWidgets
{
    // Bộ đếm tập trung, dùng chung cho thẻ đồng hồ và Dynamic Island.
    static class Focus0
    {
        public static int Length = 25 * 60; static double left = 25 * 60; static DateTime? ends;
        public static event Action<int> Ended;   // số giây của phiên vừa xong
        public static bool Running { get { return ends != null; } }
        public static bool Paused { get { return ends == null && left < Length; } }
        public static double Left { get { return ends == null ? left : Math.Max(0, (ends.Value - DateTime.UtcNow).TotalSeconds); } }
        public static void Set(int minutes) { Length = minutes * 60; left = Length; ends = null; }
        public static void Toggle() { if (ends != null) { left = Left; ends = null; } else ends = DateTime.UtcNow.AddSeconds(left); }
        public static void Reset() { ends = null; left = Length; }
        public static void Tick() { if (ends == null || Left > 0) return; Reset(); if (Ended != null) Ended(Length); }
        public static string Clock(double s) { int t = (int)Math.Ceiling(s); return (t / 60).ToString("00") + ":" + (t % 60).ToString("00"); }
        // Vòng tròn tiến độ
        public static Geometry Ring(double part, double size, double thick)
        {
            part = Math.Max(0, Math.Min(0.9999, part)); if (part < 0.002) return null;
            double r = (size - thick) / 2, a = part * 2 * Math.PI, c = size / 2; StreamGeometry g = new StreamGeometry();
            using (StreamGeometryContext x = g.Open()) { x.BeginFigure(new Point(c, c - r), false, false); x.ArcTo(new Point(c + r * Math.Sin(a), c - r * Math.Cos(a)), new Size(r, r), 0, part > 0.5, SweepDirection.Clockwise, true, false); }
            g.Freeze(); return g;
        }
    }

    // Viên kính ở giữa mép trên. Bình thường là giờ; có chuyện thì nở ra báo vài giây; rê chuột vào thì mở bảng điều khiển.
    class Island : GlassWindow
    {
        const double MaxW = 400, MaxH = 210, Gap = 8;
        readonly Host host; readonly Player player;
        readonly Grid stage = new Grid(); readonly Spring w, h, slide;
        readonly DispatcherTimer watch = new DispatcherTimer(), hover = new DispatcherTimer(), leave = new DispatcherTimer(), news = new DispatcherTimer(), pulse = new DispatcherTimer(), ghost = new DispatcherTimer();
        Rectangle screen; string state = ""; bool open, telling, tucked, full, held, clock; DateTime edgeAt = DateTime.MaxValue;
        Action refresh; // cập nhật phần đang hiện, mỗi giây
        BitmapSource artSeen; string songSeen, pageSong; bool started; DateTime born; double reach; IntPtr top; static int owed; // phiên vừa xong mà chưa báo được vì đang toàn màn hình
       
        float volSeen = -1; bool muteSeen; int netSeen = -1; bool? powerSeen; volatile int netNow = -1; int beat;
        readonly List<Border> bars = new List<Border>();

        public Island(Host host) : base(84, MaxH, 30, 1, (MaxW + 2 * M - 84) / 2, M)
        {
            this.host = host; player = host.Player; Topmost = true; Title = "SuperWidgets island"; ToneMode = "dark"; MinTint = 0.80; screen = Forms.Screen.PrimaryScreen.Bounds;
            Root.Children.Add(stage);
            w = new Spring(84, 0.40, 0.72, delegate { Size0(); }); h = new Spring(30, 0.40, 0.76, delegate { Size0(); });
            slide = new Spring(0, 0.42, 0.84, delegate(double v) { MoveCard(X, (int)Math.Round(screen.Y + Gap * Dpi + v)); });
            Centre = screen.X + screen.Width / 2.0; Size0();
            Root.MouseEnter += delegate { leave.Stop(); reach = 0; if (Asking) news.Stop(); else if (!open) hover.Start(); };
            Root.MouseLeave += delegate { hover.Stop(); if (Asking) news.Start(); if (!held) leave.Start(); };
            Root.MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; hover.Stop(); if (!open && !Asking) Expand(); };
            Root.MouseRightButtonUp += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; host.OpenPanel(); };
            hover.Interval = TimeSpan.FromMilliseconds(170); hover.Tick += delegate { hover.Stop(); if (!Asking) Expand(); };
            leave.Interval = TimeSpan.FromMilliseconds(420); leave.Tick += delegate { if (Near()) return; leave.Stop(); if (IsMouseOver || held) return; open = clock = false; reach = 0; Rest(); };
            ghost.Interval = TimeSpan.FromMilliseconds(50); ghost.Tick += delegate { Ghost(); };
            news.Tick += delegate { if (Asking && IsMouseOver) return; news.Stop(); telling = false; if (!open) Rest(); };
            watch.Interval = TimeSpan.FromMilliseconds(200); watch.Tick += delegate { Watch(); };
            pulse.Interval = TimeSpan.FromMilliseconds(90); pulse.Tick += delegate { Pulse(); };
        }
        protected override int ExStyle { get { return 0x80 | 0x08000000; } }

        public void Begin()
        {
            X = screen.X + (int)((screen.Width - CardW * Dpi) / 2); Y = screen.Y + (int)(Gap * Dpi);
            bool up = Covered(); born = DateTime.UtcNow; Show(); MoveCard(X, Y); Place(); Rest();
            if (up) { tucked = true; slide.Jump(Away); See(false); } // đang bị che thì nằm sẵn ở trên, không chớp ra
            Appear();
            player.Changed += Music; Focus0.Ended += Done; Music(); watch.Start(); started = true;
        }
        public void End() { player.Changed -= Music; Focus0.Ended -= Done; foreach (DispatcherTimer t in new[] { watch, hover, leave, news, pulse, ghost }) t.Stop(); Leave(null); }
        public void Place()
        {
            if (Forms.Screen.PrimaryScreen.Bounds != screen) { host.RebuildIsland(); return; }
            SetBackdrop(host.WallAt(screen));
        }

        // Đang hỏi người dùng (hết giờ, có nút bấm): không tin nào khác được chen vào
        bool Asking { get { return telling && state == "done"; } }
        public bool Full { get { return full; } }

        // Bóng đổ quanh kính vẫn chặn chuột vì cửa sổ trong suốt tính theo từng điểm ảnh, nên con trỏ ở ngoài kính thì cho xuyên qua
        [System.Runtime.InteropServices.DllImport("user32")] static extern int GetWindowLongW(IntPtr h, int i);
        [System.Runtime.InteropServices.DllImport("user32")] static extern int SetWindowLongW(IntPtr h, int i, int v);
        protected override IntPtr Hook(IntPtr h, int msg, IntPtr w0, IntPtr l, ref bool done)
        {
            if (msg == 0x84 && !held && !ghost.IsEnabled && !OnCard()) { SetWindowLongW(Hwnd, -20, GetWindowLongW(Hwnd, -20) | 0x20); ghost.Start(); done = true; return new IntPtr(-1); }
            return IntPtr.Zero;
        }
        bool OnCard() { POINT p; GetCursorPos(out p); return CardPx.Contains(p.X, p.Y); }
        void Ghost()
        {
            POINT p; GetCursorPos(out p); Rectangle c = CardPx;
            if (!c.Contains(p.X, p.Y) && Rectangle.Inflate(c, (int)(M * Dpi), (int)(M * Dpi)).Contains(p.X, p.Y)) return;
            ghost.Stop(); SetWindowLongW(Hwnd, -20, GetWindowLongW(Hwnd, -20) & ~0x20);
        }

        // Mép trên đứng yên, viên kính nở ra hai bên và xuống dưới
        void Size0() { double r = Math.Min(30, h.Value / 2); Reshape(Math.Max(20, w.Value), Math.Max(20, h.Value)); Root.Clip = new RectangleGeometry(new Rect(0, 0, CardW, CardH), r, r); }

        void Put(string id, double tw, double th, FrameworkElement e, Action again)
        {
            bool same = state == id; state = id; refresh = again;
            e.Width = tw; e.Height = th; e.HorizontalAlignment = HorizontalAlignment.Center; e.VerticalAlignment = VerticalAlignment.Top; e.IsHitTestVisible = true;
            if (same) { stage.Children.Clear(); stage.Children.Add(e); } else Ui.Swap(stage, e, 0, th > h.Target ? -10 : 8);
            w.To(tw); h.To(th);
            if (again != null) again();
        }

        // ---------- Lúc nghỉ ----------

        static Track Playing(Player p) { Track t = p.Current; return t != null && t.Playing && t.Title.Length > 0 ? t : null; }

        void Rest()
        {
            if (Leaving || open || telling) return;
            bool song = Playing(player) != null, timer = Focus0.Running; string id = "rest" + song + timer;
            if (state == id) { if (refresh != null) refresh(); return; }
            Grid g = new Grid(); bars.Clear(); double tw = 84 + (song ? 92 : 0) + (timer ? 26 : 0);
            Roll t = new Roll(13.5, true, Pal.Text); t.HorizontalAlignment = HorizontalAlignment.Center; t.VerticalAlignment = VerticalAlignment.Center;
            StackPanel mid = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center, IsHitTestVisible = false }; Path arc = null;
            if (timer)
            {
                Grid ring = new Grid { Width = 16, Height = 16, Margin = new Thickness(0, 0, 7, 0) }; ring.Children.Add(new Ellipse { Stroke = Pal.Track, StrokeThickness = 2.4 });
                arc = new Path { Stroke = Pal.Accent, StrokeThickness = 2.4 }; ring.Children.Add(arc); mid.Children.Add(ring);
            }
            mid.Children.Add(t); g.Children.Add(mid);
            if (song) { Border a = Cover(22, 7); a.HorizontalAlignment = HorizontalAlignment.Left; a.VerticalAlignment = VerticalAlignment.Center; a.Margin = new Thickness(5, 0, 0, 0); g.Children.Add(a); Wave(g); }
            Put(id, tw, 30, g, delegate { t.Set(timer ? Focus0.Clock(Focus0.Left) : DateTime.Now.ToString("HH:mm")); if (arc != null) arc.Data = Focus0.Ring(Focus0.Left / Focus0.Length, 16, 2.4); });
        }

        Border Cover(double size, double radius)
        {
            Border b = new Border { Width = size, Height = size, CornerRadius = new CornerRadius(radius), Background = Pal.Fill, IsHitTestVisible = false }; BitmapSource a = player.Art;
            if (a != null) { ImageBrush i = new ImageBrush(a) { Stretch = Stretch.UniformToFill }; RenderOptions.SetBitmapScalingMode(b, BitmapScalingMode.HighQuality); b.Background = i; }
            else b.Child = Ui.Icon("M2,8 V1 L9,0 V7", Pal.Dim, 1.4);
            return b;
        }

        // Bốn vạch nhảy theo âm lượng đang phát
        void Wave(Grid g)
        {
            StackPanel s = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 13, 0), Height = 16, IsHitTestVisible = false };
            for (int i = 0; i < 4; i++) { Border b = new Border { Width = 2.6, Height = 3, CornerRadius = new CornerRadius(1.3), Background = Pal.Accent, Margin = new Thickness(1.1, 0, 1.1, 0), VerticalAlignment = VerticalAlignment.Center }; bars.Add(b); s.Children.Add(b); }
            g.Children.Add(s);
        }
        readonly Random rnd = new Random();
        void Pulse()
        {
            if (bars.Count == 0 || tucked || full) return;
            double p = Math.Min(1, Math.Sqrt(Volume.Peak()) * 1.15);
            for (int i = 0; i < bars.Count; i++) { double to = 3 + 12 * p * (0.45 + 0.55 * rnd.NextDouble()) * (i == 1 || i == 2 ? 1 : 0.75); bars[i].Height += (to - bars[i].Height) * 0.6; }
        }

        // ---------- Báo tin ----------

        void Tell(string id, double sec, double tw, double th, FrameworkElement e)
        {
            if (Leaving || full || open || !started || (Asking && id != "done")) return;
            telling = true; bars.Clear(); Put(id, tw, th, e, null); Tuck(false);
            news.Stop(); news.Interval = TimeSpan.FromSeconds(sec); news.Start();
        }

        FrameworkElement Note(string icon, string a, string b)
        {
            Grid g = new Grid(); Border c = Ui.At(g, new Border(), 12, 11, 34, 34); c.CornerRadius = new CornerRadius(17); c.Background = Pal.Fill; c.Child = Ui.Icon(icon, Pal.Accent, 1.9);
            Ui.At(g, Ui.Text(a, 14, true, Pal.Text), 58, 9, 226, 20); Ui.At(g, Ui.Text(b, 12, false, Pal.Dim), 58, 29, 226, 17); return g;
        }

        void Music()
        {
            Dispatcher.BeginInvoke((Action)delegate
            {
                if (Leaving) return;
                if (open && held) return; // đang kéo thanh tua; trình phát báo lại mỗi giây
                Track t = player.Current; BitmapSource a = player.Art; string song = t == null ? null : t.Title + "\n" + t.Artist; bool art = a != artSeen; artSeen = a;
                if (Playing(player) != null && song != songSeen)
                {
                    bool first = songSeen == null && (DateTime.UtcNow - born).TotalSeconds < 5; /* đang phát sẵn lúc mở app */ songSeen = song;
                    if (!first) { if (open) Expand(); else ShowSong(t); return; }
                }
                if (art && state == "song" && t != null) { ShowSong(t); return; } // ảnh bìa tới sau tên bài
                if (open && (art || Key(t) != pageSong)) { Expand(); return; }
                if (art && state.StartsWith("rest")) state = "";
                if (open) { if (refresh != null) refresh(); } else Rest();
            });
        }
        static string Key(Track t) { return t == null ? "" : t.Title + "\n" + t.Artist + "\n" + t.App; }
        void ShowSong(Track t)
        {
            Grid g = new Grid(); Border c = Cover(48, 13); Ui.At(g, c, 11, 11, 48, 48);
            Ui.At(g, Ui.Text(t.Title, 14.5, true, Pal.Text), 71, 14, 216, 22); Ui.At(g, Ui.Text(t.Artist.Length > 0 ? t.Artist : t.App, 12.5, false, Pal.Dim), 71, 36, 216, 18);
            Tell("song", 3.2, 340, 70, g); if (state == "song") Wave(g);
        }

        void ShowVolume(float v, bool m)
        {
            if (state == "volume" && telling && volBar != null && volMute == m) { volBar.Set(m ? 0 : v); volText.Text = m ? "tắt" : (v * 100).ToString("0"); news.Stop(); news.Start(); return; }
            Grid g = new Grid(); System.Windows.Shapes.Path i = Ui.Icon("M0,5.5 H3 L7,2 V14 L3,10.5 H0 Z " + (m ? "M11,5.5 L16,10.5 M16,5.5 L11,10.5" : "M10.5,5 A4.2,4.2 0 0 1 10.5,11"), Pal.Text, 1.7); i.Width = 18; i.Height = 16; Ui.At(g, i, 18, 14, 18, 16);
            volBar = Ui.At(g, new Meter(Pal.Track, Pal.Accent, 158, 6, false), 48, 19, 158, 6); volText = Ui.At(g, Ui.Text(m ? "tắt" : (v * 100).ToString("0"), 13, true, Pal.Text), 212, 0, 32, 43); volText.TextAlignment = TextAlignment.Right;
            volBar.Set(m ? 0 : v); volMute = m; Tell("volume", 1.6, 262, 44, g);
        }
        Meter volBar; TextBlock volText; bool volMute;

        void Done(int length)
        {
            if (full) { owed = length; return; }
            owed = 0; bool work = length >= 20 * 60; Grid g = (Grid)Note("M8,0 V3 M3.2,2 L4.6,4 M12.8,2 L11.4,4 M8,4 A6,6 0 1 1 7.9,4 M8,7 V10 L10,11.5", work ? "Hết giờ tập trung" : "Hết giờ nghỉ", work ? "Bạn đã tập trung " + length / 60 + " phút" : "Quay lại thôi");
            Tap b = Ui.At(g, new Tap(Pal.Accent, 15, 1), 238, 13, 90, 30); TextBlock l = Ui.Text(work ? "Nghỉ 5 phút" : "Bắt đầu 25", 12, true, Pal.OnAccent); l.HorizontalAlignment = HorizontalAlignment.Center; b.Children.Add(l);
            b.Click += delegate { Focus0.Set(work ? 5 : 25); Focus0.Toggle(); telling = false; news.Stop(); open = false; Rest(); };
            open = held = false; // đang mở bảng cũng phải báo
            Tell("done", 9, 342, 56, g);
        }

        // ---------- Mở rộng ----------

        void Expand()
        {
            if (Leaving || full) return;
            open = true; telling = false; news.Stop(); bars.Clear(); Tuck(false);
            Track t = player.Current; pageSong = Key(t); double was = IsMouseOver ? CardPx.Bottom : reach;
            if (t != null && t.Title.Length > 0 && !clock) MusicPage(t); else ClockPage();
            reach = Y + h.Target * Dpi < was ? was : 0; // trang mới thấp hơn: con trỏ còn ở chỗ nút vừa bấm thì chưa đóng
        }

        void MusicPage(Track t)
        {
            bool timer = Focus0.Running || Focus0.Paused; Grid g = new Grid();
            Ui.At(g, Cover(62, 16), 16, 16, 62, 62); Ui.At(g, Ui.Text(t.Title, 15.5, true, Pal.Text), 92, 19, 222, 24); Ui.At(g, Ui.Text(t.Artist, 13, false, Pal.Dim), 92, 43, 222, 19); Ui.At(g, Ui.Text(t.App, 11, false, Pal.Dim), 92, 62, 222, 16);
            Wave(g); StackPanel wave = (StackPanel)g.Children[g.Children.Count - 1]; wave.VerticalAlignment = VerticalAlignment.Top; wave.Margin = new Thickness(0, 24, 20, 0);
            Meter bar = Ui.At(g, new Meter(Pal.Track, Pal.Accent, 268, 5, true), 56, 84, 268, 22); TextBlock a = Ui.At(g, Ui.Text("", 11, false, Pal.Dim), 12, 84, 38, 21), b = Ui.At(g, Ui.Text("", 11, false, Pal.Dim), 330, 84, 40, 21); a.TextAlignment = TextAlignment.Right;
            double seek = -1; DateTime seekAt = DateTime.MinValue;
            bar.Drag = delegate(double v, bool done) { held = !done; Track n = player.Current; if (n == null || !n.CanSeek || n.Length <= 0) return; seek = v * n.Length; seekAt = DateTime.UtcNow; a.Text = MusicCard.Clock(seek); if (done) { player.Seek(n.Start + seek); if (!IsMouseOver) leave.Start(); } };
            bar.LostMouseCapture += delegate { held = false; };
            const string tri = "M0,0 L8,5.5 L0,11 Z M8,0 L16,5.5 L8,11 Z", irt = "M16,0 L8,5.5 L16,11 Z M8,0 L0,5.5 L8,11 Z";
            Tap p = Ui.At(g, new Tap(Pal.Fill, 19, 0), 118, 108, 38, 38), q = Ui.At(g, new Tap(Pal.Fill, 19, 0.6), 171, 108, 38, 38), n2 = Ui.At(g, new Tap(Pal.Fill, 19, 0), 224, 108, 38, 38);
            p.Children.Add(Ui.Icon(irt, Pal.Text, 0)); p.Click += player.Previous; n2.Children.Add(Ui.Icon(tri, Pal.Text, 0)); n2.Click += player.Next;
            Path play = Ui.Icon("M0,0 L13,8 L0,16 Z", Pal.Text, 0), pause = Ui.Icon("M0,0 H4.6 V15 H0 Z M8.6,0 H13.2 V15 H8.6 Z", Pal.Text, 0); play.Margin = new Thickness(3, 0, 0, 0); q.Children.Add(play); q.Children.Add(pause);
            bool on = t.Playing; DateTime tapped = DateTime.MinValue; play.Opacity = on ? 0 : 1; pause.Opacity = on ? 1 : 0;
            Action morph = delegate { Ui.Fade(play, on ? 0 : 1, 0.18); Ui.Fade(pause, on ? 1 : 0, 0.18); };
            q.Click += delegate { on = !on; tapped = DateTime.UtcNow; morph(); player.Toggle(); };
            Flip(g, 326, 111, "M8,1 A7,7 0 1 1 7.9,1 M8,4.5 V8 L10.5,9.5", true);
            Action time = null; if (timer) time = Timer(g, 152);
            Put("music" + timer, 380, timer ? 200 : 156, g, delegate
            {
                Track n = player.Current; if (n == null) { if (open && !held) Expand(); return; }
                if (n.Playing != on && (DateTime.UtcNow - tapped).TotalSeconds > 1.5) { on = n.Playing; morph(); }
                if (!bar.Held) { double at = seek >= 0 && (DateTime.UtcNow - seekAt).TotalSeconds < 1.5 ? seek : n.Now; bar.IsEnabled = n.CanSeek && n.Length > 0; bar.Set(n.Length > 0 ? at / n.Length : 0); a.Text = n.Length > 0 ? MusicCard.Clock(at) : ""; b.Text = n.Length > 0 ? MusicCard.Clock(n.Length) : ""; }
                if (time != null) time(); if ((Focus0.Running || Focus0.Paused) != timer) Expand();
            });
        }

        void ClockPage()
        {
            bool timer = Focus0.Running || Focus0.Paused, song = player.Current != null && player.Current.Title.Length > 0; double more = song ? 46 : 0; Grid g = new Grid(); Roll t = Ui.At(g, new Roll(38, true, Pal.Text), 20, 10, double.NaN, 52);
            TextBlock d = Ui.At(g, Ui.Text("", 14, true, Pal.Text), 140 + more, 17, 180, 20), l = Ui.At(g, Ui.Text("", 12.5, false, Pal.Dim), 140 + more, 38, 180, 18); d.TextAlignment = l.TextAlignment = TextAlignment.Right;
            Action time = null;
            if (song) Flip(g, 336, 72, "M2,12 A2.2,2.2 0 1 1 1.9,12 M6,12 V2 L14,0.5 V10 M10,10.5 A2.2,2.2 0 1 1 9.9,10.5", false);
            if (timer) time = Timer(g, 68);
            else
            {
                int[] min = { 25, 5, 15 }; string[] name = { "Tập trung 25", "Nghỉ 5", "Nghỉ 15" }; double[] x = { 18, 138, 232 }, tw = { 112, 86, 90 };
                for (int i = 0; i < 3; i++) { int m = min[i]; Tap b = Ui.At(g, new Tap(i == 0 ? Pal.Accent : Pal.Fill, 16, i == 0 ? 1 : 0.8), x[i], 72, tw[i], 32); TextBlock n = Ui.Text(name[i], 12.5, true, i == 0 ? Pal.OnAccent : Pal.Text); n.HorizontalAlignment = HorizontalAlignment.Center; b.Children.Add(n); b.Click += delegate { Focus0.Set(m); Focus0.Toggle(); Expand(); }; }
            }
            Put("clock" + timer + song, 340 + more, 118, g, delegate
            {
                DateTime n = DateTime.Now; Lunar q = Lunar.From(n); t.Set(n.ToString("HH:mm")); d.Text = Vi.Day(n) + ", " + n.ToString("dd/MM"); l.Text = q.Day + "/" + q.Month + (q.Leap ? " nhuận " : " ") + q.YearName;
                if (time != null) time(); if ((Focus0.Running || Focus0.Paused) != timer) Expand();
            });
        }

        // Nút chuyển qua lại giữa trang nhạc và trang giờ
        void Flip(Grid g, double x, double y, string icon, bool to) { Tap b = Ui.At(g, new Tap(Pal.Fill, 16, 0.6), x, y, 32, 32); b.Children.Add(Ui.Icon(icon, Pal.Text, 1.5)); b.Click += delegate { clock = to; Expand(); }; }

        // Hàng đếm giờ: vòng tiến độ, thời gian còn lại, tạm dừng, huỷ
        Action Timer(Grid g, double y)
        {
            Grid ring = Ui.At(g, new Grid(), 20, y + 4, 28, 28); ring.Children.Add(new Ellipse { Stroke = Pal.Track, StrokeThickness = 4 }); Path arc = new Path { Stroke = Pal.Accent, StrokeThickness = 4, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round }; ring.Children.Add(arc);
            Roll left = Ui.At(g, new Roll(18, true, Pal.Text), 60, y + 4, double.NaN, 28); TextBlock what = Ui.At(g, Ui.Text("", 12, false, Pal.Dim), 124, y + 4, 80, 27);
            double right = 190; Tap a = Ui.At(g, new Tap(Pal.Accent, 15, 1), right + 14, y + 3, 78, 30), b = Ui.At(g, new Tap(Pal.Fill, 15, 0.8), right + 98, y + 3, 44, 30); TextBlock la = Ui.Text("", 12, true, Pal.OnAccent), lb = Ui.Text("Huỷ", 12, true, Pal.Text); la.HorizontalAlignment = lb.HorizontalAlignment = HorizontalAlignment.Center; a.Children.Add(la); b.Children.Add(lb);
            a.Click += delegate { Focus0.Toggle(); if (refresh != null) refresh(); }; b.Click += delegate { Focus0.Reset(); Expand(); };
            return delegate { left.Set(Focus0.Clock(Focus0.Left)); arc.Data = Focus0.Ring(Focus0.Left / Focus0.Length, 28, 4); what.Text = Focus0.Length >= 20 * 60 ? "Tập trung" : "Nghỉ"; la.Text = Focus0.Running ? "Tạm dừng" : "Tiếp tục"; };
        }

        // ---------- Theo dõi ----------

        // Con trỏ còn trong bảng hoặc ngay phía trên nó, tính cả mép màn hình
        bool Near() { POINT p; GetCursorPos(out p); Rectangle c = CardPx; return open && p.X >= c.Left && p.X < c.Right && p.Y >= screen.Y && p.Y < Math.Max(c.Bottom, reach); }

        // Cất lên trên khi cửa sổ đang dùng che mất chỗ nằm; có tin hoặc chạm mép trên thì trượt xuống
        void Tuck(bool up)
        {
            if (tucked == up) return;
            tucked = up; slide.Damping = up ? 1 : 0.8; if (!up) See(true);
            slide.Done = null; slide.To(up ? Away : 0); if (up) { if (slide.Moving) slide.Done = delegate { if (tucked) See(false); }; else See(false); }
        }
        double Away { get { return -(Math.Max(CardH, h.Target) + Gap + M) * Dpi; } }
        // Cất xong thì ẩn hẳn, vì phía trên có thể là một màn hình khác
        void See(bool on) { ((UIElement)Content).Visibility = on ? Visibility.Visible : Visibility.Hidden; }

        // Chỗ nằm có đang bị che không; ghi lại luôn việc có cửa sổ toàn màn hình hay không
        bool Covered()
        {
            IntPtr f = Windows0.GetForegroundWindow(); bool shell = Dock.Shellish(f); Rectangle r = shell ? Rectangle.Empty : Windows0.Bounds(f);
            // Bấm sang màn hình khác thì cửa sổ dùng gần nhất ở màn hình này vẫn đang che
            if (!shell && !Windows0.Mine(f) && r.IntersectsWith(screen)) top = f;
            else if (!shell && top != IntPtr.Zero)
            {
                if (!Windows0.IsWindowVisible(top)) top = Windows0.TopOn(screen); // cửa sổ cũ vừa đóng
                f = top; r = top == IntPtr.Zero ? Rectangle.Empty : Windows0.Bounds(f);
            }
            bool there = !shell && !Windows0.IsIconic(f); full = there && r.Contains(screen) && !Windows0.Maximized(f);
            return full || (there && Config.On("islandhide", true) && r.IntersectsWith(Spot));
        }
        Rectangle Spot { get { return new Rectangle(screen.X + screen.Width / 2 - (int)(100 * Dpi), screen.Y, (int)(200 * Dpi), (int)(40 * Dpi)); } }

        void Watch()
        {
            bool hide = Covered(); Rectangle spot = Spot; if (!full && owed > 0) Done(owed);
            POINT p; GetCursorPos(out p); bool edge = p.Y <= screen.Y + 1 && p.X >= spot.Left && p.X <= spot.Right && Forms.Control.MouseButtons == Forms.MouseButtons.None;
            if (full) { if (open || telling) { open = telling = false; news.Stop(); Rest(); } Tuck(true); }
            else if (open || telling || IsMouseOver) { }
            else Tuck(hide);
            // Dừng ở mép trên một nhịp mới mở, để không vướng khi bấm thẻ trình duyệt
            if (!edge || full || open || Asking) edgeAt = DateTime.MaxValue; else if (edgeAt == DateTime.MaxValue) edgeAt = DateTime.UtcNow; else if ((DateTime.UtcNow - edgeAt).TotalMilliseconds > 550) { edgeAt = DateTime.MaxValue; Expand(); leave.Stop(); leave.Start(); }

            float v; bool m;
            if (Volume.Read(out v, out m)) { bool change = volSeen >= 0 && (Math.Abs(v - volSeen) > 0.004 || m != muteSeen); volSeen = v; muteSeen = m; if (change && !host.PointerInside) ShowVolume(v, m); }
            bool dance = Playing(player) != null && !tucked && !full; if (pulse.IsEnabled != dance) pulse.IsEnabled = dance;
        }

        public void Tick()
        {
            if (beat++ % 4 == 0) System.Threading.ThreadPool.QueueUserWorkItem(delegate { netNow = Dock.Network(); });
            if (netNow >= 0 && netNow != netSeen)
            {
                bool was = netSeen >= 0; int old = netSeen; netSeen = netNow;
                if (was && (netNow == 0 || old == 0)) Tell("net", 3, 300, 56, Note(netNow == 0 ? "M0,0 L14,12 M14,0 L0,12" : "M0,4.5 A11,11 0 0 1 16,4.5 M3,8 A7,7 0 0 1 13,8 M6,11.3 A3,3 0 0 1 10,11.3", netNow == 0 ? "Mất kết nối mạng" : "Đã có mạng trở lại", netNow == 1 ? "Wi-Fi" : netNow == 2 ? "Mạng dây" : "Kiểm tra lại Wi-Fi hoặc dây mạng"));
            }
            Forms.PowerStatus ps = Forms.SystemInformation.PowerStatus;
            if ((ps.BatteryChargeStatus & Forms.BatteryChargeStatus.NoSystemBattery) == 0 && ps.BatteryLifePercent <= 1)
            {
                bool on = ps.PowerLineStatus == Forms.PowerLineStatus.Online;
                if (powerSeen != null && powerSeen != on) Tell("power", 2.6, 300, 56, Note("M9,0 L2,9 H8 L6,16 L13,6.5 H7.5 Z", on ? "Đang sạc" : "Đã rút sạc", "Pin " + (ps.BatteryLifePercent * 100).ToString("0") + "%"));
                powerSeen = on;
            }
            if (open || telling) { if (refresh != null) refresh(); } else Rest();
        }
    }
}

using System;
using System.Globalization;
using System.Media;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Shapes;

namespace SuperWidgets
{
    static class Vi
    {
        static readonly string[] Days = { "Chủ nhật", "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy" };
        public static string Day(DateTime d) { return Days[(int)d.DayOfWeek]; }
    }

    // Đồng hồ lớn: từng chữ số là một miếng kính sáng, đổi phút thì lăn lên.
    class BigClock : Widget
    {
        readonly StackPanel row = new StackPanel(); readonly TextBlock day; string now = "";
        public BigClock(Host h) : base(h, "big", 540, 206, 30)
        {
            Bare();
            StackPanel all = new StackPanel(); all.HorizontalAlignment = HorizontalAlignment.Center; all.IsHitTestVisible = false;
            day = Ui.Text("", 21, true, Brushes.White); day.HorizontalAlignment = HorizontalAlignment.Center; day.Margin = new Thickness(0, 4, 0, 0);
            row.Orientation = Orientation.Horizontal; row.HorizontalAlignment = HorizontalAlignment.Center;
            all.Children.Add(day); all.Children.Add(row);
            all.Effect = new DropShadowEffect { BlurRadius = 22, ShadowDepth = 3, Direction = 270, Opacity = 0.42 };
            Root.Children.Add(all);
        }
        public override void Start() { Tick(); }

        static Path Digit(char c)
        {
#pragma warning disable 618
            FormattedText f = new FormattedText(c.ToString(), CultureInfo.InvariantCulture, FlowDirection.LeftToRight, new Typeface(new FontFamily("Segoe UI"), FontStyles.Normal, FontWeights.SemiBold, FontStretches.Normal), 150, Brushes.White);
#pragma warning restore 618
            Path p = new Path(); p.Data = f.BuildGeometry(new Point(0, -26));
            p.Fill = new LinearGradientBrush(Color.FromArgb(238, 255, 255, 255), Color.FromArgb(176, 255, 255, 255), 90);
            p.Stroke = new LinearGradientBrush(Color.FromArgb(255, 255, 255, 255), Color.FromArgb(70, 255, 255, 255), 60); p.StrokeThickness = 1.4;
            p.Width = f.Width; p.Height = 152; p.IsHitTestVisible = false; p.HorizontalAlignment = HorizontalAlignment.Center;
            return p;
        }

        public override void Tick()
        {
            DateTime t = DateTime.Now; string s = t.ToString("HH:mm");
            if (s == now) return;
            Lunar l = Lunar.From(t);
            day.Text = Vi.Day(t) + ", " + t.Day + " tháng " + t.Month + "  ·  " + l.Day + "/" + l.Month + (l.Leap ? " nhuận" : "") + " âm lịch";
            for (int i = 0; i < s.Length; i++)
            {
                if (now.Length == s.Length && now[i] == s[i]) continue;
                Path fresh = Digit(s[i]);
                if (row.Children.Count <= i) { Grid g = new Grid(); g.Children.Add(fresh); row.Children.Add(g); continue; }
                Grid cell = (Grid)row.Children[i]; Path old = (Path)cell.Children[cell.Children.Count - 1];
                cell.Children.Add(fresh);
                TranslateTransform a = new TranslateTransform(), b = new TranslateTransform(0, 60); old.RenderTransform = a; fresh.RenderTransform = b; fresh.Opacity = 0;
                Spring m = new Spring(0, 0.6, 0.82, delegate(double v) { a.Y = -60 * v; b.Y = 60 * (1 - v); old.Opacity = Math.Max(0, 1 - 1.7 * v); fresh.Opacity = Math.Max(0, Math.Min(1, 1.5 * v - 0.3)); });
                m.Done = delegate { cell.Children.Remove(old); };
                m.To(1);
            }
            now = s;
        }
    }

    // Thẻ đồng hồ, lịch tháng (kèm âm lịch) và bộ đếm tập trung.
    class ClockCard : Widget
    {
        // Giữ ngoài đối tượng để phiên tập trung không mất khi widget được dựng lại
        static bool focus;
        static int length = 25 * 60;
        static double left = 25 * 60;
        static DateTime? endsAt;

        DateTime month = DateTime.Today, today = DateTime.Today;
        readonly Roll time; readonly TextBlock day, lunar, name; readonly Segments tabs;
        readonly Grid body = new Grid(), days = new Grid();
        Grid calendar, timer;
        Roll count; TextBlock state, go; Path arc; Spring part; Tap[] lens = new Tap[3];

        public ClockCard(Host h) : base(h, "clock", 300, 372, 34)
        {
            time = Ui.At(Root, new Roll(46, true, Pal.Text), 19, 8, double.NaN, 62);
            day = Ui.At(Root, Ui.Text("", 13.5, true, Pal.Text), 140, 21, 140, 20); day.TextAlignment = TextAlignment.Right;
            lunar = Ui.At(Root, Ui.Text("", 12, false, Pal.Dim), 140, 42, 140, 18); lunar.TextAlignment = TextAlignment.Right;
            tabs = Ui.At(Root, new Segments(Pal, new[] { "Lịch", "Tập trung" }, focus ? 1 : 0, 264, 32, 12.5), 18, 76, 264, 32);
            tabs.Changed += delegate(int i) { focus = i == 1; Page(focus ? 50 : -50); };
            Ui.At(Root, body, 0, 112, 300, 260);
            name = Ui.Text("", 14, true, Pal.Text);
            Page(0);
        }

        double Remaining { get { return endsAt == null ? left : Math.Max(0, (endsAt.Value - DateTime.UtcNow).TotalSeconds); } }
        static string Clock(double s) { int t = (int)Math.Ceiling(s); return (t / 60).ToString("00") + ":" + (t % 60).ToString("00"); }

        void Page(double dx)
        {
            if (focus) { if (timer == null) MakeTimer(); } else if (calendar == null) MakeCalendar();
            Grid g = focus ? timer : calendar;
            if (body.Children.Contains(g)) body.Children.Remove(g);
            g.IsHitTestVisible = true;
            Ui.Swap(body, g, dx, 0);
            ShowTimer();
        }

        public override void Start() { Tick(); }
        public override void Tick()
        {
            DateTime now = DateTime.Now;
            if (now.Date != today)
            {
                if (month.Year == today.Year && month.Month == today.Month) month = now.Date; // sang tháng mới
                today = now.Date;
                if (calendar != null) Fill(0);
            }
            time.Set(now.ToString("HH:mm"));
            Lunar l = Lunar.From(now);
            day.Text = Vi.Day(now) + ", " + now.ToString("dd/MM");
            lunar.Text = l.Day + "/" + l.Month + (l.Leap ? " nhuận " : " ") + l.YearName;
            if (endsAt != null && Remaining <= 0)
            {
                endsAt = null; left = length;
                SystemSounds.Exclamation.Play();
                host.Notify("Hết giờ", length >= 20 * 60 ? "Bạn đã tập trung " + length / 60 + " phút. Nghỉ một chút nhé." : "Hết giờ nghỉ, quay lại thôi.");
                glow.Velocity += 14; glow.To(0);
            }
            ShowTimer();
        }

        // ---------- Lịch ----------

        void MakeCalendar()
        {
            calendar = new Grid();
            Border b = Ui.At(calendar, new Border(), 20, 6, 150, 30); b.Background = Brushes.Transparent; b.Child = name; b.Cursor = Cursors.Hand;
            b.MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; DateTime t = DateTime.Today; int d = t.Year * 12 + t.Month - month.Year * 12 - month.Month; if (d == 0) return; month = t; Fill(d > 0 ? 1 : -1); };
            Arrow(214, -1); Arrow(248, 1);
            string[] wd = { "T2", "T3", "T4", "T5", "T6", "T7", "CN" };
            for (int i = 0; i < 7; i++) { TextBlock t = Ui.At(calendar, Ui.Text(wd[i], 11, true, Pal.Dim), 16 + i * 38.3, 40, 38.3, 16); t.TextAlignment = TextAlignment.Center; }
            days.ClipToBounds = true;
            Ui.At(calendar, days, 10, 58, 280, 198);
            Fill(0);
        }

        void Arrow(double x, int dir)
        {
            Tap t = Ui.At(calendar, new Tap(Pal.Fill, 15, 0), x, 6, 30, 30);
            t.Children.Add(Ui.Icon(dir < 0 ? "M5,0 L0,5 L5,10" : "M0,0 L5,5 L0,10", Pal.Text, 1.9));
            t.Click += delegate
            {
                DateTime m = new DateTime(month.Year, month.Month, 1);
                if ((m.Year <= 1901 && dir < 0) || (m.Year >= 2099 && m.Month == 12 && dir > 0)) return;
                month = m.AddMonths(dir); Fill(dir);
            };
        }

        void Fill(int dir)
        {
            name.Text = "Tháng " + month.Month + ", " + month.Year;
            Grid g = new Grid(); g.IsHitTestVisible = true;
            DateTime first = new DateTime(month.Year, month.Month, 1);
            int skip = ((int)first.DayOfWeek + 6) % 7, n = DateTime.DaysInMonth(month.Year, month.Month);
            double w = 38.3, h = skip + n > 35 ? 32 : 37;
            for (int d = 1; d <= n; d++)
            {
                DateTime t = new DateTime(month.Year, month.Month, d); int c = skip + d - 1; bool on = t == today;
                Border cell = Ui.At(g, new Border(), 6 + c % 7 * w + 2, c / 7 * h + 1, w - 4, h - 2); cell.CornerRadius = new CornerRadius(11);
                if (on) cell.Background = Pal.Accent;
                StackPanel s = new StackPanel(); s.VerticalAlignment = VerticalAlignment.Center; s.IsHitTestVisible = false; cell.Child = s;
                Lunar l = Lunar.From(t);
                TextBlock a = Ui.Text(d.ToString(), 13, on || c % 7 == 6, on ? Pal.OnAccent : Pal.Text), b = Ui.Text(l.Day == 1 ? "1/" + l.Month : l.Day.ToString(), 9, false, on ? Pal.OnAccent : l.Day == 1 || l.Day == 15 ? Pal.Accent : Pal.Dim);
                a.TextAlignment = b.TextAlignment = TextAlignment.Center; a.LineHeight = 16; b.LineHeight = 11; a.LineStackingStrategy = b.LineStackingStrategy = LineStackingStrategy.BlockLineHeight;
                s.Children.Add(a); s.Children.Add(b);
            }
            Ui.Swap(days, g, dir * 60, 0);
        }

        // ---------- Tập trung ----------

        void MakeTimer()
        {
            timer = new Grid();
            Ellipse track = Ui.At(timer, new Ellipse(), 82, 8, 136, 136); track.Stroke = Pal.Track; track.StrokeThickness = 9;
            arc = new Path(); arc.Stroke = Pal.Accent; arc.StrokeThickness = 9; arc.StrokeStartLineCap = arc.StrokeEndLineCap = PenLineCap.Round; arc.IsHitTestVisible = false;
            Ui.At(timer, arc, 82, 8, 136, 136);
            part = new Spring(Remaining / length, 0.7, 1, Arc); Arc(part.Value);
            count = new Roll(33, true, Pal.Text); count.HorizontalAlignment = HorizontalAlignment.Center;
            Border mid = Ui.At(timer, new Border(), 82, 48, 136, 44); mid.Child = count; mid.IsHitTestVisible = false;
            state = Ui.At(timer, Ui.Text("", 11.5, false, Pal.Dim), 82, 92, 136, 16); state.TextAlignment = TextAlignment.Center;
            int[] opt = { 25, 5, 15 }; string[] names = { "25 phút", "Nghỉ 5", "Nghỉ 15" };
            for (int i = 0; i < 3; i++)
            {
                int m = opt[i];
                Tap t = lens[i] = Ui.At(timer, new Tap(Pal.Thumb, 15, 0), 22 + i * 87, 158, 82, 30);
                TextBlock l = Ui.Text(names[i], 12.5, true, Pal.Text); l.HorizontalAlignment = HorizontalAlignment.Center; t.Children.Add(l);
                t.Click += delegate { length = m * 60; left = length; endsAt = null; ShowTimer(); };
            }
            Tap start = Ui.At(timer, new Tap(Pal.Accent, 18, 1), 46, 200, 124, 36); go = Ui.Text("", 13.5, true, Pal.OnAccent); go.HorizontalAlignment = HorizontalAlignment.Center; start.Children.Add(go);
            start.Click += delegate { if (endsAt != null) { left = Remaining; endsAt = null; } else endsAt = DateTime.UtcNow.AddSeconds(left); ShowTimer(); };
            Tap reset = Ui.At(timer, new Tap(Pal.Fill, 18, 0.8), 178, 200, 76, 36); TextBlock r = Ui.Text("Đặt lại", 13, true, Pal.Text); r.HorizontalAlignment = HorizontalAlignment.Center; reset.Children.Add(r);
            reset.Click += delegate { endsAt = null; left = length; ShowTimer(); };
        }

        void Arc(double v)
        {
            v = Math.Max(0, Math.Min(0.9999, v));
            double r = 63.5, a = v * 2 * Math.PI; Point c = new Point(68, 68);
            if (v < 0.002) { arc.Data = null; return; }
            StreamGeometry g = new StreamGeometry();
            using (StreamGeometryContext x = g.Open()) { x.BeginFigure(new Point(c.X, c.Y - r), false, false); x.ArcTo(new Point(c.X + r * Math.Sin(a), c.Y - r * Math.Cos(a)), new Size(r, r), 0, v > 0.5, SweepDirection.Clockwise, true, false); }
            g.Freeze(); arc.Data = g;
        }

        void ShowTimer()
        {
            tabs.Rename(1, endsAt != null && !focus ? "Còn " + Clock(Remaining) : "Tập trung");
            if (timer == null || !focus) return;
            count.Set(Clock(Remaining)); part.To(Remaining / length);
            state.Text = endsAt != null ? "đang chạy" : left < length ? "tạm dừng" : "sẵn sàng";
            go.Text = endsAt != null ? "Tạm dừng" : left < length ? "Tiếp tục" : "Bắt đầu";
            int[] opt = { 25, 5, 15 }; for (int i = 0; i < 3; i++) if (lens[i].Rest != (length == opt[i] * 60 ? 1 : 0)) lens[i].SetRest(length == opt[i] * 60 ? 1 : 0);
        }
    }
}

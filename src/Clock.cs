using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Media;

namespace SuperWidgets
{
    static class Vi
    {
        static readonly string[] Days = { "Chủ nhật", "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy" };
        public static string Day(DateTime d) { return Days[(int)d.DayOfWeek]; }
    }

    // Đồng hồ lớn: chữ số bằng kính, không có khung.
    class BigClock : Widget
    {
        int minute = -1;
        public BigClock(Host h) : base(h, "big", "Đồng hồ lớn", 560, 200) { }
        public override void Draw(Graphics g, Rectangle r) { }
        public override void Tick() { int m = DateTime.Now.Minute; if (m != minute) Redraw(); }

        protected override Bitmap MakePane()
        {
            Rectangle c = Card;
            int m = Glass.Margin(Z);
            using (Bitmap back = Wallpaper.Crop(Rectangle.Inflate(c, m, m)))
            {
                // Hình nền sáng thì dùng kính tối, và ngược lại, để số luôn nổi
                dark = Brightness(back) > 165;
                Glass gl = new Glass(back, c.Width, c.Height, Z, Theme.Make(dark, false));
                return gl.Render(c.Height, 1);
            }
        }
        bool dark;

        public override Bitmap Compose()
        {
            DateTime now = DateTime.Now;
            minute = now.Minute;
            Bitmap full = new Bitmap(Width, Height, System.Drawing.Imaging.PixelFormat.Format32bppPArgb), pane = Pane();
            using (Graphics g = Graphics.FromImage(full))
            using (StringFormat sf = new StringFormat(StringFormat.GenericTypographic))
            using (FontFamily big = new FontFamily("Segoe UI Semibold"))
            using (GraphicsPath time = new GraphicsPath())
            using (GraphicsPath day = new GraphicsPath())
            using (TextureBrush t = new TextureBrush(pane, WrapMode.TileFlipXY))
            {
                g.SmoothingMode = SmoothingMode.AntiAlias; g.PixelOffsetMode = PixelOffsetMode.Half;
                sf.Alignment = StringAlignment.Center;
                Lunar l = Lunar.From(now);
                day.AddString(Vi.Day(now) + ", " + now.Day + " tháng " + now.Month + "  ·  " + l.Day + "/" + l.Month + (l.Leap ? " nhuận" : "") + " âm lịch", big, 0, 21 * Z, new PointF(Width / 2f, Pad + S(6)), sf);
                time.AddString(now.ToString("HH:mm"), big, 0, 148 * Z, new PointF(Width / 2f, Pad + S(12)), sf);
                foreach (GraphicsPath p in new[] { time, day })
                {
                    for (int i = 5; i > 0; i--)
                        using (Pen s = new Pen(Color.FromArgb(dark ? 9 : 13, dark ? Color.White : Color.Black), i * 2.4f * Z)) { s.LineJoin = LineJoin.Round; g.DrawPath(s, p); }
                }
                t.TranslateTransform(Pad, Pad);
                g.FillPath(t, time);
                using (SolidBrush b = new SolidBrush(dark ? Color.FromArgb(150, 20, 22, 28) : Color.FromArgb(120, 255, 255, 255))) g.FillPath(b, time);
                using (LinearGradientBrush lg = new LinearGradientBrush(new RectangleF(0, Pad, Width, Height), Color.FromArgb(235, 255, 255, 255), Color.FromArgb(60, 255, 255, 255), 65f))
                using (Pen p = new Pen(lg, 1.6f * Z)) { p.LineJoin = LineJoin.Round; g.DrawPath(p, time); }
                using (SolidBrush b = new SolidBrush(dark ? Color.FromArgb(24, 26, 32) : Color.White)) g.FillPath(b, day);
            }
            return full;
        }
    }

    // Thẻ đồng hồ, lịch tháng (kèm âm lịch) và bộ đếm tập trung.
    class ClockCard : Widget
    {
        public const int H = 372;
        // Giữ ngoài đối tượng để phiên tập trung không mất khi widget được dựng lại
        static bool focus;
        DateTime month = DateTime.Today;
        // Bộ đếm
        static int length = 25 * 60;
        static double left = 25 * 60;
        static DateTime? endsAt;
        DateTime today = DateTime.Today;
        int minute = -1;

        public ClockCard(Host h) : base(h, "clock", "Đồng hồ", 300, H) { }

        double Remaining { get { return endsAt == null ? left : Math.Max(0, (endsAt.Value - DateTime.UtcNow).TotalSeconds); } }

        public override void Tick()
        {
            DateTime now = DateTime.Now;
            if (now.Date != today)
            {
                if (month.Year == today.Year && month.Month == today.Month) month = now.Date; // sang tháng mới
                today = now.Date;
            }
            if (endsAt != null && Remaining <= 0)
            {
                endsAt = null; left = length;
                SystemSounds.Exclamation.Play();
                host.Notify("Hết giờ", length >= 20 * 60 ? "Bạn đã tập trung " + length / 60 + " phút. Nghỉ một chút nhé." : "Hết giờ nghỉ, quay lại thôi.");
                Redraw(); return;
            }
            if (now.Minute != minute || (focus && endsAt != null)) Redraw();
        }

        public override void Draw(Graphics g, Rectangle r)
        {
            DateTime now = DateTime.Now;
            minute = now.Minute;
            Lunar l = Lunar.From(now);
            int x = S(20), w = r.Width - S(40);
            T(g, now.ToString("HH:mm"), F(46, true), new Rectangle(x - S(2), S(12), S(140), S(56)), theme.Text);
            T(g, Vi.Day(now) + ", " + now.ToString("dd/MM"), F(13.5f, true), new Rectangle(x + S(130), S(20), w - S(130), S(20)), theme.Text, System.Windows.Forms.TextFormatFlags.Right);
            T(g, l.Day + "/" + l.Month + (l.Leap ? " nhuận " : " ") + l.YearName, F(12), new Rectangle(x + S(120), S(42), w - S(120), S(18)), theme.Dim, System.Windows.Forms.TextFormatFlags.Right);
            // Hai thẻ
            Rectangle track = new Rectangle(x, S(78), w, S(30));
            Glass.FillRound(g, theme.Track, track, track.Height / 2f);
            Tab(g, new Rectangle(x, track.Y, w / 2, track.Height), "Lịch", !focus, delegate { focus = false; });
            Tab(g, new Rectangle(x + w / 2, track.Y, w - w / 2, track.Height), endsAt != null && !focus ? "Tập trung " + Clock(Remaining) : "Tập trung", focus, delegate { focus = true; });
            if (focus) DrawFocus(g, r); else DrawMonth(g, r, now.Date);
        }

        void Tab(Graphics g, Rectangle r, string s, bool on, Action a)
        {
            if (on) Glass.FillRound(g, theme.Dark ? Color.FromArgb(48, 255, 255, 255) : Color.FromArgb(200, 255, 255, 255), Rectangle.Inflate(r, -S(2), -S(2)), (r.Height - S(4)) / 2f);
            T(g, s, F(12, true), r, on ? theme.Text : theme.Dim, System.Windows.Forms.TextFormatFlags.HorizontalCenter);
            Zone1(r, "tab" + (s[0] == 'L' ? "l" : "t"), a);
        }

        static string Clock(double s) { int t = (int)Math.Ceiling(s); return (t / 60).ToString("00") + ":" + (t % 60).ToString("00"); }

        void Chevron(Graphics g, Rectangle r, int dir)
        {
            using (Pen p = new Pen(theme.Text, 1.8f * Z))
            {
                p.StartCap = p.EndCap = LineCap.Round; p.LineJoin = LineJoin.Round;
                float cx = r.X + r.Width / 2f, cy = r.Y + r.Height / 2f, d = 4 * Z;
                g.DrawLines(p, new[] { new PointF(cx - dir * d / 2, cy - d), new PointF(cx + dir * d / 2, cy), new PointF(cx - dir * d / 2, cy + d) });
            }
        }

        void DrawMonth(Graphics g, Rectangle r, DateTime today)
        {
            int x = S(16), w = r.Width - S(32), y = S(118);
            Rectangle prev = new Rectangle(x + w - S(60), y, S(28), S(28)), next = new Rectangle(x + w - S(30), y, S(28), S(28)), name = new Rectangle(x + S(4), y, w - S(70), S(28));
            T(g, "Tháng " + month.Month + ", " + month.Year, F(13.5f, true), name, theme.Text);
            Zone1(name, "today", delegate { month = DateTime.Today; });
            Button(g, prev, "prev", delegate { month = Step(-1); }); Chevron(g, prev, -1);
            Button(g, next, "next", delegate { month = Step(1); }); Chevron(g, next, 1);
            float cw = w / 7f; int top = y + S(32), rh = S(33);
            string[] wd = { "T2", "T3", "T4", "T5", "T6", "T7", "CN" };
            for (int i = 0; i < 7; i++) T(g, wd[i], F(11, true), Rectangle.Round(new RectangleF(x + i * cw, top, cw, S(16))), theme.Dim, System.Windows.Forms.TextFormatFlags.HorizontalCenter);
            DateTime first = new DateTime(month.Year, month.Month, 1);
            int skip = ((int)first.DayOfWeek + 6) % 7, days = DateTime.DaysInMonth(month.Year, month.Month);
            bool six = skip + days > 35;
            if (six) rh = S(28);
            for (int d = 1; d <= days; d++)
            {
                DateTime day = new DateTime(month.Year, month.Month, d);
                int c = skip + d - 1;
                Rectangle cell = Rectangle.Round(new RectangleF(x + c % 7 * cw, top + S(20) + c / 7 * rh, cw, rh));
                bool now = day == today;
                if (now) Glass.FillRound(g, theme.Accent, Rectangle.Inflate(cell, -S(3), -S(1)), S(9));
                Color ink = now ? theme.Back : theme.Text;
                Lunar l = Lunar.From(day);
                T(g, d.ToString(), F(12.5f, c % 7 == 6 || now), new Rectangle(cell.X, cell.Y + S(six ? 1 : 3), cell.Width, S(15)), ink, System.Windows.Forms.TextFormatFlags.HorizontalCenter);
                T(g, l.Day == 1 ? "1/" + l.Month : l.Day.ToString(), F(9), new Rectangle(cell.X, cell.Y + S(six ? 15 : 17), cell.Width, S(11)), now ? theme.Back : l.Day == 1 || l.Day == 15 ? theme.Accent : theme.Dim, System.Windows.Forms.TextFormatFlags.HorizontalCenter);
            }
        }

        DateTime Step(int d)
        {
            DateTime m = new DateTime(month.Year, month.Month, 1);
            return (m.Year <= 1901 && d < 0) || (m.Year >= 2099 && m.Month == 12 && d > 0) ? month : m.AddMonths(d);
        }

        void SetLength(int min) { length = min * 60; left = length; endsAt = null; }

        void DrawFocus(Graphics g, Rectangle r)
        {
            int d = S(136), cx = r.Width / 2, y = S(122);
            Rectangle ring = new Rectangle(cx - d / 2, y, d, d);
            using (Pen p = new Pen(theme.Dark ? Color.FromArgb(38, 255, 255, 255) : Color.FromArgb(28, 0, 0, 0), 8 * Z)) g.DrawEllipse(p, ring);
            float part = (float)(Remaining / length);
            using (Pen p = new Pen(theme.Accent, 8 * Z)) { p.StartCap = p.EndCap = LineCap.Round; if (part > 0.002f) g.DrawArc(p, ring, -90, 360 * part); }
            T(g, Clock(Remaining), F(32, true), new Rectangle(ring.X, ring.Y + d / 2 - S(26), d, S(40)), theme.Text, System.Windows.Forms.TextFormatFlags.HorizontalCenter);
            T(g, endsAt != null ? "đang chạy" : left < length ? "tạm dừng" : "sẵn sàng", F(11.5f), new Rectangle(ring.X, ring.Y + d / 2 + S(14), d, S(16)), theme.Dim, System.Windows.Forms.TextFormatFlags.HorizontalCenter);
            int bw = S(80), by = y + d + S(16);
            int[] opt = { 25, 5, 15 }; string[] name = { "25 phút", "Nghỉ 5", "Nghỉ 15" };
            for (int i = 0; i < 3; i++)
            {
                int m = opt[i];
                Rectangle b = new Rectangle(cx - bw * 3 / 2 - S(4) + i * (bw + S(4)), by, bw, S(28));
                Button(g, b, "len" + i, delegate { SetLength(m); }, length == m * 60);
                T(g, name[i], F(12, true), b, theme.Text, System.Windows.Forms.TextFormatFlags.HorizontalCenter);
            }
            Rectangle go = new Rectangle(cx - S(100), by + S(38), S(120), S(32)), reset = new Rectangle(cx + S(26), by + S(38), S(74), S(32));
            Glass.FillRound(g, theme.Accent, go, go.Height / 2f);
            Zone1(go, "go", delegate
            {
                if (endsAt != null) { left = Remaining; endsAt = null; } else endsAt = DateTime.UtcNow.AddSeconds(left);
            });
            T(g, endsAt != null ? "Tạm dừng" : left < length ? "Tiếp tục" : "Bắt đầu", F(13, true), go, theme.Back, System.Windows.Forms.TextFormatFlags.HorizontalCenter);
            Button(g, reset, "reset", delegate { endsAt = null; left = length; });
            T(g, "Đặt lại", F(12.5f, true), reset, theme.Text, System.Windows.Forms.TextFormatFlags.HorizontalCenter);
        }

        // Dùng cho kiểm thử
        public void ShowFocus(double secondsLeft) { focus = true; endsAt = DateTime.UtcNow.AddSeconds(secondsLeft); }
    }
}

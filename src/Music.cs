using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
using Windows.Foundation;
using Windows.Media.Control;
using Windows.Storage.Streams;
using Session = Windows.Media.Control.GlobalSystemMediaTransportControlsSession;
using Props = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties;
using Rectangle = System.Drawing.Rectangle;
using Point = System.Drawing.Point;

namespace SuperWidgets
{
    class Track
    {
        public string Title = "", Artist = "", App = "";
        public bool Playing, CanSeek;
        public double Length, Position;
        public DateTime At = DateTime.UtcNow;
        public double Now { get { double p = Playing ? Position + (DateTime.UtcNow - At).TotalSeconds : Position; return Math.Max(0, Length > 0 ? Math.Min(Length, p) : p); } }
    }

    // Luồng nền nói chuyện với trình phát nhạc qua Windows (Spotify, trình duyệt, Zing MP3…).
    class Player
    {
        public event Action Changed;
        volatile bool stop;
        readonly AutoResetEvent wake = new AutoResetEvent(false);
        readonly Queue<Action<Session>> todo = new Queue<Action<Session>>();
        readonly object gate = new object();
        Track track; Bitmap art; // chỉ đọc/ghi trong gate

        public void Start() { Thread t = new Thread(Run); t.IsBackground = true; t.SetApartmentState(ApartmentState.MTA); t.Start(); }
        public void Stop() { stop = true; wake.Set(); }

        public Track Current { get { lock (gate) return track; } }
        // Vẽ ảnh bìa trong khoá, vì luồng nền có thể thay ảnh bất cứ lúc nào
        public bool DrawArt(Action<Bitmap> draw) { lock (gate) { if (art == null) return false; draw(art); return true; } }

        void Do(Action<Session> a) { lock (todo) todo.Enqueue(a); wake.Set(); }
        public void Toggle() { Do(delegate(Session s) { Wait(s.TryTogglePlayPauseAsync()); }); }
        public void Next() { Do(delegate(Session s) { Wait(s.TrySkipNextAsync()); }); }
        public void Previous() { Do(delegate(Session s) { Wait(s.TrySkipPreviousAsync()); }); }
        public void Seek(double sec) { long t = (long)(sec * TimeSpan.TicksPerSecond); Do(delegate(Session s) { Wait(s.TryChangePlaybackPositionAsync(t)); }); }

        static T Wait<T>(IAsyncOperation<T> op)
        {
            for (int i = 0; i < 300 && op.Status == AsyncStatus.Started; i++) Thread.Sleep(10);
            if (op.Status == AsyncStatus.Started) { op.Cancel(); throw new TimeoutException(); }
            return op.GetResults();
        }

        void Run()
        {
            GlobalSystemMediaTransportControlsSessionManager man = null;
            string seen = null; int again = 0;
            while (!stop)
            {
                try
                {
                    if (man == null) man = Wait(GlobalSystemMediaTransportControlsSessionManager.RequestAsync());
                    Session s = man.GetCurrentSession();
                    Action<Session>[] jobs; lock (todo) { jobs = todo.ToArray(); todo.Clear(); }
                    if (s == null) { if (seen != null) { seen = null; lock (gate) { track = null; Swap(null); } Fire(); } }
                    else
                    {
                        foreach (Action<Session> j in jobs) j(s);
                        if (jobs.Length > 0) Thread.Sleep(150);
                        Track t = Read(s);
                        Props p = Wait(s.TryGetMediaPropertiesAsync());
                        if (p == null) { wake.WaitOne(1000); continue; }
                        t.Title = p.Title ?? ""; t.Artist = string.IsNullOrEmpty(p.Artist) ? p.AlbumArtist ?? "" : p.Artist;
                        string key = t.Title + "\n" + t.Artist + "\n" + t.App;
                        if (key != seen) { seen = key; again = 3; }
                        Bitmap b = null; bool load = again > 0;
                        if (load) { again--; b = Load(p.Thumbnail); } // ảnh bìa thường tới trễ hơn tên bài nên thử vài lần
                        lock (gate) { track = t; if (load && (b != null || again == 2)) Swap(b); }
                        Fire();
                    }
                }
                catch (COMException) { man = null; }                 // trình phát vừa đóng
                catch (TimeoutException) { }
                catch (InvalidCastException) { man = null; }
                catch (UnauthorizedAccessException) { }
                catch (OperationCanceledException) { }
                catch (IOException) { }
                catch (Exception) { man = null; } // trình phát của bên thứ ba có thể trả lỗi bất kỳ; luồng này không được làm sập app
                wake.WaitOne(1000);
            }
            lock (gate) Swap(null);
        }

        void Swap(Bitmap b) { if (art != null) art.Dispose(); art = b; }
        void Fire() { Action c = Changed; if (c != null && !stop) c(); }

        static Track Read(Session s)
        {
            Track t = new Track();
            var tl = s.GetTimelineProperties(); var info = s.GetPlaybackInfo();
            t.Playing = info.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing;
            t.CanSeek = info.Controls.IsPlaybackPositionEnabled;
            t.Length = (tl.EndTime - tl.StartTime).TotalSeconds;
            t.Position = (tl.Position - tl.StartTime).TotalSeconds;
            if (tl.LastUpdatedTime.Year > 2000) t.At = tl.LastUpdatedTime.UtcDateTime;
            t.App = AppName(s.SourceAppUserModelId ?? "");
            return t;
        }

        static string AppName(string id)
        {
            string l = id.ToLowerInvariant();
            string[,] known = { { "spotify", "Spotify" }, { "chrome", "Chrome" }, { "msedge", "Edge" }, { "firefox", "Firefox" }, { "brave", "Brave" }, { "zing", "Zing MP3" }, { "vlc", "VLC" }, { "zune", "Media Player" }, { "applemusic", "Apple Music" } };
            for (int i = 0; i < known.GetLength(0); i++) if (l.Contains(known[i, 0])) return known[i, 1];
            return id.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? id.Substring(0, id.Length - 4) : "";
        }

        static Bitmap Load(IRandomAccessStreamReference r)
        {
            if (r == null) return null;
            try
            {
                using (IRandomAccessStreamWithContentType s = Wait(r.OpenReadAsync()))
                using (DataReader n = new DataReader(s.GetInputStreamAt(0)))
                {
                    if (s.Size == 0 || s.Size > 20000000) return null;
                    byte[] raw = new byte[Wait(n.LoadAsync((uint)s.Size))];
                    n.ReadBytes(raw);
                    using (MemoryStream m = new MemoryStream(raw))
                    using (Image i = Image.FromStream(m))
                    {
                        // Cắt vuông ở giữa, thu về cỡ vừa đủ
                        int side = Math.Min(i.Width, i.Height);
                        Bitmap b = new Bitmap(200, 200);
                        using (Graphics g = Graphics.FromImage(b))
                        {
                            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                            g.DrawImage(i, new Rectangle(0, 0, 200, 200), new Rectangle((i.Width - side) / 2, (i.Height - side) / 2, side, side), GraphicsUnit.Pixel);
                        }
                        return b;
                    }
                }
            }
            catch (ArgumentException) { return null; }
        }
    }

    class MusicCard : Widget
    {
        public const int H = 158;
        readonly Player player = new Player();
        double dragTo = -1;

        public MusicCard(Host h) : base(h, "music", "Nhạc", 300, H) { }
        public override void Start()
        {
            player.Changed += delegate { if (IsHandleCreated && !IsDisposed) try { BeginInvoke((Action)Redraw); } catch (InvalidOperationException) { } };
            player.Start();
        }
        public override void Stop() { player.Stop(); }
        public bool Ready { get { return player.Current != null; } }

        static string Clock(double s) { int t = (int)s; return t >= 3600 ? t / 3600 + ":" + (t / 60 % 60).ToString("00") + ":" + (t % 60).ToString("00") : t / 60 + ":" + (t % 60).ToString("00"); }

        public override void Draw(Graphics g, Rectangle r)
        {
            Track t = player.Current;
            int x = S(16), a = S(76), w = r.Width - S(32), tx = x + a + S(12), tw = r.Width - tx - S(16);
            Rectangle pic = new Rectangle(x, S(16), a, a);
            bool has = player.DrawArt(delegate(Bitmap b)
            {
                using (GraphicsPath p = Glass.Round(pic, S(14)))
                using (TextureBrush tb = new TextureBrush(b, WrapMode.Clamp)) { tb.TranslateTransform(pic.X, pic.Y); tb.ScaleTransform(a / 200f, a / 200f); g.FillPath(tb, p); }
            });
            if (!has)
            {
                Glass.FillRound(g, theme.Track, pic, S(14));
                using (SolidBrush b = new SolidBrush(theme.Dim))
                using (Pen p = new Pen(theme.Dim, 2.4f * Z))
                {
                    float cx = pic.X + a / 2f, cy = pic.Y + a / 2f;
                    g.FillEllipse(b, cx - 13 * Z, cy + 6 * Z, 10 * Z, 8 * Z); g.FillEllipse(b, cx + 5 * Z, cy + 2 * Z, 10 * Z, 8 * Z);
                    g.DrawLines(p, new[] { new PointF(cx - 4 * Z, cy + 10 * Z), new PointF(cx - 4 * Z, cy - 12 * Z), new PointF(cx + 14 * Z, cy - 16 * Z), new PointF(cx + 14 * Z, cy + 6 * Z) });
                }
            }
            if (t == null)
            {
                T(g, "Chưa phát gì", F(14, true), new Rectangle(tx, S(30), tw, S(22)), theme.Text);
                T(g, "Mở nhạc ở app bất kỳ", F(12), new Rectangle(tx, S(54), tw, S(18)), theme.Dim);
            }
            else
            {
                Wrap(g, t.Title, F(14, true), new Rectangle(tx, S(14), tw, S(40)), theme.Text, false);
                T(g, t.Artist, F(12), new Rectangle(tx, S(55), tw, S(17)), theme.Dim);
                T(g, t.App, F(11), new Rectangle(tx, S(74), tw, S(16)), theme.Dim);
            }
            // Thanh thời gian
            double len = t == null ? 0 : t.Length, now = dragTo >= 0 ? dragTo : t == null ? 0 : t.Now;
            Rectangle bar = new Rectangle(x, S(104), w, S(5));
            Bar(g, bar, len > 0 ? now / len : 0, theme.Accent);
            T(g, len > 0 ? Clock(now) : "", F(11), new Rectangle(x, S(113), S(60), S(16)), theme.Dim);
            T(g, len > 0 ? Clock(len) : "", F(11), new Rectangle(x + w - S(60), S(113), S(60), S(16)), theme.Dim, TextFormatFlags.Right);
            if (t != null && t.CanSeek && len > 0) ZoneAt(Rectangle.Inflate(bar, 0, S(7)), "seek", delegate(Point p) { dragTo = Math.Max(0, Math.Min(1, p.X / (double)w)) * len; });
            // Nút
            int cx2 = r.Width / 2, by = S(114), s = S(34);
            Rectangle prev = new Rectangle(cx2 - s / 2 - S(46), by, s, s), play = new Rectangle(cx2 - s / 2, by, s, s), next = new Rectangle(cx2 - s / 2 + S(46), by, s, s);
            if (t != null) { Button(g, prev, "prev", player.Previous); Button(g, play, "play", player.Toggle); Button(g, next, "next", player.Next); }
            Color ink = t == null ? Color.FromArgb(110, theme.Dim) : theme.Text;
            using (SolidBrush b = new SolidBrush(ink))
            {
                Skip(g, b, prev, -1); Skip(g, b, next, 1);
                float px = play.X + s / 2f, py = play.Y + s / 2f;
                if (t != null && t.Playing) { Glass.FillRound(g, ink, new RectangleF(px - 6 * Z, py - 7 * Z, 4.4f * Z, 14 * Z), 1.6f * Z); Glass.FillRound(g, ink, new RectangleF(px + 1.6f * Z, py - 7 * Z, 4.4f * Z, 14 * Z), 1.6f * Z); }
                else g.FillPolygon(b, new[] { new PointF(px - 5 * Z, py - 8 * Z), new PointF(px + 8 * Z, py), new PointF(px - 5 * Z, py + 8 * Z) });
            }
        }

        void Skip(Graphics g, Brush b, Rectangle r, int d)
        {
            float x = r.X + r.Width / 2f, y = r.Y + r.Height / 2f, h = 5.5f * Z;
            g.FillPolygon(b, new[] { new PointF(x - d * 7 * Z, y - h), new PointF(x, y), new PointF(x - d * 7 * Z, y + h) });
            g.FillPolygon(b, new[] { new PointF(x, y - h), new PointF(x + d * 7 * Z, y), new PointF(x, y + h) });
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            if (dragTo >= 0) { player.Seek(dragTo); Track t = player.Current; if (t != null) { t.Position = dragTo; t.At = DateTime.UtcNow; } dragTo = -1; }
            base.OnMouseUp(e);
        }
    }
}

using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using Windows.Foundation;
using Windows.Media.Control;
using Windows.Storage.Streams;
using Session = Windows.Media.Control.GlobalSystemMediaTransportControlsSession;
using Props = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties;
using Point = System.Windows.Point;
using Path = System.Windows.Shapes.Path;

namespace SuperWidgets
{
    class Track
    {
        public string Title = "", Artist = "", App = "";
        public bool Playing, CanSeek;
        public double Length, Position, Start;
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
        Track track; BitmapSource art; // ảnh đã đóng băng nên luồng nào đọc cũng được

        public void Start() { Thread t = new Thread(Run); t.IsBackground = true; t.SetApartmentState(ApartmentState.MTA); t.Start(); }
        public void Stop() { stop = true; wake.Set(); }

        public Track Current { get { lock (gate) return track; } }
        public BitmapSource Art { get { lock (gate) return art; } }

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
                    if (s == null) { if (seen != null) { seen = null; lock (gate) { track = null; art = null; } Fire(); } }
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
                        BitmapSource b = null; bool load = again > 0;
                        if (load) { again--; b = Load(p.Thumbnail); } // ảnh bìa thường tới trễ hơn tên bài nên thử vài lần
                        lock (gate) { track = t; if (load && (b != null || again == 2)) art = b; }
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
        }

        void Fire() { Action c = Changed; if (c != null && !stop) c(); }

        static Track Read(Session s)
        {
            Track t = new Track();
            var tl = s.GetTimelineProperties(); var info = s.GetPlaybackInfo();
            t.Playing = info.PlaybackStatus == GlobalSystemMediaTransportControlsSessionPlaybackStatus.Playing;
            t.CanSeek = info.Controls.IsPlaybackPositionEnabled;
            t.Length = (tl.EndTime - tl.StartTime).TotalSeconds;
            t.Start = tl.StartTime.TotalSeconds;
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

        static BitmapSource lastArt; static int lastSum;
        static BitmapSource Load(IRandomAccessStreamReference r)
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
                    // Cùng một ảnh thì trả lại đối tượng cũ, để giao diện không chuyển cảnh lặp lại
                    int sum = raw.Length; for (int i = 0; i < raw.Length; i += 7) sum = sum * 31 + raw[i];
                    if (lastArt != null && sum == lastSum) return lastArt;
                    BitmapImage b = new BitmapImage();
                    b.BeginInit(); b.CacheOption = BitmapCacheOption.OnLoad; b.DecodePixelWidth = 260; b.StreamSource = new MemoryStream(raw); b.EndInit(); b.Freeze();
                    lastArt = b; lastSum = sum;
                    return b;
                }
            }
            catch (NotSupportedException) { return null; } // định dạng ảnh lạ
            catch (ArgumentException) { return null; }
        }
    }

    class MusicCard : Widget
    {
        readonly Player player;
        readonly Grid art = new Grid(), title = new Grid(); readonly Rectangle aura = new Rectangle(); readonly SolidColorBrush mood = new SolidColorBrush(Colors.Transparent);
        readonly TextBlock artist, app, now, total; readonly Meter bar; readonly Path play, pause; readonly Grid buttons = new Grid();
        BitmapSource shown; string song; bool playing; double seek = -1; DateTime seekAt, toggled;

        public MusicCard(Host h) : base(h, "music", 300, 164, 34)
        {
            player = h.Player;
            // Màu chủ đạo của ảnh bìa toả nhẹ vào kính
            aura.IsHitTestVisible = false; aura.RadiusX = aura.RadiusY = 34; aura.Fill = mood; aura.Opacity = 0.34;
            aura.OpacityMask = new RadialGradientBrush(Colors.Black, Color.FromArgb(0, 0, 0, 0)) { Center = new Point(0.18, 0.35), GradientOrigin = new Point(0.18, 0.35), RadiusX = 0.85, RadiusY = 1.2 };
            Root.Children.Add(aura);
            Ui.At(Root, art, 16, 16, 78, 78); Ui.At(Root, title, 106, 14, 178, 42); title.ClipToBounds = true;
            artist = Ui.At(Root, Ui.Text("", 12.5, false, Pal.Dim), 106, 56, 178, 18); app = Ui.At(Root, Ui.Text("", 11, false, Pal.Dim), 106, 75, 178, 16);
            bar = Ui.At(Root, new Meter(Pal.Track, Pal.Accent, 268, 5, true), 16, 97, 268, 22);
            now = Ui.At(Root, Ui.Text("", 11, false, Pal.Dim), 16, 119, 60, 16); total = Ui.At(Root, Ui.Text("", 11, false, Pal.Dim), 224, 119, 60, 16); total.TextAlignment = TextAlignment.Right;
            bar.Drag = delegate(double v, bool done) { Track t = player.Current; if (t == null || !t.CanSeek || t.Length <= 0) return; seek = v * t.Length; seekAt = DateTime.UtcNow; now.Text = Clock(seek); if (done) player.Seek(t.Start + seek); };
            Ui.At(Root, buttons, 78, 117, 144, 42);
            const string tri = "M0,0 L8,5.5 L0,11 Z M8,0 L16,5.5 L8,11 Z", irt = "M16,0 L8,5.5 L16,11 Z M8,0 L0,5.5 L8,11 Z";
            Tap a = Ui.At(buttons, new Tap(Pal.Fill, 19, 0), 4, 2, 38, 38); a.Children.Add(Ui.Icon(irt, Pal.Text, 0)); a.Click += player.Previous;
            Tap b = Ui.At(buttons, new Tap(Pal.Fill, 19, 0.6), 53, 2, 38, 38); play = Ui.Icon("M0,0 L13,8 L0,16 Z", Pal.Text, 0); play.Margin = new Thickness(3, 0, 0, 0); pause = Ui.Icon("M0,0 H4.6 V15 H0 Z M8.6,0 H13.2 V15 H8.6 Z", Pal.Text, 0); b.Children.Add(play); b.Children.Add(pause); pause.Opacity = 0;
            b.Click += delegate { playing = !playing; toggled = DateTime.UtcNow; Morph(); player.Toggle(); }; // phản hồi ngay, trình phát xác nhận sau
            Tap c = Ui.At(buttons, new Tap(Pal.Fill, 19, 0), 102, 2, 38, 38); c.Children.Add(Ui.Icon(tri, Pal.Text, 0)); c.Click += player.Next;
            Cover(null); SetSong("Chưa phát gì"); artist.Text = "Mở nhạc ở app bất kỳ"; buttons.Opacity = 0.35; buttons.IsEnabled = false;
        }

        public override void Start() { player.Changed += Poke; Sync(); }
        void Poke() { Dispatcher.BeginInvoke((Action)Sync); }
        public override void Stop() { player.Changed -= Poke; }
        public override void Tick() { Progress(); }

        public static string Clock(double s) { int t = (int)s; return t >= 3600 ? t / 3600 + ":" + (t / 60 % 60).ToString("00") + ":" + (t % 60).ToString("00") : t / 60 + ":" + (t % 60).ToString("00"); }

        void SetSong(string s)
        {
            if (s == song) return;
            song = s;
            TextBlock t = Ui.Text(s, 14.5, true, Pal.Text); t.TextWrapping = TextWrapping.Wrap; t.LineHeight = 19; t.LineStackingStrategy = LineStackingStrategy.BlockLineHeight; t.MaxHeight = 38; t.VerticalAlignment = VerticalAlignment.Top; t.Margin = new Thickness(0, 2, 0, 0);
            Ui.Swap(title, t, 0, 16);
        }

        void Cover(BitmapSource b)
        {
            Border f = new Border(); f.CornerRadius = new CornerRadius(17); f.IsHitTestVisible = true;
            if (b != null) { ImageBrush i = new ImageBrush(b); i.Stretch = Stretch.UniformToFill; RenderOptions.SetBitmapScalingMode(f, BitmapScalingMode.HighQuality); f.Background = i; }
            else { f.Background = Pal.Fill; f.Child = Ui.Icon("M5,17 V3 L19,0 V14 M5,17 A3.4,2.8 0 1 1 5,16.9 M19,14 A3.4,2.8 0 1 1 19,13.9", Pal.Dim, 2.2); }
            Ui.Swap(art, f, 0, 0);
            Color to = b == null ? Colors.Transparent : Mood(b);
            mood.BeginAnimation(SolidColorBrush.ColorProperty, new System.Windows.Media.Animation.ColorAnimation(to, TimeSpan.FromSeconds(0.7)));
        }

        // Màu trung bình, ưu tiên điểm ảnh rực
        static Color Mood(BitmapSource b)
        {
            FormatConvertedBitmap f = new FormatConvertedBitmap(b, PixelFormats.Bgr32, null, 0); int w = f.PixelWidth, h = f.PixelHeight; byte[] p = new byte[w * h * 4]; f.CopyPixels(p, w * 4, 0);
            double r = 0, g = 0, l = 0, n = 0;
            for (int i = 0; i < p.Length; i += 28) { int mx = Math.Max(p[i], Math.Max(p[i + 1], p[i + 2])), mn = Math.Min(p[i], Math.Min(p[i + 1], p[i + 2])); double k = 1 + (mx - mn) * 0.2; l += p[i] * k; g += p[i + 1] * k; r += p[i + 2] * k; n += k; }
            return Color.FromRgb((byte)(r / n), (byte)(g / n), (byte)(l / n));
        }

        void Morph() { Ui.Fade(play, playing ? 0 : 1, 0.18); Ui.Fade(pause, playing ? 1 : 0, 0.18); }

        void Sync()
        {
            if (Leaving) return;
            Track t = player.Current; BitmapSource a = player.Art;
            if (a != shown) { shown = a; Cover(a); }
            SetSong(t == null ? "Chưa phát gì" : t.Title); artist.Text = t == null ? "Mở nhạc ở app bất kỳ" : t.Artist; app.Text = t == null ? "" : t.App;
            if (buttons.IsEnabled != (t != null)) { buttons.IsEnabled = t != null; Ui.Fade(buttons, t != null ? 1 : 0.35, 0.25); }
            bool p = t != null && t.Playing;
            if (p != playing && (DateTime.UtcNow - toggled).TotalSeconds > 1.5) { playing = p; Morph(); }
            Progress();
        }

        void Progress()
        {
            Track t = player.Current;
            if (bar.Held) return;
            double len = t == null ? 0 : t.Length, at = t == null ? 0 : t.Now;
            if (seek >= 0 && (DateTime.UtcNow - seekAt).TotalSeconds < 1.5) at = seek; else seek = -1; // vừa tua: đợi trình phát báo lại
            bar.IsEnabled = t != null && t.CanSeek && len > 0;
            bar.Set(len > 0 ? at / len : 0); now.Text = len > 0 ? Clock(at) : ""; total.Text = len > 0 ? Clock(len) : "";
        }
    }
}

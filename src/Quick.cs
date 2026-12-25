using System;
using System.Collections.Generic;
using System.Net.NetworkInformation;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using Microsoft.Win32;
using Windows.Devices.Radios;
using Windows.Foundation;
using Forms = System.Windows.Forms;
using Path = System.Windows.Shapes.Path;
using Rectangle = System.Drawing.Rectangle;

namespace SuperWidgets
{
    // Bật tắt Wi-Fi và Bluetooth qua Windows. Mọi hàm ở đây có thể chờ lâu nên chỉ gọi ở luồng nền.
    static class Radios
    {
        static T Wait<T>(IAsyncOperation<T> op)
        {
            for (int i = 0; i < 500 && op.Status == AsyncStatus.Started; i++) Thread.Sleep(10);
            if (op.Status == AsyncStatus.Started) { op.Cancel(); throw new TimeoutException(); }
            return op.GetResults();
        }
        static IEnumerable<Radio> Of(RadioKind k) { foreach (Radio r in Wait(Radio.GetRadiosAsync())) if (r.Kind == k) yield return r; }
        // null = máy không có hoặc không đọc được
        public static bool? Read(RadioKind k)
        {
            try { bool? on = null; foreach (Radio r in Of(k)) if (r.State != RadioState.Unknown) on = on == true || r.State == RadioState.On; return on; }
            catch (Exception) { return null; } // trình điều khiển của hãng thứ ba có thể trả lỗi bất kỳ
        }
        public static bool Set(RadioKind k, bool on)
        {
            try
            {
                if (Wait(Radio.RequestAccessAsync()) != RadioAccessStatus.Allowed) return false;
                bool ok = false; foreach (Radio r in Of(k)) ok |= Wait(r.SetStateAsync(on ? RadioState.On : RadioState.Off)) == RadioAccessStatus.Allowed; return ok;
            }
            catch (Exception) { return false; }
        }
    }

    // Độ sáng: chỉnh thẳng đèn nền nếu màn hình cho phép (DDC/CI), không thì phủ một lớp tối trong suốt lên màn hình chính.
    static class Bright
    {
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Physical { public IntPtr H; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Name; }
        [DllImport("user32")] static extern IntPtr MonitorFromPoint(long p, uint f);
        [DllImport("dxva2")] static extern bool GetNumberOfPhysicalMonitorsFromHMONITOR(IntPtr m, out uint n);
        [DllImport("dxva2", CharSet = CharSet.Unicode)] static extern bool GetPhysicalMonitorsFromHMONITOR(IntPtr m, uint n, [Out] Physical[] a);
        [DllImport("dxva2")] static extern bool GetMonitorBrightness(IntPtr h, out uint min, out uint now, out uint max);
        [DllImport("dxva2")] static extern bool SetMonitorBrightness(IntPtr h, uint v);
        [DllImport("dxva2")] static extern bool DestroyPhysicalMonitors(uint n, Physical[] a);

        static readonly object gate = new object();
        // set < 0 thì chỉ đọc. Trả về mức hiện tại 0..1, hoặc -1 nếu màn hình không hỗ trợ
        static double Hardware(double set)
        {
            lock (gate)
            {
                uint n, min, now, max; IntPtr m = MonitorFromPoint(0, 1);
                if (!GetNumberOfPhysicalMonitorsFromHMONITOR(m, out n) || n == 0) return -1;
                Physical[] a = new Physical[n]; if (!GetPhysicalMonitorsFromHMONITOR(m, n, a)) return -1;
                try
                {
                    if (!GetMonitorBrightness(a[0].H, out min, out now, out max) || max <= min) return -1;
                    if (set >= 0) { now = min + (uint)Math.Round((max - min) * set); if (!SetMonitorBrightness(a[0].H, now)) return -1; }
                    return (now - min) / (double)(max - min);
                }
                finally { DestroyPhysicalMonitors(n, a); }
            }
        }
        public static double Read() { return Hardware(-1); }

        // Kéo thanh trượt gửi nhiều giá trị liên tục, màn hình thì chậm: chỉ gửi giá trị mới nhất
        static double want = -1; static bool busy;
        public static void Send(double v)
        {
            lock (typeof(Bright)) { want = v; if (busy) return; busy = true; }
            ThreadPool.QueueUserWorkItem(delegate
            {
                while (true)
                {
                    double x; lock (typeof(Bright)) { x = want; want = -1; if (x < 0) { busy = false; return; } }
                    Hardware(x);
                }
            });
        }

        // ---------- Lớp phủ ----------

        const double Floor = 0.25; // tối mấy cũng còn nhìn thấy để chỉnh lại
        static Shade shade; static double level = 1;
        public static double Level { get { return (level - Floor) / (1 - Floor); } }
        public static void Dim(double v)
        {
            level = Floor + (1 - Floor) * Math.Max(0, Math.Min(1, v));
            if (level > 0.995) { level = 1; Clear(); return; }
            if (shade == null) { shade = new Shade(); shade.Show(); }
            shade.Opacity = 1 - level;
        }
        public static void Clear() { level = 1; if (shade != null) { shade.Close(); shade = null; } }

        // Dùng Form chứ không dùng cửa sổ WPF: chỉ kiểu này mới tự loại mình khỏi ảnh chụp màn hình được
        class Shade : Forms.Form
        {
            [DllImport("user32")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
            [DllImport("user32")] static extern bool SetWindowDisplayAffinity(IntPtr h, uint a);
            readonly Forms.Timer top = new Forms.Timer();
            public Shade()
            {
                FormBorderStyle = Forms.FormBorderStyle.None; StartPosition = Forms.FormStartPosition.Manual; Bounds = Forms.Screen.PrimaryScreen.Bounds; BackColor = System.Drawing.Color.Black; Opacity = 0; ShowInTaskbar = false; Text = "SuperWidgets shade";
                top.Interval = 300; top.Tick += delegate { Cover(); }; // cửa sổ mở sau cũng nằm dưới lớp phủ
            }
            protected override bool ShowWithoutActivation { get { return true; } }
            protected override Forms.CreateParams CreateParams { get { Forms.CreateParams c = base.CreateParams; c.ExStyle |= 0x80000 | 0x20 | 0x80 | 0x8 | 0x08000000; return c; } } // xuyên chuột, không lên Alt+Tab, không giành bàn phím
            protected override void OnHandleCreated(EventArgs e) { base.OnHandleCreated(e); SetWindowDisplayAffinity(Handle, 0x11); }
            protected override void OnShown(EventArgs e) { base.OnShown(e); Cover(); top.Start(); }
            protected override void Dispose(bool all) { if (all) top.Dispose(); base.Dispose(all); }
            void Cover() { Rectangle b = Forms.Screen.PrimaryScreen.Bounds; SetWindowPos(Handle, new IntPtr(-1), b.X, b.Y, b.Width, b.Height, 0x10); }
        }
    }

    // Sáng/tối của Windows
    static class Theme
    {
        const string Key = @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr h, int m, IntPtr w, string l, uint f, uint ms, out IntPtr r);
        public static bool Dark { get { using (RegistryKey k = Registry.CurrentUser.OpenSubKey(Key)) return k != null && k.GetValue("AppsUseLightTheme") is int && (int)k.GetValue("AppsUseLightTheme") == 0; } }
        public static void Set(bool dark)
        {
            using (RegistryKey k = Registry.CurrentUser.CreateSubKey(Key))
            {
                // Nhiều máy để app sáng nhưng taskbar tối: nhớ lại để lúc tắt chế độ tối trả đúng như cũ
                object bar = k.GetValue("SystemUsesLightTheme"); string old = Config.Get("lightbar", "");
                if (dark) Config.Set("lightbar", bar is int && (int)bar == 0 ? "0" : "1");
                k.SetValue("AppsUseLightTheme", dark ? 0 : 1, RegistryValueKind.DWord);
                if (dark || old.Length > 0) k.SetValue("SystemUsesLightTheme", dark || old == "0" ? 0 : 1, RegistryValueKind.DWord);
            }
            ThreadPool.QueueUserWorkItem(delegate { IntPtr r; SendMessageTimeoutW(new IntPtr(0xFFFF), 0x1A, IntPtr.Zero, "ImmersiveColorSet", 2, 1000, out r); });
        }
    }

    // Ô bật tắt: sáng màu nhấn khi bật, mũi tên bên phải mở trang chi tiết của Windows
    class Tile : Tap
    {
        readonly Palette pal; readonly Border lit = new Border(); readonly Path icon, arrow; readonly TextBlock name, state; bool on;
        public Tile(Palette pal, string icon, string name, Action more) : base(pal.Fill, 20, 0.85)
        {
            this.pal = pal; lit.CornerRadius = new CornerRadius(20); lit.Background = pal.Accent; lit.Opacity = 0; lit.IsHitTestVisible = false; Children.Add(lit);
            this.icon = Ui.Icon(icon, pal.Text, 1.8); Grid box = Ui.At(this, new Grid(), 12, 0, 24, 58); box.IsHitTestVisible = false; box.Children.Add(this.icon);
            double w = more == null ? 92 : 72;
            this.name = Ui.At(this, Ui.Text(name, 13, true, pal.Text), 44, 11, w, 19); state = Ui.At(this, Ui.Text("", 11, false, pal.Dim), 44, 29, w, 17);
            if (more == null) return;
            Tap m = Ui.At(this, new Tap(pal.Track, 13, 0), 116, 14, 26, 30); arrow = Ui.Icon("M0,0 L4.5,4.5 L0,9", pal.Text, 1.7); m.Children.Add(arrow); m.Click += more;
        }
        public void Say(string s) { state.Text = s; }
        public int Turn;      // tăng mỗi lần bấm và mỗi lần xong, để bỏ kết quả đọc đã cũ
        public bool Busy; bool can;
        // Không bật tắt được thì chỉ mờ phần chữ, mũi tên vẫn bấm được
        public bool Can { get { return can; } set { can = value; icon.Opacity = name.Opacity = state.Opacity = can ? 1 : 0.5; } }
        public bool On
        {
            get { return on; }
            set
            {
                if (on == value) return; on = value; Ui.Fade(lit, on ? 1 : 0, 0.2);
                Brush b = on ? pal.OnAccent : pal.Text; icon.Stroke = b; name.Foreground = b; state.Foreground = on ? pal.OnAccent : pal.Dim; if (arrow != null) arrow.Stroke = b;
            }
        }
    }

    // Khay cài đặt nhanh, mở từ dock
    class QuickPanel : GlassPopup
    {
        const double W = 336, H0 = 320;
        readonly Host host; readonly DispatcherTimer tick = new DispatcherTimer();
        readonly Tile wifi, tooth, dark; readonly Meter vol, sun; readonly TextBlock volText, sunText, sunName; readonly Path speaker;
        bool hardware; int reading; bool? speakerMute;

        public QuickPanel(Host h) : base(W, H0, 30)
        {
            host = h; ToneMode = "dark"; MinTint = 0.72;
            wifi = Ui.At(Root, new Tile(Pal, "M0,4.5 A11,11 0 0 1 16,4.5 M3,8 A7,7 0 0 1 13,8 M6,11.3 A3,3 0 0 1 10,11.3 M8,14 V14.1", "Wi-Fi", delegate { Go("ms-availablenetworks:"); }), 16, 16, 148, 58);
            tooth = Ui.At(Root, new Tile(Pal, "M0,4 L8,12 L4,16 V0 L8,4 L0,12", "Bluetooth", delegate { Go("ms-settings:bluetooth"); }), 172, 16, 148, 58);
            dark = Ui.At(Root, new Tile(Pal, "M14,9.5 A7,7 0 1 1 6.5,1 A5.6,5.6 0 0 0 14,9.5 Z", "Chế độ tối", null), 16, 82, 148, 58);
            Tile snip = Ui.At(Root, new Tile(Pal, "M0,4 V0 H4 M11,0 H15 V4 M15,10 V14 H11 M4,14 H0 V10 M5,7 H10 M7.5,4.5 V9.5", "Chụp màn hình", null), 172, 82, 148, 58); snip.Say("Chọn vùng");
            wifi.Say("Đang đọc…"); tooth.Say("Đang đọc…"); wifi.Can = tooth.Can = false;
            wifi.Click += delegate { Flip(wifi, RadioKind.WiFi); }; tooth.Click += delegate { Flip(tooth, RadioKind.Bluetooth); };
            dark.On = Theme.Dark; dark.Say(dark.On ? "Đang bật" : "Đang tắt");
            dark.Click += delegate { dark.On = !dark.On; dark.Say(dark.On ? "Đang bật" : "Đang tắt"); Theme.Set(dark.On); };
            snip.Click += delegate { Go("ms-screenclip:"); };

            Ui.At(Root, Ui.Text("Âm lượng", 12, true, Pal.Dim), 20, 150, 200, 18); volText = Ui.At(Root, Ui.Text("", 12, true, Pal.Text), 256, 150, 60, 18); volText.TextAlignment = TextAlignment.Right;
            Tap mute = Ui.At(Root, new Tap(Pal.Fill, 15, 0), 14, 168, 32, 30); speaker = Ui.Icon("M0,0", Pal.Text, 1.6); speaker.Width = 17; speaker.Height = 15; mute.Children.Add(speaker);
            mute.Click += delegate { float v; bool m; if (Volume.Read(out v, out m)) Volume.Mute(!m); Sound(); };
            vol = Ui.At(Root, new Meter(Pal.Track, Pal.Accent, 262, 8, true), 54, 172, 262, 22);
            vol.Drag = delegate(double v, bool done) { Volume.Set((float)v); volText.Text = (v * 100).ToString("0"); };
            MouseWheelEventHandler wheel = delegate(object s, MouseWheelEventArgs e) { e.Handled = true; float v; bool m; if (Volume.Read(out v, out m)) Volume.Set(v + Math.Sign(e.Delta) * 0.02f); Sound(); };
            vol.MouseWheel += wheel; mute.MouseWheel += wheel;

            sunName = Ui.At(Root, Ui.Text("Độ sáng", 12, true, Pal.Dim), 20, 204, 220, 18); sunText = Ui.At(Root, Ui.Text("", 12, true, Pal.Text), 256, 204, 60, 18); sunText.TextAlignment = TextAlignment.Right;
            Grid sb = Ui.At(Root, new Grid(), 14, 222, 32, 30); sb.Children.Add(Ui.Icon("M8,4.6 A3.4,3.4 0 1 1 7.99,4.6 M8,0 V1.6 M8,14.4 V16 M0,8 H1.6 M14.4,8 H16 M2.3,2.3 L3.4,3.4 M12.6,12.6 L13.7,13.7 M13.7,2.3 L12.6,3.4 M3.4,12.6 L2.3,13.7", Pal.Text, 1.6));
            sun = Ui.At(Root, new Meter(Pal.Track, Pal.Accent, 262, 8, true), 54, 226, 262, 22); sun.IsEnabled = false;
            sun.Drag = delegate(double v, bool done) { if (hardware) Bright.Send(v); else Bright.Dim(v); sunText.Text = (v * 100).ToString("0"); };

            Foot(16, "Thông báo", delegate { Dock.Notices(); }); Foot(120, "Icon khay", Taskbar.Hidden ? Taskbar.Peek : (Action)null); Foot(224, "Cài đặt", delegate { Launch.Run("ms-settings:"); });
            tick.Interval = TimeSpan.FromMilliseconds(250); int n = 0; tick.Tick += delegate { Sound(); if (++n % 8 == 0) Radio(); };
            Sound(); Radio();
            ThreadPool.QueueUserWorkItem(delegate { double b = Bright.Read(); for (int i = 0; b < 0 && i < 2; i++) { Thread.Sleep(80); b = Bright.Read(); } Dispatcher.BeginInvoke((Action)delegate { hardware = b >= 0; if (hardware) Bright.Clear(); /* lớp phủ còn sót từ lần trước */ else { sunName.Text = "Độ sáng (lớp phủ tối)"; b = Bright.Level; } sun.IsEnabled = true; sun.Set(b); sunText.Text = (b * 100).ToString("0"); }); });
            tick.Start(); Closed += delegate { tick.Stop(); };
        }

        void Foot(double x, string s, Action a)
        {
            Tap t = Ui.At(Root, new Tap(Pal.Fill, 16, 0.8), x, 268, 96, 34); TextBlock l = Ui.Text(s, 12.5, true, Pal.Text); l.HorizontalAlignment = HorizontalAlignment.Center; t.Children.Add(l);
            if (a == null) { t.IsHitTestVisible = false; t.Opacity = 0.45; } else t.Click += delegate { Leave(a); };
        }
        void Go(string uri) { Leave(delegate { Launch.Run(uri); }); } // đợi khay tan hẳn rồi mới mở

        void Sound()
        {
            float v; bool m; if (!Volume.Read(out v, out m)) { volText.Text = "–"; vol.IsEnabled = false; return; }
            vol.IsEnabled = true; if (!vol.Held) { vol.Set(m ? 0 : v); volText.Text = m ? "tắt" : (v * 100).ToString("0"); }
            if (speakerMute != m) { speakerMute = m; speaker.Data = Geometry.Parse("M0,5 H3 L7,1.5 V13.5 L3,10 H0 Z " + (m ? "M11,5 L16,10 M16,5 L11,10" : "M10.5,4.5 A4.2,4.2 0 0 1 10.5,10.5")); }
        }

        // Đọc trạng thái ở luồng nền; vừa bấm xong thì tin theo cú bấm cho tới khi Windows đổi xong
        void Radio()
        {
            if (Interlocked.Exchange(ref reading, 1) == 1) return;
            int a = wifi.Turn, b = tooth.Turn;
            ThreadPool.QueueUserWorkItem(delegate
            {
                bool? w = Radios.Read(RadioKind.WiFi), t = Radios.Read(RadioKind.Bluetooth); bool link = false;
                try { foreach (NetworkInterface i in NetworkInterface.GetAllNetworkInterfaces()) if (i.NetworkInterfaceType == NetworkInterfaceType.Wireless80211 && i.OperationalStatus == OperationalStatus.Up) link = true; } catch (NetworkInformationException) { }
                reading = 0;
                Dispatcher.BeginInvoke((Action)delegate
                {
                    if (!wifi.Busy && a == wifi.Turn) Put(wifi, w, link ? "Đã kết nối" : "Chưa kết nối"); if (!tooth.Busy && b == tooth.Turn) Put(tooth, t, "Đang bật");
                });
            });
        }
        static void Put(Tile t, bool? on, string yes) { t.Can = on != null; t.On = on == true; t.Say(on == null ? "Không có" : on == true ? yes : "Đang tắt"); }

        void Flip(Tile t, RadioKind k)
        {
            if (!t.Can || t.Busy) return;
            bool on = !t.On; t.On = on; t.Say(on ? "Đang bật…" : "Đang tắt…"); t.Busy = true; t.Turn++;
            ThreadPool.QueueUserWorkItem(delegate
            {
                bool ok = Radios.Set(k, on);
                Dispatcher.BeginInvoke((Action)delegate { t.Busy = false; t.Turn++; if (ok) t.Say(on ? "Đang bật" : "Đang tắt"); else { t.On = !on; t.Say("Bị từ chối"); } });
            });
        }
    }
}

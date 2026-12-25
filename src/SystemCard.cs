using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Net.NetworkInformation;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace SuperWidgets
{
    // Âm lượng đầu ra mặc định của Windows
    static class Volume
    {
        [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class Enumerator { }
        [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IEnumerator { [PreserveSig] int EnumAudioEndpoints(int flow, int mask, out IntPtr c); [PreserveSig] int GetDefaultAudioEndpoint(int flow, int role, out IDevice d); }
        [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IDevice { [PreserveSig] int Activate([In] ref Guid iid, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o); }
        [ComImport, Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IEndpoint
        {
            int a(IntPtr p); int b(IntPtr p); int c(out int n); int d(float f, IntPtr g);
            [PreserveSig] int SetScalar(float f, IntPtr ctx);
            int e(out float f);
            [PreserveSig] int GetScalar(out float f);
            int h(int n, float f, IntPtr g); int i(int n, float f, IntPtr g); int j(int n, out float f); int k(int n, out float f);
            [PreserveSig] int SetMute([MarshalAs(UnmanagedType.Bool)] bool m, IntPtr ctx);
            [PreserveSig] int GetMute([MarshalAs(UnmanagedType.Bool)] out bool m);
        }

        static IEndpoint Open()
        {
            try
            {
                IDevice d; object o; Guid id = typeof(IEndpoint).GUID;
                if (((IEnumerator)new Enumerator()).GetDefaultAudioEndpoint(0, 1, out d) != 0) return null;
                return d.Activate(ref id, 23, IntPtr.Zero, out o) == 0 ? (IEndpoint)o : null;
            }
            catch (COMException) { return null; }
        }

        public static bool Read(out float level, out bool mute)
        {
            level = 0; mute = false;
            IEndpoint e = Open();
            return e != null && e.GetScalar(out level) == 0 && e.GetMute(out mute) == 0;
        }
        public static void Set(float v)
        {
            IEndpoint e = Open();
            if (e == null) return;
            e.SetScalar(Math.Max(0, Math.Min(1, v)), IntPtr.Zero);
            if (v > 0) e.SetMute(false, IntPtr.Zero);
        }
        public static void Mute(bool m) { IEndpoint e = Open(); if (e != null) e.SetMute(m, IntPtr.Zero); }
    }

    class SystemCard : Widget
    {
        [StructLayout(LayoutKind.Sequential)]
        struct MEM { public int len, load; public ulong total, avail, tp, ap, tv, av, ex; }
        [DllImport("kernel32")] static extern bool GlobalMemoryStatusEx(ref MEM m);
        [DllImport("kernel32")] static extern bool GetSystemTimes(out long idle, out long kernel, out long user);
        [DllImport("kernel32")] static extern ulong GetTickCount64();

        struct Disk { public string Name; public double Used; public long Free; }

        readonly List<float> cpu = new List<float>();
        long idle0, busy0, clock0;
        Dictionary<string, long[]> net0 = new Dictionary<string, long[]>();
        double down, up;
        MEM mem;
        float vol; bool mute, haveVol;
        List<Disk> disks = new List<Disk>();
        int beat;

        public SystemCard(Host h) : base(h, "system", "Hệ thống", 300, 300) { }

        public override void Start() { Sample(); }
        public override void Tick() { Sample(); Redraw(); }

        public void Sample()
        {
            long i, k, u;
            if (GetSystemTimes(out i, out k, out u))
            {
                long all = k + u, da = all - busy0, di = i - idle0; // thời gian nhân đã gồm cả lúc rảnh
                if (busy0 != 0 && da > 0) { cpu.Add((float)Math.Max(0, Math.Min(1, 1 - (double)di / da))); if (cpu.Count > 60) cpu.RemoveAt(0); }
                busy0 = all; idle0 = i;
            }
            mem = new MEM(); mem.len = Marshal.SizeOf(typeof(MEM));
            GlobalMemoryStatusEx(ref mem);
            Net();
            haveVol = Volume.Read(out vol, out mute);
            if (beat++ % 15 == 0) ReadDisks();
        }

        void Net()
        {
            Dictionary<string, long[]> seen = new Dictionary<string, long[]>();
            long d = 0, u = 0, now = System.Diagnostics.Stopwatch.GetTimestamp();
            try
            {
                foreach (NetworkInterface n in NetworkInterface.GetAllNetworkInterfaces())
                {
                    if (n.OperationalStatus != OperationalStatus.Up || n.NetworkInterfaceType == NetworkInterfaceType.Loopback || n.NetworkInterfaceType == NetworkInterfaceType.Tunnel) continue;
                    if (n.GetIPProperties().GatewayAddresses.Count == 0) continue; // bỏ card ảo để không đếm hai lần
                    IPv4InterfaceStatistics s = n.GetIPv4Statistics();
                    // So từng card riêng, để card vừa kết nối không dồn cả tổng của nó vào một giây
                    long[] was; long[] cur = { s.BytesReceived, s.BytesSent };
                    if (net0.TryGetValue(n.Id, out was)) { d += Math.Max(0, cur[0] - was[0]); u += Math.Max(0, cur[1] - was[1]); }
                    seen[n.Id] = cur;
                }
            }
            catch (NetworkInformationException) { return; }
            double t = (now - clock0) / (double)System.Diagnostics.Stopwatch.Frequency;
            if (clock0 != 0 && t > 0.2) { down = d / t; up = u / t; }
            net0 = seen; clock0 = now;
        }

        void ReadDisks()
        {
            List<Disk> l = new List<Disk>();
            foreach (DriveInfo d in DriveInfo.GetDrives())
            {
                try { if (d.DriveType == DriveType.Fixed && d.IsReady && d.TotalSize > 0) l.Add(new Disk { Name = d.Name.TrimEnd('\\'), Used = 1 - (double)d.TotalFreeSpace / d.TotalSize, Free = d.TotalFreeSpace }); }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
            }
            disks = l;
        }

        public static string Bytes(double b)
        {
            string[] u = { "B", "KB", "MB", "GB", "TB" }; int i = 0;
            while (b >= 1000 && i < 4) { b /= 1024; i++; }
            return b.ToString(b < 10 && i > 0 ? "0.0" : "0") + " " + u[i];
        }

        public override void Draw(Graphics g, Rectangle r)
        {
            int x = S(20), w = r.Width - S(40), y = S(16);
            const TextFormatFlags R = TextFormatFlags.Right;
            float now = cpu.Count > 0 ? cpu[cpu.Count - 1] : 0;
            T(g, "CPU", F(12.5f, true), new Rectangle(x, y, S(60), S(20)), theme.Dim);
            T(g, (now * 100).ToString("0") + "%", F(22, true), new Rectangle(x, y + S(18), S(80), S(30)), theme.Text);
            Graph(g, new Rectangle(x + S(84), y + S(2), w - S(84), S(46)));
            y += S(60);
            double used = mem.total - (double)mem.avail;
            Row(g, x, y, w, "RAM", Bytes(used) + " / " + Bytes(mem.total), mem.total == 0 ? 0 : used / mem.total, theme.Accent); y += S(38);
            foreach (Disk d in disks.GetRange(0, Math.Min(2, disks.Count)))
            { Row(g, x, y, w, "Ổ " + d.Name, "trống " + Bytes(d.Free), d.Used, d.Used > 0.92 ? Color.FromArgb(214, 72, 60) : theme.Accent); y += S(38); }
            // Mạng
            Arrow(g, x + S(5), y + S(10), 1); T(g, Bytes(down) + "/s", F(13, true), new Rectangle(x + S(18), y, w / 2 - S(18), S(20)), theme.Text);
            Arrow(g, x + w / 2 + S(5), y + S(10), -1); T(g, Bytes(up) + "/s", F(13, true), new Rectangle(x + w / 2 + S(18), y, w / 2 - S(18), S(20)), theme.Text);
            y += S(34);
            // Âm lượng
            if (haveVol)
            {
                Rectangle ic = new Rectangle(x - S(6), y - S(4), S(30), S(30));
                Button(g, ic, "mute", delegate { Volume.Mute(!mute); haveVol = Volume.Read(out vol, out mute); });
                Speaker(g, ic);
                Rectangle bar = new Rectangle(x + S(32), y + S(8), w - S(74), S(6)), hit = Rectangle.Inflate(bar, 0, S(9));
                Bar(g, bar, mute ? 0 : vol, theme.Accent);
                ZoneAt(hit, "vol", delegate(Point p) { Volume.Set(p.X / (float)hit.Width); haveVol = Volume.Read(out vol, out mute); });
                T(g, mute ? "tắt" : (vol * 100).ToString("0"), F(12.5f, true), new Rectangle(x + w - S(36), y, S(36), S(22)), theme.Text, R);
                y += S(32);
            }
            PowerStatus ps = SystemInformation.PowerStatus;
            bool bat = (ps.BatteryChargeStatus & BatteryChargeStatus.NoSystemBattery) == 0 && ps.BatteryLifePercent <= 1;
            TimeSpan up2 = TimeSpan.FromMilliseconds(GetTickCount64());
            string foot = "Máy đã chạy " + (up2.Days > 0 ? up2.Days + " ngày " : "") + up2.Hours + " giờ" + (up2.Days == 0 ? " " + up2.Minutes + " phút" : "");
            if (bat) foot = "Pin " + (ps.BatteryLifePercent * 100).ToString("0") + "%" + (ps.PowerLineStatus == PowerLineStatus.Online ? ", đang sạc" : "") + "  ·  " + foot;
            T(g, foot, F(11.5f), new Rectangle(x, r.Height - S(32), w, S(18)), theme.Dim);
        }

        void Row(Graphics g, int x, int y, int w, string name, string val, double v, Color c)
        {
            T(g, name, F(12.5f, true), new Rectangle(x, y, w / 2, S(18)), theme.Dim);
            T(g, val, F(12.5f, true), new Rectangle(x + w / 3, y, w - w / 3, S(18)), theme.Text, TextFormatFlags.Right);
            Bar(g, new Rectangle(x, y + S(22), w, S(6)), v, c);
        }

        void Graph(Graphics g, Rectangle r)
        {
            if (cpu.Count < 2) return;
            PointF[] p = new PointF[cpu.Count];
            for (int i = 0; i < p.Length; i++) p[i] = new PointF(r.Right - (p.Length - 1 - i) * r.Width / 59f, r.Bottom - Math.Max(0.02f, cpu[i]) * r.Height);
            using (GraphicsPath a = new GraphicsPath())
            using (LinearGradientBrush b = new LinearGradientBrush(new RectangleF(r.X, r.Y - 1, r.Width, r.Height + 2), Color.FromArgb(110, theme.Accent), Color.FromArgb(6, theme.Accent), 90f))
            using (Pen l = new Pen(theme.Accent, 1.8f * Z))
            {
                a.AddLines(p); a.AddLine(p[p.Length - 1].X, r.Bottom, p[0].X, r.Bottom); a.CloseFigure();
                l.LineJoin = LineJoin.Round;
                g.FillPath(b, a); g.DrawLines(l, p);
            }
        }

        void Arrow(Graphics g, float cx, float cy, int dir)
        {
            using (Pen p = new Pen(dir > 0 ? theme.Accent : theme.Dim, 2f * Z))
            {
                p.StartCap = p.EndCap = LineCap.Round;
                float a = 5 * Z, b = 3.6f * Z;
                g.DrawLine(p, cx, cy - a, cx, cy + a);
                g.DrawLine(p, cx, cy + dir * a, cx - b, cy + dir * (a - b)); g.DrawLine(p, cx, cy + dir * a, cx + b, cy + dir * (a - b));
            }
        }

        void Speaker(Graphics g, Rectangle r)
        {
            float x = r.X + 8 * Z, cy = r.Y + r.Height / 2f;
            using (SolidBrush b = new SolidBrush(theme.Text))
            using (Pen p = new Pen(theme.Text, 1.6f * Z))
            {
                g.FillPolygon(b, new[] { new PointF(x, cy - 2.6f * Z), new PointF(x + 3 * Z, cy - 2.6f * Z), new PointF(x + 7 * Z, cy - 6 * Z), new PointF(x + 7 * Z, cy + 6 * Z), new PointF(x + 3 * Z, cy + 2.6f * Z), new PointF(x, cy + 2.6f * Z) });
                p.StartCap = p.EndCap = LineCap.Round;
                if (mute) { g.DrawLine(p, x + 10 * Z, cy - 3 * Z, x + 16 * Z, cy + 3 * Z); g.DrawLine(p, x + 16 * Z, cy - 3 * Z, x + 10 * Z, cy + 3 * Z); }
                else { g.DrawArc(p, x + 5 * Z, cy - 4 * Z, 8 * Z, 8 * Z, -45, 90); if (vol > 0.5f) g.DrawArc(p, x + 4 * Z, cy - 7 * Z, 14 * Z, 14 * Z, -45, 90); }
            }
        }

        protected override void OnMouseWheel(MouseEventArgs e)
        {
            base.OnMouseWheel(e);
            if (!haveVol) return;
            Volume.Set(vol + Math.Sign(e.Delta) * 0.02f);
            haveVol = Volume.Read(out vol, out mute);
            Redraw();
        }
    }
}

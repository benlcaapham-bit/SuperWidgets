using System;
using System.Collections.Generic;
using System.IO;
using System.Net.NetworkInformation;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Shapes;
using Forms = System.Windows.Forms;
using Path = System.Windows.Shapes.Path;

namespace SuperWidgets
{
    class SystemCard : Widget
    {
        [StructLayout(LayoutKind.Sequential)]
        struct MEM { public int len, load; public ulong total, avail, tp, ap, tv, av, ex; }
        [DllImport("kernel32")] static extern bool GlobalMemoryStatusEx(ref MEM m);
        [DllImport("kernel32")] static extern bool GetSystemTimes(out long idle, out long kernel, out long user);
        [DllImport("kernel32")] static extern ulong GetTickCount64();

        const int N = 40; const double GW = 172, GH = 46;
        readonly List<double> cpu = new List<double>();
        long idle0, busy0, clock0; double down, up;
        Dictionary<string, long[]> net0 = new Dictionary<string, long[]>();
        float vol; bool mute, haveVol;

        readonly Roll load; readonly Path line = new Path(), area = new Path(); readonly TranslateTransform shift = new TranslateTransform(); readonly Spring roll;
        readonly TextBlock ram, net1, net2, volText, foot; readonly Meter ramBar, volBar; readonly Path speaker;
        readonly TextBlock[] diskName = new TextBlock[2], diskText = new TextBlock[2]; readonly Meter[] diskBar = new Meter[2];

        public SystemCard(Host h) : base(h, "system", 300, 300, 34)
        {
            Ui.At(Root, Ui.Text("CPU", 12.5, true, Pal.Dim), 20, 14, 60, 20);
            load = Ui.At(Root, new Roll(25, true, Pal.Text), 19, 31, double.NaN, 34);
            Canvas clip = Ui.At(Root, new Canvas(), 108, 18, GW, GH + 2); clip.ClipToBounds = true; clip.IsHitTestVisible = false;
            Canvas g = new Canvas(); g.RenderTransform = shift; clip.Children.Add(g); g.Children.Add(area); g.Children.Add(line);
            line.Stroke = Pal.Accent; line.StrokeThickness = 2; line.StrokeLineJoin = PenLineJoin.Round; area.Fill = Pal.Accent; area.Opacity = 0.2;
            area.OpacityMask = new LinearGradientBrush(Colors.Black, Color.FromArgb(20, 0, 0, 0), 90);
            clip.OpacityMask = new LinearGradientBrush(new GradientStopCollection { new GradientStop(Color.FromArgb(0, 0, 0, 0), 0), new GradientStop(Colors.Black, 0.18) }, 0);
            roll = new Spring(0, 0.5, 1, delegate(double v) { shift.X = v; });

            Row(74, "RAM", out ram, out ramBar);
            for (int i = 0; i < 2; i++) { diskName[i] = Row(112 + i * 38, "", out diskText[i], out diskBar[i]); }
            Ui.At(Root, Ui.Icon("M4,0 V10 M0,6 L4,10 L8,6", Pal.Accent, 2), 21, 193, 10, 12); net1 = Ui.At(Root, Ui.Text("", 13, true, Pal.Text), 40, 189, 100, 20);
            Ui.At(Root, Ui.Icon("M4,10 V0 M0,4 L4,0 L8,4", Pal.Dim, 2), 151, 193, 10, 12); net2 = Ui.At(Root, Ui.Text("", 13, true, Pal.Text), 170, 189, 110, 20);

            Tap m = Ui.At(Root, new Tap(Pal.Fill, 15, 0), 12, 217, 32, 32); speaker = Ui.Icon("M0,0", Pal.Text, 1.7); speaker.Width = 18; speaker.Height = 16; speaker.HorizontalAlignment = HorizontalAlignment.Center; m.Children.Add(speaker);
            m.Click += delegate { Volume.Mute(!mute); ReadVolume(); };
            volBar = Ui.At(Root, new Meter(Pal.Track, Pal.Accent, 188, 6, true), 52, 222, 188, 22);
            volBar.Drag = delegate(double v, bool done) { Volume.Set((float)v); vol = (float)v; mute = false; Speaker(); };
            volText = Ui.At(Root, Ui.Text("", 12.5, true, Pal.Text), 244, 223, 36, 20); volText.TextAlignment = TextAlignment.Right;
            foot = Ui.At(Root, Ui.Text("", 11.5, false, Pal.Dim), 20, 264, 260, 18);
            Root.MouseWheel += delegate(object s, MouseWheelEventArgs e) { if (!haveVol) return; Volume.Set(vol + Math.Sign(e.Delta) * 0.02f); ReadVolume(); };
        }

        TextBlock Row(double y, string name, out TextBlock val, out Meter bar)
        {
            TextBlock n = Ui.At(Root, Ui.Text(name, 12.5, true, Pal.Dim), 20, y, 100, 18);
            val = Ui.At(Root, Ui.Text("", 12.5, true, Pal.Text), 100, y, 180, 18); val.TextAlignment = TextAlignment.Right;
            bar = Ui.At(Root, new Meter(Pal.Track, Pal.Accent, 260, 6, false), 20, y + 22, 260, 6);
            return n;
        }

        volatile bool stop; volatile Disk[] disks = new Disk[0];
        class Disk { public string Name; public double Used; public long Free; }
        public override void Stop() { stop = true; }
        public override void Start()
        {
            // Liệt kê card mạng mất vài chục mili giây và ổ cứng có thể đang ngủ, nên không được làm ở luồng giao diện
            System.Threading.Thread t = new System.Threading.Thread(delegate() { for (int n = 0; !stop; n++) { Net(); if (n % 15 == 0) ReadDisks(); System.Threading.Thread.Sleep(1000); } });
            t.IsBackground = true; t.Start();
            Tick();
        }

        public override void Tick()
        {
            long i, k, u;
            if (GetSystemTimes(out i, out k, out u))
            {
                long all = k + u, da = all - busy0, di = i - idle0; // thời gian nhân đã gồm cả lúc rảnh
                if (busy0 != 0 && da > 0)
                {
                    cpu.Add(Math.Max(0, Math.Min(1, 1 - (double)di / da)));
                    if (cpu.Count > N + 2) cpu.RemoveAt(0);
                    load.Set((cpu[cpu.Count - 1] * 100).ToString("0") + "%");
                    Graph();
                }
                busy0 = all; idle0 = i;
            }
            MEM m = new MEM(); m.len = Marshal.SizeOf(typeof(MEM));
            if (GlobalMemoryStatusEx(ref m) && m.total > 0) { double used = m.total - (double)m.avail; ram.Text = Bytes(used) + " / " + Bytes(m.total); ramBar.Set(used / m.total); }
            net1.Text = Bytes(down) + "/s"; net2.Text = Bytes(up) + "/s";
            if (!volBar.Held) ReadVolume();
            Disks();
            Foot();
        }

        // Đường cong mềm; mỗi giây cả biểu đồ trượt sang trái một nấc
        void Graph()
        {
            if (cpu.Count < 2) return;
            double step = GW / (N - 1); int n = cpu.Count; Point[] p = new Point[n];
            for (int i = 0; i < n; i++) p[i] = new Point(GW - (n - 1 - i) * step, GH - Math.Max(0.03, cpu[i]) * (GH - 3));
            StreamGeometry a = new StreamGeometry(), b = new StreamGeometry();
            using (StreamGeometryContext x = a.Open()) { x.BeginFigure(p[0], false, false); Curve(x, p); }
            using (StreamGeometryContext x = b.Open()) { x.BeginFigure(new Point(p[0].X, GH + 2), true, true); x.LineTo(p[0], false, false); Curve(x, p); x.LineTo(new Point(p[n - 1].X, GH + 2), false, false); }
            a.Freeze(); b.Freeze(); line.Data = a; area.Data = b;
            roll.Value = step; shift.X = step; roll.To(0);
        }
        static void Curve(StreamGeometryContext x, Point[] p)
        {
            for (int i = 1; i < p.Length; i++) { double m = (p[i - 1].X + p[i].X) / 2; x.BezierTo(new Point(m, p[i - 1].Y), new Point(m, p[i].Y), p[i], true, true); }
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
                    long[] was, cur = { s.BytesReceived, s.BytesSent };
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
                try { if (l.Count < 2 && d.DriveType == DriveType.Fixed && d.IsReady && d.TotalSize > 0) l.Add(new Disk { Name = d.Name.TrimEnd('\\'), Used = 1 - (double)d.TotalFreeSpace / d.TotalSize, Free = d.TotalFreeSpace }); }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
            }
            disks = l.ToArray();
        }

        Disk[] drawn;
        void Disks()
        {
            Disk[] l = disks;
            if (l == drawn) return;
            drawn = l;
            for (int k = 0; k < 2; k++)
            {
                diskBar[k].Visibility = k < l.Length ? Visibility.Visible : Visibility.Hidden;
                diskName[k].Text = k < l.Length ? "Ổ " + l[k].Name : ""; diskText[k].Text = k < l.Length ? "trống " + Bytes(l[k].Free) : "";
                if (k < l.Length) { diskBar[k].Set(l[k].Used); diskBar[k].Front = l[k].Used > 0.92 ? new SolidColorBrush(Color.FromRgb(232, 84, 72)) : Pal.Accent; }
            }
        }

        void ReadVolume() { haveVol = Volume.Read(out vol, out mute); volBar.Visibility = speaker.Visibility = volText.Visibility = haveVol ? Visibility.Visible : Visibility.Hidden; volBar.Set(mute ? 0 : vol); Speaker(); }
        int icon = -1;
        void Speaker()
        {
            volText.Text = mute ? "tắt" : (vol * 100).ToString("0");
            int k = mute ? 0 : vol > 0.5 ? 2 : 1;
            if (k == icon) return;
            icon = k;
            const string box = "M0,5.5 H3 L7,2 V14 L3,10.5 H0 Z ";
            speaker.Data = Geometry.Parse(box + (k == 0 ? "M11,5.5 L16,10.5 M16,5.5 L11,10.5" : k == 1 ? "M10.5,5 A4.2,4.2 0 0 1 10.5,11" : "M10.5,5 A4.2,4.2 0 0 1 10.5,11 M13,2.5 A7.4,7.4 0 0 1 13,13.5"));
        }

        void Foot()
        {
            Forms.PowerStatus ps = Forms.SystemInformation.PowerStatus;
            bool bat = (ps.BatteryChargeStatus & Forms.BatteryChargeStatus.NoSystemBattery) == 0 && ps.BatteryLifePercent <= 1;
            TimeSpan t = TimeSpan.FromMilliseconds(GetTickCount64());
            string s = "Máy đã chạy " + (t.Days > 0 ? t.Days + " ngày " : "") + t.Hours + " giờ" + (t.Days == 0 ? " " + t.Minutes + " phút" : "");
            foot.Text = bat ? "Pin " + (ps.BatteryLifePercent * 100).ToString("0") + "%" + (ps.PowerLineStatus == Forms.PowerLineStatus.Online ? ", đang sạc" : "") + "  ·  " + s : s;
        }

        public static string Bytes(double b)
        {
            string[] u = { "B", "KB", "MB", "GB", "TB" }; int i = 0;
            while (b >= 1000 && i < 4) { b /= 1024; i++; }
            return b.ToString(b < 10 && i > 0 ? "0.0" : "0") + " " + u[i];
        }
    }
}

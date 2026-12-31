using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Media.Media3D;
using System.Windows.Shapes;
using Rectangle = System.Windows.Shapes.Rectangle;
using R = System.Drawing.Rectangle;

namespace SuperWidgets
{
    // Cửa sổ là một tấm kính. Mọi thay đổi (hiện, nhấc, sáng tối, con trỏ) đều chạy bằng lò xo và đưa thẳng vào shader.
    class GlassWindow : Window
    {
        [DllImport("user32")] protected static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
        [DllImport("user32")] static extern int GetWindowLongW(IntPtr h, int i);
        [DllImport("user32")] static extern int SetWindowLongW(IntPtr h, int i, int v);
        [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
        [DllImport("user32")] public static extern bool GetCursorPos(out POINT p);

        public const double M = 36;                    // lề quanh kính cho bóng đổ và phần nhấc lên
        public static double Dpi = 1;
        public readonly Palette Pal = new Palette();
        public double CardW { get; private set; }
        public double CardH { get; private set; }
        public readonly double Radius; double offY; readonly TranslateTransform drop = new TranslateTransform();
        protected double MinTint;    // độ đậm tối thiểu của lớp phủ
        double Mx { get { return (Width - CardW) / 2; } }
        double My { get { return (Height - CardH) / 2; } }
        double TopM { get { return My + offY; } }
        protected readonly Grid Root = new Grid();     // nội dung, đúng bằng tấm kính
        protected IntPtr Hwnd;
        public int X, Y;                               // góc tấm kính, điểm ảnh màn hình
        readonly double zoom;
        readonly Grid all = new Grid();
        readonly ScaleTransform flex = new ScaleTransform(1, 1);
        readonly bool glass = GlassFx.Usable;
        readonly Rectangle pane = new Rectangle();
        readonly Border solid = new Border();
        readonly ImageBrush view = new ImageBrush();
        readonly GlassFx fx;
        Backdrop back;
        bool dark = true, toned;
        protected readonly Spring show, lift, glow, tone, alpha, px, py;
        public bool Leaving;

        // room: chỗ trống quanh kính, mặc định vừa đủ cho bóng đổ. Dock cần nhiều hơn để phóng to icon và co giãn bề ngang.
        public GlassWindow(double w, double h, double radius, double zoom, double roomX = M, double roomY = M)
        {
            this.zoom = zoom; CardW = w * zoom; CardH = h * zoom; Radius = radius * zoom;
            WindowStyle = WindowStyle.None; AllowsTransparency = true; Background = null; ResizeMode = ResizeMode.NoResize;
            ShowInTaskbar = false; ShowActivated = false; WindowStartupLocation = WindowStartupLocation.Manual;
            Width = CardW + 2 * roomX; Height = CardH + 2 * roomY; Left = -32000; Top = -32000;
            FontFamily = new FontFamily("Segoe UI"); UseLayoutRounding = true;
            TextOptions.SetTextFormattingMode(this, TextFormattingMode.Ideal);
            TextOptions.SetTextRenderingMode(this, TextRenderingMode.Grayscale);

            Root.Width = w; Root.Height = h; Root.LayoutTransform = new ScaleTransform(zoom, zoom);
            Grid frame = new Grid(); frame.HorizontalAlignment = HorizontalAlignment.Center; frame.VerticalAlignment = VerticalAlignment.Center; frame.RenderTransform = drop; frame.Children.Add(Root);
            // Vùng trong suốt của nội dung vẫn nhận chuột để kéo
            Root.Background = Brushes.Transparent;
            all.RenderTransform = flex; all.RenderTransformOrigin = new Point(0.5, 0.5);
            if (glass)
            {
                fx = new GlassFx(); fx.Size = new Point4D(Width, Height, 0, 0);
                view.ViewboxUnits = BrushMappingMode.Absolute; view.Stretch = Stretch.Fill;
                RenderOptions.SetBitmapScalingMode(view, BitmapScalingMode.Linear);
                pane.Fill = view; pane.Effect = fx; pane.IsHitTestVisible = false;
                all.Children.Add(pane);
            }
            else
            {
                solid.Width = CardW; solid.Height = CardH; solid.CornerRadius = new CornerRadius(Radius); solid.BorderThickness = new Thickness(1); solid.BorderBrush = Pal.Dim;
                all.Children.Add(solid);
            }
            all.Children.Add(frame);
            Content = all;

            show = new Spring(0, 0.42, 0.86, delegate(double v) { frame.Opacity = Math.Max(0, Math.Min(1, v * 1.4 - 0.4)); solid.Opacity = Math.Max(0, Math.Min(1, v)); Flex(); Push(); });
            lift = new Spring(0, 0.32, 0.72, delegate { Flex(); Push(); });
            glow = new Spring(0, 0.4, 1, delegate { Push(); });
            tone = new Spring(1, 0.5, 1, delegate(double v) { Pal.Apply(v); solid.Background = new SolidColorBrush(Tone.Mix(Tone.LightGlass, Tone.DarkGlass, Math.Max(0, Math.Min(1, v)))); Push(); });
            alpha = new Spring(0.5, 0.5, 1, delegate { Push(); });
            px = new Spring(Width / 2, 0.16, 1, delegate { Push(); });
            py = new Spring(Height / 2, 0.16, 1, delegate { Push(); });
            Pal.Apply(1); tone.Jump(1); show.Jump(0);

            MouseMove += delegate(object s, MouseEventArgs e) { Point p = e.GetPosition(all); if (glow.Target == 0) { px.Jump(p.X); py.Jump(p.Y); } px.To(p.X); py.To(p.Y); if (glow.Target < 1) glow.To(1); };
            MouseLeave += delegate { glow.To(0); };
            PreviewMouseDown += delegate { glow.Velocity += 9; glow.To(1); };
        }

        protected override void OnClosed(EventArgs e)
        {
            base.OnClosed(e);
            if (glass) { pane.Effect = null; pane.Fill = null; view.ImageSource = null; fx.Release(); }
            back = null;
        }

        // Không có khung kính, chỉ có nội dung
        protected void Bare() { pane.Visibility = solid.Visibility = Visibility.Collapsed; }

        protected virtual int ExStyle { get { return 0x80 | 0x08000000; } } // tool window, không giành bàn phím

        protected override void OnSourceInitialized(EventArgs e)
        {
            base.OnSourceInitialized(e);
            Hwnd = new WindowInteropHelper(this).Handle;
            SetWindowLongW(Hwnd, -20, GetWindowLongW(Hwnd, -20) | ExStyle);
            HwndSource.FromHwnd(Hwnd).AddHook(Hook);
        }
        protected virtual IntPtr Hook(IntPtr h, int msg, IntPtr w, IntPtr l, ref bool done) { return IntPtr.Zero; }

        void Flex()
        {
            double s = (0.9 + 0.1 * show.Value) * (1 + 0.022 * lift.Value);
            // Nhấc lên thì hơi dãn theo chiều đang chuyển động, như gel
            flex.ScaleX = s; flex.ScaleY = s;
            Flexed(s, Math.Max(0, Math.Min(1, show.Value * 1.4 - 0.4)));
        }
        // scale: độ phóng của tấm kính lúc này, ink: độ rõ của nội dung
        protected virtual void Flexed(double scale, double ink) { }
        protected void Reflex() { Flex(); }
        // Lần chọn sáng tối kế tiếp áp dụng ngay, không chuyển dần từ màu cũ
        protected void Untone() { toned = false; }

        // Đổi hẳn cỡ tấm kính cùng cửa sổ, dùng khi cửa sổ đang ẩn
        protected void Resize(double w, double h)
        {
            CardW = w * zoom; CardH = h * zoom; Root.Width = w; Root.Height = h; solid.Width = CardW; solid.Height = CardH;
            Width = CardW + 2 * M; Height = CardH + 2 * M; if (glass) fx.Size = new Point4D(Width, Height, 0, 0);
            View(); Push();
        }

        // ---------- Shader ----------

        bool queued;
        void Push()
        {
            if (!glass || queued) return;
            queued = true;
            Ticker.Once(Flush);
        }
        void Flush()
        {
            queued = false;
            double v = Math.Max(0, Math.Min(1.15, show.Value)), d = Math.Max(0, Math.Min(1, tone.Value));
            Color c = Tone.Mix(Tone.LightGlass, Tone.DarkGlass, d);
            double bezel = Math.Min(26, Math.Min(CardW, CardH) * 0.16);
            fx.Box = new Point4D(Mx, My, Math.Min(Radius, Math.Min(CardW, CardH) / 2), offY);
            fx.Lens = new Point4D(bezel, 34 * (0.5 + 0.5 * v), 0.10, Math.Min(1, v));
            fx.Tint = new Point4D(c.R / 255.0, c.G / 255.0, c.B / 255.0, Math.Max(0, Math.Min(0.95, alpha.Value)));
            fx.Touch = new Point4D(px.Value, py.Value, Math.Max(0, glow.Value), Math.Max(0, lift.Value));
            fx.Look = new Point4D(0.62 - 0.17 * d, 1.45, 0.30 + 0.10 * lift.Value, 0.85);
        }

        public R CardPx { get { return new R(X, Y, (int)Math.Round(CardW * Dpi), (int)Math.Round(CardH * Dpi)); } }

        public void SetBackdrop(Backdrop b)
        {
            bool swap = back != b;
            if (!swap && !stale) return;
            back = b; stale = false;
            if (glass && swap) { view.ImageSource = b.Sharp; ImageBrush s = new ImageBrush(b.Soft); s.Stretch = Stretch.Fill; s.Freeze(); fx.Soft = s; }
            View(); Retone();
        }

        // Kính trượt trên nền: chỉ đổi khung nhìn, không dựng lại ảnh nào
        protected void View()
        {
            if (back == null || !glass) return;
            double w = Width * Dpi, h = Height * Dpi, x = X - Mx * Dpi - back.Bounds.X, y = Y - TopM * Dpi - back.Bounds.Y;
            view.Viewbox = new Rect(x, y, w, h);
            fx.Map = new Point4D(x / back.Bounds.Width, y / back.Bounds.Height, w / back.Bounds.Width, h / back.Bounds.Height);
        }

        public string ToneMode = "auto";
        public void Retone()
        {
            if (back == null) return;
            int[] hist = back.Histogram(CardPx);
            dark = ToneMode == "auto" ? Tone.WantDark(hist, dark) : ToneMode == "dark";
            double a = Math.Max(MinTint, Tone.Alpha(hist, dark));
            if (!toned) { toned = true; tone.Jump(dark ? 1 : 0); alpha.Jump(a); return; }
            if (tone.Target != (dark ? 1 : 0)) tone.To(dark ? 1 : 0);
            if (Math.Abs(alpha.Target - a) > 0.01) alpha.To(a);
        }

        bool stale; int tones;
        public void MoveCard(int x, int y)
        {
            X = x; Y = y;
            if (Hwnd != IntPtr.Zero) SetWindowPos(Hwnd, IntPtr.Zero, (int)Math.Round(x - Mx * Dpi), (int)Math.Round(y - TopM * Dpi), 0, 0, 0x15);
            View();
            stale = true;
            if (++tones % 6 == 0) Retone();
        }

        // Co giãn bề ngang quanh tâm; cửa sổ đứng yên, chỉ tấm kính đổi cỡ
        protected void Widen(double w)
        {
            double mid = X + CardW * Dpi / 2;
            CardW = Math.Min(Width - 20, w); Root.Width = CardW / zoom; solid.Width = CardW;
            X = (int)Math.Round(mid - CardW * Dpi / 2);
            View(); Push();
        }

        // Đổi cả hai chiều, mép trên và tâm ngang đứng yên
        protected double Centre = double.NaN; // tâm ngang cố định; tính lại từ X đã làm tròn thì sai số cộng dồn
        protected void Reshape(double w, double h)
        {
            double mid = double.IsNaN(Centre) ? X + CardW * Dpi / 2 : Centre, top = TopM;
            CardW = Math.Min(Width - 20, w); CardH = Math.Min(Height - top - 10, h); offY = top - My; drop.Y = offY;
            Root.Width = CardW / zoom; Root.Height = CardH / zoom; solid.Width = CardW; solid.Height = CardH; solid.RenderTransform = drop;
            X = (int)Math.Round(mid - CardW * Dpi / 2);
            View(); Push();
        }

        public void Appear() { show.To(1); }
        public void Leave(Action then)
        {
            if (Leaving) { if (then != null) Closed += delegate { then(); }; return; }
            Leaving = true; IsHitTestVisible = false;
            show.Damping = 1; show.Response = 0.26;
            show.Done = delegate { Dispatcher.BeginInvoke((Action)delegate { Close(); if (then != null) then(); }); };
            show.To(0);
        }
    }

    // Widget nằm trên desktop: kéo được, có quán tính, tự hít vào chỗ.
    abstract class Widget : GlassWindow
    {
        [StructLayout(LayoutKind.Sequential)] struct WINDOWPOS { public IntPtr hwnd, after; public int x, y, cx, cy; public uint flags; }
        [DllImport("user32", EntryPoint = "SetWindowLongPtrW")] static extern IntPtr SetWindowLongPtr(IntPtr h, int i, IntPtr v);

        public readonly string Id;
        protected readonly Host host;
        readonly Spring sx, sy;
        bool pressed, dragging, sinking, gliding; double gx, gy;
        POINT from; int ox, oy;
        readonly List<double[]> trail = new List<double[]>();

        protected Widget(Host host, string id, double w, double h, double radius) : base(w, h, radius, host.Zoom)
        {
            this.host = host; Id = id; Title = "SuperWidgets " + id;
            sx = new Spring(0, 0.42, 0.78, delegate(double v) { MoveCard((int)Math.Round(v), Y); });
            sy = new Spring(0, 0.42, 0.78, delegate(double v) { MoveCard(X, (int)Math.Round(v)); });
            Root.MouseLeftButtonDown += Down; Root.MouseMove += Moving; Root.MouseLeftButtonUp += Up; Root.LostMouseCapture += delegate { if (pressed) LetGo(false); };
            Root.MouseRightButtonUp += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; Context(e); };
        }

        public virtual void Tick() { }     // mỗi giây
        public virtual void Start() { }
        public virtual void Stop() { }
        protected virtual void Context(MouseButtonEventArgs e) { host.OpenPanel(); }

        public void Attach()
        {
            IntPtr desk = Desktop.Root();
            if (desk != IntPtr.Zero) SetWindowLongPtr(Hwnd, -8, desk);
            Sink();
        }

        // Luôn nằm ngay trên hình nền, kể cả khi bấm "Hiện desktop" (Win+D)
        public void Sink()
        {
            IntPtr up;
            if (Hwnd == IntPtr.Zero || Desktop.Beneath(Hwnd) || !Desktop.Above(Hwnd, out up)) return;
            sinking = true;
            for (int i = 0; i < 60; i++)
            {
                SetWindowPos(Hwnd, up, 0, 0, 0, 0, 0x13);
                if (up == IntPtr.Zero || !Desktop.Covers(Hwnd)) break;
                up = Desktop.Prev(up);
            }
            sinking = false;
        }

        protected override IntPtr Hook(IntPtr h, int msg, IntPtr w, IntPtr l, ref bool done)
        {
            if (msg == 0x46 && !sinking)
            {
                WINDOWPOS p = (WINDOWPOS)Marshal.PtrToStructure(l, typeof(WINDOWPOS));
                IntPtr up;
                if ((p.flags & 4) == 0 && Desktop.Above(h, out up)) { p.after = up; Marshal.StructureToPtr(p, l, false); }
            }
            else if (msg == 0x21) { GlassPopup.CloseOpen(); done = true; return new IntPtr(3); }
            return IntPtr.Zero;
        }

        protected override void OnClosing(System.ComponentModel.CancelEventArgs e) { if (!Leaving && !host.Ending) e.Cancel = true; else Stop(); base.OnClosing(e); }

        // ---------- Kéo ----------

        void Down(object s, MouseButtonEventArgs e)
        {
            if (e.Handled || Config.On("lock", false)) return;
            GetCursorPos(out from); ox = X; oy = Y; gliding = sx.Moving || sy.Moving; gx = sx.Target; gy = sy.Target;
            sx.Jump(X); sy.Jump(Y); // bắt lấy giữa chừng khi đang trôi
            pressed = true; dragging = false; trail.Clear();
            Root.CaptureMouse();
        }

        void Moving(object s, MouseEventArgs e)
        {
            if (!pressed) return;
            POINT p; GetCursorPos(out p);
            int dx = p.X - from.X, dy = p.Y - from.Y;
            if (!dragging) { if (Math.Abs(dx) + Math.Abs(dy) < 6 * Dpi) return; dragging = true; lift.To(1); }
            trail.Add(new[] { Now, p.X, p.Y });
            while (trail.Count > 2 && Now - trail[0][0] > 0.09) trail.RemoveAt(0);
            MoveCard(ox + dx, oy + dy);
            SetBackdrop(host.WallAt(CardPx)); // sang màn hình khác thì đổi nền ngay
        }
        static double Now { get { return System.Diagnostics.Stopwatch.GetTimestamp() / (double)System.Diagnostics.Stopwatch.Frequency; } }

        void Up(object s, MouseButtonEventArgs e) { if (pressed) LetGo(true); }

        void LetGo(bool release)
        {
            pressed = false;
            if (release) Root.ReleaseMouseCapture();
            if (!dragging) { if (gliding) { sx.To(gx); sy.To(gy); } return; } // chỉ chạm vào lúc đang trôi: cho trôi tiếp
            dragging = false; lift.To(0);
            double vx = 0, vy = 0;
            if (trail.Count > 1)
            {
                double[] a = trail[0], b = trail[trail.Count - 1]; double t = b[0] - a[0];
                if (t > 0.005 && Now - b[0] < 0.08) { vx = (b[1] - a[1]) / t; vy = (b[2] - a[2]) / t; }
            }
            // Quăng tay thì trôi tiếp tới nơi đà tay hướng tới, rồi hít vào chỗ gần nhất
            System.Drawing.Point to = host.Snap(this, new System.Drawing.Point((int)(X + vx * 0.11), (int)(Y + vy * 0.11)));
            sx.Value = X; sy.Value = Y;
            sx.To(to.X, vx); sy.To(to.Y, vy);
            Config.Set("pos." + Id, to.X + "," + to.Y);
        }

        public void Glide(System.Drawing.Point to) { if (pressed) return; sx.Value = X; sy.Value = Y; sx.To(to.X); sy.To(to.Y); }
    }
}

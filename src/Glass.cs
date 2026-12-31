using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Windows.Media.Media3D;
using Microsoft.Win32;
using Color = System.Windows.Media.Color;
using Brush = System.Windows.Media.Brush;
using Rectangle = System.Drawing.Rectangle;
using PixelFormat = System.Drawing.Imaging.PixelFormat;

namespace SuperWidgets
{
    // Ảnh phía sau kính: bản nét, bản mờ, và số liệu sáng tối.
    class Backdrop
    {
        public BitmapSource Sharp, Soft;
        public Rectangle Bounds;      // toạ độ màn hình (điểm ảnh thật), gồm cả lề lặp
        int[] soft; int sw, sh;
        const int K = 4;
        public static readonly int Pad = 96;

        // area: vùng màn hình mà src phủ. Mép được lặp đối xứng để kính sát mép màn hình vẫn có hình để khúc xạ.
        public Backdrop(Bitmap src, Rectangle area)
        {
            Bounds = Rectangle.Inflate(area, Pad, Pad);
            int[] px = Mirror(src, Bounds.Width, Bounds.Height);
            Finish(px);
        }
        // Ảnh đã chụp dư đủ lề quanh kính nên không cần lặp mép
        public Backdrop(Rectangle area, Bitmap src)
        {
            Bounds = area; BitmapData d = src.LockBits(new Rectangle(0, 0, src.Width, src.Height), ImageLockMode.ReadOnly, PixelFormat.Format32bppRgb);
            int[] px = new int[src.Width * src.Height]; Marshal.Copy(d.Scan0, px, 0, px.Length); src.UnlockBits(d);
            Finish(px);
        }

        void Finish(int[] px)
        {
            Sharp = BitmapSource.Create(Bounds.Width, Bounds.Height, 96, 96, PixelFormats.Bgr32, null, px, Bounds.Width * 4);
            Shrink(px, Bounds.Width, Bounds.Height);
            for (int i = 0; i < 3; i++) Blur(soft, sw, sh, 4);
            Soft = BitmapSource.Create(sw, sh, 96, 96, PixelFormats.Bgr32, null, soft, sw * 4);
            Sharp.Freeze(); Soft.Freeze();
        }

        // Chép thẳng từng hàng, nhanh hơn hẳn cọ hoa văn của GDI+: bảng kính và dock dựng nền này mỗi lần hiện
        static int[] Mirror(Bitmap src, int w, int h)
        {
            int n = src.Width, m = src.Height; int[] p = new int[w * h];
            BitmapData d = src.LockBits(new Rectangle(0, 0, n, m), ImageLockMode.ReadOnly, PixelFormat.Format32bppRgb);
            try
            {
                for (int y = 0; y < h; y++)
                {
                    int o = y * w, mid = Math.Min(n, w - Pad);
                    Marshal.Copy(new IntPtr(d.Scan0.ToInt64() + (long)Flip(y - Pad, m) * d.Stride), p, o + Pad, mid);
                    for (int x = 0; x < Pad; x++) p[o + x] = p[o + Pad + Flip(x - Pad, n)];
                    for (int x = Pad + mid; x < w; x++) p[o + x] = p[o + Pad + Flip(x - Pad, n)];
                }
            }
            finally { src.UnlockBits(d); }
            return p;
        }
        public static int Flip(int i, int n) { i = ((i % (2 * n)) + 2 * n) % (2 * n); return i < n ? i : 2 * n - 1 - i; }

        void Shrink(int[] p, int w, int h)
        {
            sw = (w + K - 1) / K; sh = (h + K - 1) / K; soft = new int[sw * sh];
            Parallel.For(0, sh, delegate(int y)
            {
                for (int x = 0; x < sw; x++)
                {
                    int a = 0, b = 0, c = 0, n = 0;
                    for (int j = y * K; j < Math.Min(h, y * K + K); j++) for (int i = x * K; i < Math.Min(w, x * K + K); i++) { int v = p[j * w + i]; a += (v >> 16) & 255; b += (v >> 8) & 255; c += v & 255; n++; }
                    soft[y * sw + x] = (a / n << 16) | (b / n << 8) | (c / n);
                }
            });
        }

        static void Blur(int[] p, int w, int h, int r)
        {
            int[] t = new int[p.Length];
            Parallel.For(0, h, delegate(int y) { Line(p, t, y * w, 1, w, r); });
            Parallel.For(0, w, delegate(int x) { Line(t, p, x, w, h, r); });
        }
        static void Line(int[] src, int[] dst, int o, int step, int n, int r)
        {
            int a = 0, b = 0, c = 0, d = 2 * r + 1;
            for (int i = -r; i <= r; i++) { int p = src[o + Math.Max(0, Math.Min(n - 1, i)) * step]; a += (p >> 16) & 255; b += (p >> 8) & 255; c += p & 255; }
            for (int i = 0; i < n; i++)
            {
                dst[o + i * step] = (a / d << 16) | (b / d << 8) | (c / d);
                int q = src[o + Math.Min(n - 1, i + r + 1) * step], e = src[o + Math.Max(0, i - r) * step];
                a += ((q >> 16) & 255) - ((e >> 16) & 255); b += ((q >> 8) & 255) - ((e >> 8) & 255); c += (q & 255) - (e & 255);
            }
        }

        // Phân bố độ sáng của nền đã mờ trong một vùng
        public int[] Histogram(Rectangle r)
        {
            int[] h = new int[256];
            int x0 = Clamp((r.Left - Bounds.X) / K, sw), x1 = Clamp((r.Right - Bounds.X) / K, sw), y0 = Clamp((r.Top - Bounds.Y) / K, sh), y1 = Clamp((r.Bottom - Bounds.Y) / K, sh);
            for (int y = y0; y <= y1; y += 2) for (int x = x0; x <= x1; x += 2) h[Tone.Luma(soft[y * sw + x])]++;
            return h;
        }
        static int Clamp(int v, int n) { return Math.Max(0, Math.Min(n - 1, v)); }
        public int SoftAt(int x, int y) { return soft[Clamp((y - Bounds.Y) / K, sh) * sw + Clamp((x - Bounds.X) / K, sw)]; }
    }

    // Chọn kính sáng hay tối và độ đậm của lớp phủ sao cho chữ luôn đọc được.
    static class Tone
    {
        public static readonly Color DarkGlass = Color.FromRgb(20, 21, 26), LightGlass = Color.FromRgb(250, 250, 252);
        public static int Luma(int p) { return (54 * ((p >> 16) & 255) + 183 * ((p >> 8) & 255) + 19 * (p & 255)) >> 8; }

        public static bool WantDark(int[] h, bool was)
        {
            long s = 0, n = 0; for (int i = 0; i < 256; i++) { s += (long)i * h[i]; n += h[i]; }
            double m = n == 0 ? 0 : s / (double)n;
            return was ? m < 142 : m < 116; // có độ trễ để không nhấp nháy ở ranh giới
        }

        public static double Alpha(int[] h, bool dark)
        {
            int n = 0, sum = 0, v; foreach (int c in h) n += c;
            int cut = n / 200;
            if (dark)
            {
                for (v = 255; v > 0; v--) { sum += h[v]; if (sum > cut) break; }
                return Math.Max(0.30, Math.Min(0.92, (v - 50.0) / Math.Max(1, v - 21.0)));
            }
            for (v = 0; v < 255; v++) { sum += h[v]; if (sum > cut) break; }
            return Math.Max(0.34, Math.Min(0.92, (216.0 - v) / Math.Max(1, 250.0 - v)));
        }

        public static double Contrast(Color a, Color b) { double x = Lum(a), y = Lum(b); return (Math.Max(x, y) + 0.05) / (Math.Min(x, y) + 0.05); }
        static double Lum(Color c) { return 0.2126 * Lin(c.R) + 0.7152 * Lin(c.G) + 0.0722 * Lin(c.B); }
        static double Lin(int v) { double s = v / 255.0; return s <= 0.03928 ? s / 12.92 : Math.Pow((s + 0.055) / 1.055, 2.4); }
        public static Color Mix(Color a, Color b, double t)
        {
            return Color.FromArgb((byte)Math.Round(a.A + (b.A - a.A) * t), (byte)Math.Round(a.R + (b.R - a.R) * t), (byte)Math.Round(a.G + (b.G - a.G) * t), (byte)Math.Round(a.B + (b.B - a.B) * t));
        }
    }

    // Bộ cọ vẽ của một tấm kính. Đổi sáng/tối thì mọi chữ và nét chuyển màu dần theo.
    class Palette
    {
        static readonly Color[] L = { Color.FromRgb(16, 18, 22), Color.FromRgb(58, 62, 72), Color.FromRgb(0, 74, 190), Color.FromArgb(20, 0, 0, 0), Color.FromArgb(205, 255, 255, 255), Color.FromArgb(34, 0, 0, 0), Colors.White };
        static readonly Color[] D = { Color.FromRgb(250, 251, 253), Color.FromRgb(208, 213, 222), Color.FromRgb(140, 196, 255), Color.FromArgb(26, 255, 255, 255), Color.FromArgb(52, 255, 255, 255), Color.FromArgb(44, 255, 255, 255), Color.FromRgb(8, 20, 40) };
        readonly SolidColorBrush[] b = new SolidColorBrush[7];
        public Palette() { for (int i = 0; i < 7; i++) b[i] = new SolidColorBrush(D[i]); }
        public Brush Text { get { return b[0]; } }
        public Brush Dim { get { return b[1]; } }
        public Brush Accent { get { return b[2]; } }
        public Brush Fill { get { return b[3]; } }     // nền nút, rãnh
        public Brush Thumb { get { return b[4]; } }    // phần đang chọn
        public Brush Track { get { return b[5]; } }    // rãnh thanh trượt
        public Brush OnAccent { get { return b[6]; } }
        public void Apply(double dark) { for (int i = 0; i < 7; i++) b[i].Color = Tone.Mix(L[i], D[i], Math.Max(0, Math.Min(1, dark))); }
        public static Color[] Inks(bool dark) { Color[] c = dark ? D : L; return new[] { c[0], c[1], c[2] }; }
        public static Color FillOf(bool dark) { return (dark ? D : L)[3]; }
    }

    // Shader kính (Glass.hlsl, biên dịch sẵn thành Glass.ps).
    class GlassFx : ShaderEffect
    {
        static readonly PixelShader code = Load();
        static PixelShader Load()
        {
            PixelShader p = new PixelShader();
            using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream("Glass.ps"))
            { MemoryStream m = new MemoryStream(); s.CopyTo(m); m.Position = 0; p.SetStreamSource(m); }
            p.Freeze();
            return p;
        }
        static DependencyProperty C(string n, int i) { return DependencyProperty.Register(n, typeof(Point4D), typeof(GlassFx), new UIPropertyMetadata(new Point4D(), PixelShaderConstantCallback(i))); }
        static readonly DependencyProperty InputP = RegisterPixelShaderSamplerProperty("Input", typeof(GlassFx), 0), SoftP = RegisterPixelShaderSamplerProperty("Soft", typeof(GlassFx), 1, SamplingMode.Bilinear);
        static readonly DependencyProperty SizeP = C("Size", 0), LensP = C("Lens", 1), TintP = C("Tint", 2), MapP = C("Map", 3), TouchP = C("Touch", 4), LookP = C("Look", 5), BoxP = C("Box", 6);

        public GlassFx()
        {
            PixelShader = code;
            foreach (DependencyProperty p in new[] { InputP, SoftP, SizeP, LensP, TintP, MapP, TouchP, LookP, BoxP }) UpdateShaderValue(p);
        }
        // Bộ đổ bóng dùng chung giữ lại mọi tấm kính từng dùng nó, kéo theo cả cửa sổ và ảnh nền (khoảng 7 MB mỗi bảng).
        // Cửa sổ đóng thì phải tự gỡ ra
        public void Release() { PixelShader = null; ClearValue(SoftP); ClearValue(InputP); }
        public Brush Soft { set { SetValue(SoftP, value); } }
        public Point4D Size { set { SetValue(SizeP, value); } }
        public Point4D Lens { set { SetValue(LensP, value); } }
        public Point4D Tint { set { SetValue(TintP, value); } }
        public Point4D Map { set { SetValue(MapP, value); } }
        public Point4D Touch { set { SetValue(TouchP, value); } }
        public Point4D Box { set { SetValue(BoxP, value); } }
        public Point4D Look { set { SetValue(LookP, value); } }

        // Card đồ hoạ không hỗ trợ, hoặc người dùng tắt hiệu ứng trong suốt / bật tương phản cao: dùng nền đặc
        public static bool Usable
        {
            get
            {
                object v = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency", 1);
                return !SystemParameters.HighContrast && !(v is int && (int)v == 0) && RenderCapability.IsPixelShaderVersionSupported(3, 0);
            }
        }
    }
}

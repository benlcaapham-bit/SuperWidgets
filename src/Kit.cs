using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;

namespace SuperWidgets
{
    static class Ui
    {
        public static TextBlock Text(string s, double size, bool bold, Brush b)
        {
            TextBlock t = new TextBlock();
            t.Text = s; t.FontSize = size; t.FontWeight = bold ? FontWeights.SemiBold : FontWeights.Normal; t.Foreground = b;
            t.TextTrimming = TextTrimming.CharacterEllipsis; t.VerticalAlignment = VerticalAlignment.Center; t.IsHitTestVisible = false;
            return t;
        }
        // Đặt phần tử tại toạ độ tuyệt đối trong thẻ
        public static T At<T>(Panel p, T e, double x, double y, double w, double h) where T : FrameworkElement
        {
            e.HorizontalAlignment = HorizontalAlignment.Left; e.VerticalAlignment = VerticalAlignment.Top;
            e.Margin = new Thickness(x, y, 0, 0);
            if (!double.IsNaN(w)) e.Width = w;
            if (!double.IsNaN(h)) e.Height = h;
            // TextBlock không tự canh giữa trong chiều cao cho trước
            TextBlock t = e as TextBlock;
            if (t != null && !double.IsNaN(h)) t.Padding = new Thickness(0, Math.Max(0, Math.Floor((h - t.FontSize * t.FontFamily.LineSpacing) / 2)), 0, 0);
            p.Children.Add(e);
            return e;
        }
        public static Path Icon(string data, Brush b, double stroke)
        {
            Path p = new Path(); p.Data = Geometry.Parse(data); p.IsHitTestVisible = false;
            if (stroke > 0) { p.Stroke = b; p.StrokeThickness = stroke; p.StrokeStartLineCap = p.StrokeEndLineCap = PenLineCap.Round; p.StrokeLineJoin = PenLineJoin.Round; } else p.Fill = b;
            p.HorizontalAlignment = HorizontalAlignment.Center; p.VerticalAlignment = VerticalAlignment.Center;
            return p;
        }
        public static void Fade(UIElement e, double to, double sec, Action done = null)
        {
            DoubleAnimation a = new DoubleAnimation(to, TimeSpan.FromSeconds(SystemParameters.ClientAreaAnimation ? sec : 0));
            a.EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut };
            if (done != null) a.Completed += delegate { done(); };
            e.BeginAnimation(UIElement.OpacityProperty, a);
        }
        static readonly HashSet<UIElement> leaving = new HashSet<UIElement>();
        // Đổi nội dung: cái cũ trượt ra, cái mới trượt vào cùng chiều
        public static void Swap(Panel host, UIElement now, double dx, double dy)
        {
            List<UIElement> old = new List<UIElement>(); foreach (UIElement o in host.Children) old.Add(o);
            foreach (UIElement o in old)
            {
                if (leaving.Contains(o)) continue;
                UIElement x = o; x.IsHitTestVisible = false; leaving.Add(x);
                Slide(x, 0, 0, -dx * 0.6, -dy * 0.6, null);
                Fade(x, 0, 0.16, delegate { if (leaving.Remove(x)) host.Children.Remove(x); });
            }
            leaving.Remove(now);
            host.Children.Add(now);
            now.Opacity = 0; Slide(now, dx, dy, 0, 0, null); Fade(now, 1, 0.24);
        }
        static void Slide(UIElement e, double x0, double y0, double x1, double y1, Action done)
        {
            TranslateTransform t = new TranslateTransform(x0, y0); e.RenderTransform = t;
            new Spring(0, 0.38, 0.86, delegate(double v) { t.X = x0 + (x1 - x0) * v; t.Y = y0 + (y1 - y0) * v; }).To(1);
        }
    }

    // Nút: sáng lên khi rê, lún xuống ngay khi nhấn, bật lại bằng lò xo.
    class Tap : Grid
    {
        public event Action Click;
        readonly Border bg = new Border(); readonly ScaleTransform z = new ScaleTransform(1, 1);
        readonly Spring press, hover; bool down;
        public double Rest;   // độ hiện của nền khi không rê chuột

        public Tap(Brush fill, double radius, double rest)
        {
            Rest = rest; Background = Brushes.Transparent; Cursor = Cursors.Hand;
            bg.Background = fill; bg.CornerRadius = new CornerRadius(radius); bg.Opacity = rest; bg.IsHitTestVisible = false;
            Children.Add(bg);
            RenderTransform = z; RenderTransformOrigin = new Point(0.5, 0.5);
            press = new Spring(0, 0.26, 0.55, delegate(double v) { z.ScaleX = z.ScaleY = 1 - 0.08 * v; });
            hover = new Spring(rest, 0.22, 1, delegate(double v) { bg.Opacity = Math.Max(0, Math.Min(1, v)); });
            MouseEnter += delegate { hover.To(1); };
            MouseLeave += delegate { hover.To(Rest); if (!down) press.To(0); };
            MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; down = true; press.Response = 0.12; press.To(1); CaptureMouse(); };
            MouseLeftButtonUp += delegate(object s, MouseButtonEventArgs e)
            {
                if (!down) return;
                e.Handled = true; down = false; ReleaseMouseCapture(); press.Response = 0.3; press.To(0);
                Point p = e.GetPosition(this);
                if (p.X >= -6 && p.Y >= -6 && p.X <= ActualWidth + 6 && p.Y <= ActualHeight + 6 && Click != null) Click(); // kéo ra ngoài rồi thả = huỷ
            };
            LostMouseCapture += delegate { if (down) { down = false; press.To(0); } };
        }
        public void SetRest(double r) { Rest = r; hover.To(IsMouseOver ? 1 : r); }
    }

    // Chữ số lăn: chỉ ký tự thay đổi mới trượt lên.
    class Roll : StackPanel
    {
        readonly double size; readonly bool bold; readonly Brush brush; string now = "";
        public Roll(double size, bool bold, Brush b) { this.size = size; this.bold = bold; brush = b; Orientation = Orientation.Horizontal; IsHitTestVisible = false; }
        TextBlock Glyph(char c) { TextBlock t = Ui.Text(c.ToString(), size, bold, brush); t.TextTrimming = TextTrimming.None; t.HorizontalAlignment = HorizontalAlignment.Center; return t; }

        public void Set(string s)
        {
            if (s == now) return;
            bool first = now.Length == 0 || now.Length != s.Length || !SystemParameters.ClientAreaAnimation;
            if (first)
            {
                Children.Clear();
                foreach (char c in s) { Grid g = new Grid(); g.Children.Add(Glyph(c)); Children.Add(g); }
            }
            else
                for (int i = 0; i < s.Length; i++)
                {
                    if (s[i] == now[i]) continue;
                    Grid g = (Grid)Children[i]; TextBlock old = (TextBlock)g.Children[g.Children.Count - 1], fresh = Glyph(s[i]);
                    while (g.Children.Count > 1) g.Children.RemoveAt(0);
                    g.Children.Add(fresh);
                    TranslateTransform a = new TranslateTransform(), b = new TranslateTransform(0, size * 0.55);
                    old.RenderTransform = a; fresh.RenderTransform = b; fresh.Opacity = 0;
                    Spring m = new Spring(0, 0.42, 0.8, delegate(double v) { a.Y = -size * 0.55 * v; b.Y = size * 0.55 * (1 - v); old.Opacity = Math.Max(0, 1 - v * 1.8); fresh.Opacity = Math.Max(0, Math.Min(1, v * 1.6 - 0.3)); });
                    m.Done = delegate { g.Children.Remove(old); };
                    m.To(1);
                }
            now = s;
        }
    }

    // Thanh chọn: phần đang chọn trượt sang như một giọt gel.
    class Segments : Grid
    {
        public event Action<int> Changed;
        readonly Border thumb = new Border(); readonly TranslateTransform at = new TranslateTransform(); readonly ScaleTransform gel = new ScaleTransform(1, 1);
        readonly Spring pos; readonly TextBlock[] label; readonly double cell; readonly Palette pal; int sel;

        public Segments(Palette pal, string[] names, int selected, double w, double h, double font)
        {
            this.pal = pal; sel = selected; Width = w; Height = h; cell = w / names.Length; label = new TextBlock[names.Length];
            Background = Brushes.Transparent;
            Border track = new Border(); track.CornerRadius = new CornerRadius(h / 2); track.Background = pal.Fill; Children.Add(track);
            thumb.Width = cell - 4; thumb.Height = h - 4; thumb.HorizontalAlignment = HorizontalAlignment.Left; thumb.CornerRadius = new CornerRadius((h - 4) / 2); thumb.Background = pal.Thumb;
            TransformGroup tg = new TransformGroup(); tg.Children.Add(gel); tg.Children.Add(at); thumb.RenderTransform = tg; thumb.RenderTransformOrigin = new Point(0.5, 0.5);
            Children.Add(thumb);
            for (int i = 0; i < names.Length; i++)
            {
                int k = i;
                Grid g = new Grid(); g.Background = Brushes.Transparent; g.Cursor = Cursors.Hand; g.Width = cell; g.HorizontalAlignment = HorizontalAlignment.Left; g.Margin = new Thickness(i * cell, 0, 0, 0);
                label[i] = Ui.Text(names[i], font, true, i == sel ? pal.Text : pal.Dim); label[i].HorizontalAlignment = HorizontalAlignment.Center;
                g.Children.Add(label[i]); Children.Add(g);
                g.MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; if (k == sel) return; Select(k); if (Changed != null) Changed(k); };
            }
            pos = new Spring(sel, 0.34, 0.74, delegate(double v)
            {
                at.X = 2 + v * cell;
                double stretch = Math.Min(0.22, Math.Abs(pos.Velocity) * 0.022);
                gel.ScaleX = 1 + stretch; gel.ScaleY = 1 - stretch * 0.45;
            });
            at.X = 2 + sel * cell;
        }
        public int Selected { get { return sel; } }
        public void Select(int i) { sel = i; for (int k = 0; k < label.Length; k++) label[k].Foreground = k == i ? pal.Text : pal.Dim; pos.To(i); }
        public void Rename(int i, string s) { if (label[i].Text != s) label[i].Text = s; }
    }

    // Công tắc kiểu iOS.
    class Switch : Grid
    {
        public event Action<bool> Changed;
        readonly Spring pos, squeeze; readonly Border on = new Border(), knob = new Border(); bool value;
        public Switch(Palette pal, bool v)
        {
            value = v; Width = 46; Height = 27; Cursor = Cursors.Hand; Background = Brushes.Transparent;
            Border off = new Border(); off.CornerRadius = on.CornerRadius = new CornerRadius(13.5); off.Background = pal.Track; on.Background = new SolidColorBrush(Color.FromRgb(48, 196, 96));
            knob.Height = 23; knob.Width = 23; knob.CornerRadius = new CornerRadius(11.5); knob.Background = Brushes.White; knob.HorizontalAlignment = HorizontalAlignment.Left;
            knob.Effect = new System.Windows.Media.Effects.DropShadowEffect { BlurRadius = 5, ShadowDepth = 1, Opacity = 0.28, Direction = 270 };
            Children.Add(off); Children.Add(on); Children.Add(knob);
            Action draw = null;
            pos = new Spring(v ? 1 : 0, 0.32, 0.76, delegate { draw(); });
            squeeze = new Spring(0, 0.2, 1, delegate { draw(); });
            draw = delegate { double p = Math.Max(-0.05, Math.Min(1.05, pos.Value)), w = 23 + 5 * squeeze.Value; knob.Width = w; knob.Margin = new Thickness(2 + p * (42 - w), 0, 0, 0); on.Opacity = Math.Max(0, Math.Min(1, pos.Value)); };
            draw();
            MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; squeeze.To(1); CaptureMouse(); };
            MouseLeftButtonUp += delegate(object s, MouseButtonEventArgs e) { if (!IsMouseCaptured) return; e.Handled = true; ReleaseMouseCapture(); Set(!value); if (Changed != null) Changed(value); };
            LostMouseCapture += delegate { squeeze.To(0); };
        }
        public void Set(bool v) { value = v; pos.To(v ? 1 : 0); }
    }

    // Thanh mức; nếu Drag khác null thì là thanh trượt, dày lên khi rê chuột.
    class Meter : Grid
    {
        readonly Border fill = new Border(), track = new Border(); readonly Spring v, fat; readonly double w, thin;
        public Action<double, bool> Drag; // giá trị 0..1, đã thả chưa
        public bool Held { get { return IsMouseCaptured; } }

        public Meter(Brush back, Brush front, double w, double thin, bool slider)
        {
            this.w = w; this.thin = thin; Width = w; Height = slider ? 22 : thin; Background = slider ? Brushes.Transparent : null;
            foreach (Border b in new[] { track, fill }) { b.Height = thin; b.CornerRadius = new CornerRadius(thin / 2); b.VerticalAlignment = VerticalAlignment.Center; Children.Add(b); }
            track.Background = back; fill.Background = front; fill.HorizontalAlignment = HorizontalAlignment.Left; fill.Width = 0;
            v = new Spring(0, 0.45, 1, delegate(double x) { fill.Width = Math.Max(0, Math.Min(1, x)) * w; });
            fat = new Spring(0, 0.24, 0.8, delegate(double x) { double h = thin * (1 + 0.8 * x); track.Height = fill.Height = h; track.CornerRadius = fill.CornerRadius = new CornerRadius(h / 2); });
            if (!slider) return;
            Cursor = Cursors.Hand;
            MouseEnter += delegate { fat.To(1); }; MouseLeave += delegate { if (!Held) fat.To(0); };
            MouseLeftButtonDown += delegate(object s, MouseButtonEventArgs e) { e.Handled = true; CaptureMouse(); Pull(e, false); };
            MouseMove += delegate(object s, MouseEventArgs e) { if (Held) Pull(e, false); };
            MouseLeftButtonUp += delegate(object s, MouseButtonEventArgs e) { if (!Held) return; e.Handled = true; Pull(e, true); ReleaseMouseCapture(); if (!IsMouseOver) fat.To(0); };
        }
        void Pull(MouseEventArgs e, bool done) { double x = Math.Max(0, Math.Min(1, e.GetPosition(this).X / w)); v.Response = 0.08; v.To(x); if (Drag != null) Drag(x, done); }
        public void Set(double x) { if (Held || Math.Abs(x - v.Target) < 0.002) return; v.Response = 0.36; v.To(Math.Max(0, Math.Min(1, x))); }
        public Brush Front { set { fill.Background = value; } }
    }
}

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Forms = System.Windows.Forms;
using Brushes = System.Windows.Media.Brushes;
using Point = System.Drawing.Point;

namespace SuperWidgets
{
    // Cửa sổ kính nổi trên cùng (menu, bảng cài đặt, hộp thoại). Nền là ảnh chụp phần màn hình phía sau lúc mở.
    class GlassPopup : GlassWindow
    {
        [DllImport("user32")] static extern bool SetForegroundWindow(IntPtr h);
        public bool Outside { get; private set; } // đóng vì bấm ra ngoài
        protected bool Sticky;     // hộp thoại: không tự đóng khi bấm ra ngoài
        public static DateTime LostAt; static GlassPopup open;
        public static bool Any { get { return open != null && !open.Leaving; } }
        public static void CloseOpen() { if (open != null && !open.Sticky) open.Dismiss(); }
        public GlassPopup(double w, double h, double radius, double zoom = 1) : base(w, h, radius, zoom)
        {
            Topmost = true; ShowActivated = true; Title = "SuperWidgets";
            Deactivated += delegate { if (!Sticky && !Leaving) { LostAt = DateTime.UtcNow; Outside = true; Dismiss(); } };
            PreviewKeyDown += delegate(object s, KeyEventArgs e) { if (Leaving) e.Handled = true; };
            Closed += delegate { if (open == this) open = before != null && !before.Leaving ? before : null; };
            PreviewKeyDown += delegate(object s, KeyEventArgs e) { if (e.Key == Key.Escape) { e.Handled = true; Escape(); } };
        }
        protected override int ExStyle { get { return 0x80; } }
        protected virtual void Escape() { Dismiss(); }
        GlassPopup before; // cửa sổ mở ra cửa sổ này (ví dụ Start mở menu con)
        public virtual void Dismiss() { if (!Leaving) Leave(null); }

        public void OpenAt(int x, int y) { Open(x, y); }
        // Mở từ con trỏ, lật hướng nếu sát mép
        public void Popup(Point at)
        {
            System.Drawing.Size s = CardPx.Size; Rectangle a = Forms.Screen.FromPoint(at).WorkingArea; int e = (int)(10 * Dpi);
            int x = at.X + s.Width > a.Right - e ? Math.Max(a.Left + e, Math.Min(a.Right - e, at.X) - s.Width) : at.X;
            int y = at.Y + s.Height > a.Bottom - e ? Math.Max(a.Top + e, Math.Min(a.Bottom - e, at.Y) - s.Height) : at.Y;
            Open(x, y);
        }
        public void Center()
        {
            System.Drawing.Size s = CardPx.Size; Rectangle a = Forms.Screen.FromPoint(Forms.Cursor.Position).WorkingArea;
            Open(a.X + (a.Width - s.Width) / 2, a.Y + (a.Height - s.Height) * 2 / 5);
        }

        void Open(int x, int y)
        {
            X = x; Y = y; before = open; open = this;
            Rectangle scr = Forms.Screen.FromRectangle(CardPx).Bounds, r = Rectangle.Intersect(Rectangle.Inflate(CardPx, 80, 80), scr);
            using (Bitmap b = new Bitmap(r.Width, r.Height, System.Drawing.Imaging.PixelFormat.Format32bppRgb))
            {
                try { using (Graphics g = Graphics.FromImage(b)) g.CopyFromScreen(r.X, r.Y, 0, 0, b.Size); }
                catch (System.ComponentModel.Win32Exception) { }
                SetBackdrop(new Backdrop(b, r));
            }
            Show(); MoveCard(x, y);
            SetForegroundWindow(Hwnd); Activate();
            Appear();
        }

        protected Tap Line(string text, double y, Action act, bool danger = false)
        {
            Tap t = Ui.At(Root, new Tap(Pal.Fill, 11, 0), 8, y, Root.Width - 16, 34);
            TextBlock l = Ui.Text(text, 13.5, false, danger ? new SolidColorBrush(System.Windows.Media.Color.FromRgb(232, 72, 72)) : Pal.Text); l.Margin = new Thickness(12, 0, 8, 1);
            t.Children.Add(l);
            t.Click += delegate { Leave(act); }; // đợi menu tan hẳn để không lọt vào nền kính của hộp thoại kế tiếp
            return t;
        }
    }

    // Menu chuột phải
    class GlassMenu : GlassPopup
    {
        public GlassMenu(List<KeyValuePair<string, Action>> items) : base(228, 16 + items.Count * 34, 19)
        {
            for (int i = 0; i < items.Count; i++)
            {
                Tap t = Line(items[i].Key, 8 + i * 34, items[i].Value ?? delegate { });
                if (items[i].Value == null) { t.IsHitTestVisible = false; t.Opacity = 0.45; }
            }
        }
    }

    class SettingsPanel : GlassPopup
    {
        const double W = 340, High = 967;
        const string Off = "Phần tìm file đang tắt hoặc đang mở lại. Hãy bật \"Tìm file trên máy\" hoặc thử lại sau một phút.";
        public SettingsPanel(Host h) : base(W, High, 30, Math.Min(1, (Forms.Screen.FromPoint(Forms.Cursor.Position).WorkingArea.Height / Dpi - 24) / High)) // màn hình thấp thì thu nhỏ cho vừa
        {
            TextBlock title = Ui.At(Root, Ui.Text("SuperWidgets", 19, true, Pal.Text), 22, 16, 200, 30);
            double y = 56;
            Head("Widget", ref y);
            for (int i = 0; i < Host.All.GetLength(0); i++) { string id = Host.All[i, 0]; Row(Host.All[i, 1], h.IsOn(id), ref y, delegate(bool v) { h.Toggle(id, v); }); }
            y += 8; Head("Dynamic Island", ref y);
            Row("Viên kính ở mép trên", Config.On("on.island", true), ref y, delegate(bool v) { Config.Set("on.island", v); h.RebuildIsland(); });
            Row("Tự cất khi bị che", Config.On("islandhide", true), ref y, delegate(bool v) { Config.Set("islandhide", v); });
            y += 8; Head("Dock", ref y);
            Row("Thanh dock", h.DockOn, ref y, delegate(bool v) { Config.Set("on.dock", v); h.RebuildDock(); });
            Row("Tự ẩn dock khi không dùng", Config.On("dockhide", true), ref y, delegate(bool v) { Config.Set("dockhide", v); h.PlaceDock(); });
            Row("Ẩn taskbar của Windows", Config.On("hidebar", true), ref y, delegate(bool v) { Config.Set("hidebar", v); h.HideTaskbar(); });
            Row("Menu Start kính", Config.On("start", true), ref y, delegate(bool v) { Config.Set("start", v); h.UseStart(); });
            Row("Alt + Tab kính", Config.On("alttab", true), ref y, delegate(bool v) { Config.Set("alttab", v); h.UseTabs(); });
            y += 8; Head("Tìm file", ref y);
            Row("Tìm file trên máy", Config.On("find", true), ref y, delegate(bool v) { Config.Set("find", v); h.UseFind(); });
            Tap scan = Ui.At(Root, new Tap(Pal.Fill, 16, 0.8), 20, y + 2, 120, 32); Mid(scan, "Quét lại"); scan.Click += delegate { h.Notify("Tìm file", FindFiles.Rescan() ? "Đang quét lại các ổ đĩa. Trong lúc đó vẫn tìm được như thường." : Off); };
            Tap full = Ui.At(Root, new Tap(Pal.Fill, 16, 0.8), 150, y + 2, W - 170, 32); Mid(full, "Quét cả thư mục bị chặn"); full.Click += delegate { if (!FindFiles.Ready) { h.Notify("Tìm file", Off); return; } FindFiles.Allow(); Dismiss(); Leave(delegate { FindFiles.Full(); }); }; y += 40;
            y += 8; Head("Cỡ", ref y);
            int[] sizes = { 85, 100, 115, 130 }; int now = Math.Max(0, Array.IndexOf(sizes, Config.Int("scale", 100)));
            Segments sz = Ui.At(Root, new Segments(Pal, new[] { "Nhỏ", "Vừa", "Lớn", "Rất lớn" }, now, W - 40, 32, 12.5), 20, y, W - 40, 32);
            sz.Changed += delegate(int i) { h.SetScale(sizes[i]); }; y += 42;
            Head("Màu kính", ref y);
            string[] tones = { "auto", "light", "dark" };
            Segments tn = Ui.At(Root, new Segments(Pal, new[] { "Tự động", "Sáng", "Tối" }, Math.Max(0, Array.IndexOf(tones, Config.Get("tone", "auto"))), W - 40, 32, 12.5), 20, y, W - 40, 32);
            tn.Changed += delegate(int i) { h.SetTone(tones[i]); }; y += 46;
            Row("Khoá vị trí", Config.On("lock", false), ref y, delegate(bool v) { Config.Set("lock", v); });
            Row("Ẩn icon gốc của Windows", h.IconsHidden, ref y, delegate(bool v) { Config.Set("hideicons", v); h.ShowIcons(!v); });
            Row("Khởi động cùng Windows", h.AutoStart, ref y, delegate(bool v) { h.AutoStart = v; });
            y += 8;
            Tap reset = Ui.At(Root, new Tap(Pal.Fill, 17, 0.8), 20, y, 180, 34); Mid(reset, "Vị trí mặc định"); reset.Click += h.ResetLayout;
            Tap quit = Ui.At(Root, new Tap(Pal.Fill, 17, 0.8), 210, y, W - 230, 34); Mid(quit, "Thoát"); quit.Click += delegate { Dismiss(); h.Quit(); };
        }
        void Mid(Tap t, string s) { TextBlock l = Ui.Text(s, 13, true, Pal.Text); l.HorizontalAlignment = HorizontalAlignment.Center; t.Children.Add(l); }
        void Head(string s, ref double y) { Ui.At(Root, Ui.Text(s, 12, true, Pal.Dim), 22, y, 200, 18); y += 22; }
        void Row(string s, bool v, ref double y, Action<bool> set)
        {
            Ui.At(Root, Ui.Text(s, 14, false, Pal.Text), 22, y, W - 110, 34);
            Switch w = Ui.At(Root, new Switch(Pal, v), W - 20 - 46, y + 3.5, 46, 27); w.Changed += set; y += 35;
        }
    }

    // Hộp thoại nhập tên hoặc báo lỗi
    class GlassDialog : GlassPopup
    {
        GlassDialog(string title, string text, string input, string ok, Action<string> act) : base(380, input == null ? 156 : 164, 28)
        {
            Sticky = true;
            Ui.At(Root, Ui.Text(title, 17, true, Pal.Text), 24, 18, 332, 26);
            TextBox box = null;
            if (input == null) { TextBlock t = Ui.At(Root, Ui.Text(text, 13, false, Pal.Dim), 24, 48, 332, 48); t.Padding = new Thickness(0); t.TextWrapping = TextWrapping.Wrap; t.VerticalAlignment = VerticalAlignment.Top; }
            else
            {
                Border b = Ui.At(Root, new Border(), 22, 54, 336, 38); b.CornerRadius = new CornerRadius(12); b.Background = Pal.Fill;
                box = new TextBox { Text = input, FontSize = 14.5, Background = Brushes.Transparent, BorderThickness = new Thickness(0), Foreground = Pal.Text, CaretBrush = Pal.Text, VerticalContentAlignment = VerticalAlignment.Center, Margin = new Thickness(10, 0, 10, 0) };
                b.Child = box;
                int dot = input.LastIndexOf('.');
                Loaded += delegate { box.Focus(); box.Select(0, dot > 0 ? dot : input.Length); };
            }
            Action go = delegate { if (Leaving) return; string v = box == null ? null : box.Text; Dismiss(); if (act != null) act(v); };
            double y = Root.Height - 52;
            Tap yes = Ui.At(Root, new Tap(Pal.Accent, 17, 1), Root.Width - 22 - 104, y, 104, 34); yes.Click += go;
            TextBlock l = Ui.Text(ok, 13, true, Pal.OnAccent); l.HorizontalAlignment = HorizontalAlignment.Center; yes.Children.Add(l);
            if (input != null)
            {
                Tap no = Ui.At(Root, new Tap(Pal.Fill, 17, 0.8), Root.Width - 22 - 104 - 92, y, 84, 34); no.Click += Dismiss;
                TextBlock n = Ui.Text("Huỷ", 13, true, Pal.Text); n.HorizontalAlignment = HorizontalAlignment.Center; no.Children.Add(n);
            }
            KeyDown += delegate(object s, KeyEventArgs e) { if (e.Key == Key.Enter) { e.Handled = true; go(); } };
        }
        public static void Ask(string title, string input, string ok, Action<string> act) { new GlassDialog(title, null, input, ok, act).Center(); }
        public static void Say(string text) { new GlassDialog("Chưa làm được", text, null, "Đã hiểu", null).Center(); }
    }
}

using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Forms = System.Windows.Forms;

namespace SuperWidgets
{
    // Nghe Alt + Tab ở luồng riêng. Chỉ nhìn Tab, Alt, và khi bảng đang mở thì thêm Esc với mũi tên; không ghi lại gì.
    static class TabKey
    {
        delegate IntPtr Proc(int code, IntPtr w, IntPtr l);
        [DllImport("user32", SetLastError = true)] static extern IntPtr SetWindowsHookExW(int id, Proc p, IntPtr mod, uint tid);
        [DllImport("user32")] static extern bool UnhookWindowsHookEx(IntPtr h);
        [DllImport("user32")] static extern IntPtr CallNextHookEx(IntPtr h, int code, IntPtr w, IntPtr l);
        [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern IntPtr GetModuleHandleW(string n);
        [DllImport("user32")] static extern int GetMessageW(out MSG m, IntPtr h, uint a, uint b);
        [DllImport("user32")] static extern bool PeekMessageW(out MSG m, IntPtr h, uint a, uint b, uint remove);
        [DllImport("user32")] static extern bool PostThreadMessageW(uint tid, uint m, IntPtr w, IntPtr l);
        [DllImport("user32")] static extern bool PostMessageW(IntPtr h, int m, IntPtr w, IntPtr l);
        [DllImport("kernel32")] static extern uint GetCurrentThreadId();
        [DllImport("user32")] static extern void keybd_event(byte vk, byte scan, int f, IntPtr x);
        [DllImport("user32")] static extern bool RegisterHotKey(IntPtr h, int id, uint mod, uint vk);
        [DllImport("user32")] static extern bool UnregisterHotKey(IntPtr h, int id);
        [DllImport("user32")] static extern short GetAsyncKeyState(int vk);
        [StructLayout(LayoutKind.Sequential)] struct MSG { public IntPtr h; public uint msg; public IntPtr w, l; public uint t; public int x, y; }

        public const int HotId = 0x5358, Msg = 0x8054; // HotId và HotId + 1 (kèm Shift)
        static readonly ConcurrentQueue<TabRun> waiting = new ConcurrentQueue<TabRun>();
        static Proc keep; static Thread thread; static uint tid; static byte signal; static IntPtr ear;

        static bool Held(int vk) { return GetAsyncKeyState(vk) < 0; }
        public static bool AltHeld { get { return Held(0x12); } }

        public static void On(IntPtr hear)
        {
            if (thread != null) return;
            ear = hear; signal = 0;
            // Đi vòng qua một phím nóng không bàn phím nào có, để Windows cho phép app đổi cửa sổ đang dùng
            foreach (byte k in new byte[] { 0x86, 0x84, 0x83, 0x82, 0x87 })
            {
                if (!RegisterHotKey(ear, HotId, 0x4001, k)) continue;
                if (RegisterHotKey(ear, HotId + 1, 0x4005, k)) { signal = k; break; }
                UnregisterHotKey(ear, HotId);
            }
            if (signal == 0) return; // không giành được phím nóng: để nguyên Alt + Tab của Windows
            ManualResetEvent ready = new ManualResetEvent(false);
            thread = new Thread(delegate()
            {
                MSG m; tid = GetCurrentThreadId(); PeekMessageW(out m, IntPtr.Zero, 0, 0, 0); // tạo hàng đợi trước khi ai đó gửi tin
                TabLogic logic = new TabLogic { Begin = Begin, Changed = delegate { PostMessageW(ear, Msg, IntPtr.Zero, IntPtr.Zero); } };
                keep = delegate(int code, IntPtr w, IntPtr l)
                {
                    if (code == 0)
                    {
                        int vk = Marshal.ReadInt32(l), f = Marshal.ReadInt32(l, 8);
                        if (logic.Key(vk, (f & 0x80) != 0, (f & 0x20) != 0, Held(0x10), Held(0x11) || Held(0x5B) || Held(0x5C), Environment.TickCount & int.MaxValue)) return new IntPtr(1);
                    }
                    return CallNextHookEx(IntPtr.Zero, code, w, l);
                };
                IntPtr h = SetWindowsHookExW(13, keep, GetModuleHandleW(null), 0);
                ready.Set();
                while (h != IntPtr.Zero && GetMessageW(out m, IntPtr.Zero, 0, 0) > 0) { }
                if (h != IntPtr.Zero) UnhookWindowsHookEx(h);
            });
            thread.IsBackground = true; thread.Priority = ThreadPriority.Highest; thread.Start(); ready.WaitOne();
        }

        public static void Off()
        {
            if (thread == null) return;
            UnregisterHotKey(ear, HotId); UnregisterHotKey(ear, HotId + 1);
            PostThreadMessageW(tid, 0x12, IntPtr.Zero, IntPtr.Zero); thread.Join(1000); thread = null;
        }

        static void Begin(TabRun r)
        {
            waiting.Enqueue(r);
            // 0xE8 không gán cho phím nào: app đang dùng thấy Alt đi kèm phím khác nên không bật thanh menu khi thả Alt
            keybd_event(0xE8, 0, 0, IntPtr.Zero); keybd_event(0xE8, 0, 2, IntPtr.Zero);
            keybd_event(signal, 0, 0, IntPtr.Zero); keybd_event(signal, 0, 2, IntPtr.Zero);
        }

        // hot: phím nóng vừa tới. Nếu nó bị lạc mất thì vẫn xử lý khi đã thả phím.
        public static TabRun Next(bool hot)
        {
            TabRun r;
            if (!waiting.TryPeek(out r) || !(hot || r.Done || r.Cancel)) return null;
            waiting.TryDequeue(out r); return r;
        }
    }

    // Thứ tự dùng gần đây của các cửa sổ.
    static class Recent
    {
        [DllImport("user32")] static extern void SwitchToThisWindow(IntPtr h, bool alt);
        [DllImport("user32")] static extern IntPtr GetLastActivePopup(IntPtr h);
        static readonly List<IntPtr> order = new List<IntPtr>();

        public static void Seen(IntPtr h)
        {
            h = Windows0.Owner(h); // hộp thoại thì tính cho cửa sổ chính của nó
            if (h == IntPtr.Zero || Windows0.Mine(h) || Dock.Shellish(h)) return;
            order.Remove(h); order.Insert(0, h);
        }

        // current: cửa sổ đầu danh sách chính là cửa sổ đang dùng
        public static List<Win> List(out bool current)
        {
            IntPtr f = Windows0.GetForegroundWindow(); Seen(f); f = Windows0.Owner(f);
            order.RemoveAll(delegate(IntPtr h) { return !Windows0.IsWindow(h); });
            List<Win> all = Windows0.List(), r = new List<Win>();
            foreach (IntPtr h in order) { Win w = all.Find(delegate(Win q) { return q.H == h; }); if (w != null) { r.Add(w); all.Remove(w); } }
            r.AddRange(all); // chưa dùng lần nào từ lúc app chạy: theo thứ tự xếp lớp
            current = r.Count > 0 && r[0].H == f;
            return r;
        }

        public static void Go(IntPtr h)
        {
            IntPtr p = Windows0.IsIconic(h) ? h : GetLastActivePopup(h); // đang mở hộp thoại thì đưa hộp thoại lên
            bool small = Windows0.IsIconic(h);
            Windows0.Activate(p != IntPtr.Zero && Windows0.IsWindowVisible(p) ? p : h); Seen(h);
            if (!small) return;
            // Cửa sổ chạy quyền quản trị bỏ qua lệnh phóng lên của app thường: nhờ Windows chuyển hộ
            DispatcherTimer t = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(150) }; t.Tick += delegate { t.Stop(); if (Windows0.IsIconic(h)) SwitchToThisWindow(h, true); }; t.Start();
        }
    }

    // Bảng kính thay Alt + Tab. Cửa sổ được dựng sẵn một lần rồi dùng lại, vẽ thẳng bằng card đồ hoạ (không phải cửa sổ "layered"
    // phải chép ngược từng khung về RAM), và ảnh thu nhỏ do Windows (DWM) ghép trực tiếp nên có ngay, không phải chụp từng cửa sổ.
    class Switcher : GlassWindow
    {
        [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
        [StructLayout(LayoutKind.Sequential)] struct SIZE { public int W, H; }
        [StructLayout(LayoutKind.Sequential, Pack = 1)] struct PROPS { public int Flags; public RECT Dest, Source; public byte Opacity; public int Visible, ClientOnly; }
        [StructLayout(LayoutKind.Sequential)] struct BLUR { public int Flags, Enable; public IntPtr Region; public int Max; }
        [DllImport("dwmapi")] static extern int DwmRegisterThumbnail(IntPtr to, IntPtr from, out IntPtr id);
        [DllImport("dwmapi")] static extern int DwmUnregisterThumbnail(IntPtr id);
        [DllImport("dwmapi")] static extern int DwmQueryThumbnailSourceSize(IntPtr id, out SIZE s);
        [DllImport("dwmapi")] static extern int DwmUpdateThumbnailProperties(IntPtr id, ref PROPS p);
        [DllImport("dwmapi")] static extern int DwmEnableBlurBehindWindow(IntPtr h, ref BLUR b);
        [DllImport("gdi32")] static extern IntPtr CreateRectRgn(int a, int b, int c, int d);
        [DllImport("gdi32")] static extern bool DeleteObject(IntPtr h);
        [DllImport("user32")] static extern bool SetForegroundWindow(IntPtr h);
        [DllImport("user32")] static extern int GetWindowLongW(IntPtr h, int i);
        [DllImport("user32")] static extern int SetWindowLongW(IntPtr h, int i, int v);

        class Card { public Win W; public Border Pic; public Image Small, Big; public IntPtr Live; public Rect Box; }

        const int Hold = 60; // bấm rồi thả nhanh hơn chừng này thì chuyển luôn, bảng không hiện (ms)
        const int Away = -30000;
        readonly Thumbs icons; readonly List<Card> cards = new List<Card>(); readonly DispatcherTimer poll = new DispatcherTimer(DispatcherPriority.Input), wait = new DispatcherTimer(DispatcherPriority.Send);
        readonly Border ring = new Border(); readonly TranslateTransform at = new TranslateTransform(); readonly Spring sx, sy;
        TabRun run; TabPlan plan; IntPtr was; bool seen; int sel, moves, rows, turn; Task<Backdrop> behind;

        // Đang có một lượt Alt + Tab
        public bool Busy { get { return run != null; } }

        public Switcher(Thumbs icons) : base(300, 200, 30, 1)
        {
            this.icons = icons; Title = "SuperWidgets Alt+Tab"; Topmost = true; AllowsTransparency = false; Background = Brushes.Transparent;
            ring.CornerRadius = new CornerRadius(18); ring.Background = Pal.Fill; ring.BorderBrush = Pal.Accent; ring.BorderThickness = new Thickness(2); ring.IsHitTestVisible = false; ring.RenderTransform = at;
            sx = new Spring(0, 0.16, 0.92, delegate(double v) { at.X = v; }); sy = new Spring(0, 0.16, 0.92, delegate(double v) { at.Y = v; });
            // Đang giữ Alt: mọi phím còn lọt tới đây đều bỏ qua, để Windows không mở menu hệ thống của bảng
            PreviewKeyDown += delegate(object s, KeyEventArgs e) { e.Handled = true; }; PreviewKeyUp += delegate(object s, KeyEventArgs e) { e.Handled = true; };
            Deactivated += delegate { if (seen) Finish(); }; // bấm ra ngoài
            MouseDown += delegate(object s, MouseButtonEventArgs e) { if (run != null && !CardPx.Contains(Forms.Cursor.Position)) Cancel(); };
            // Thả Alt lúc Windows không cho app nghe phím (hộp thoại quyền, màn hình khoá) thì vẫn phải biết
            poll.Interval = TimeSpan.FromMilliseconds(60); poll.Tick += delegate { Sync(); if (run != null && !TabKey.AltHeld) Commit(); };
            wait.Tick += delegate { wait.Stop(); Reveal(); };
            Closing += delegate(object s, System.ComponentModel.CancelEventArgs e) { if (!Leaving) e.Cancel = true; };
            X = Away; Y = Away; Show(); MoveCard(Away, Away);
        }
        // Lúc nằm chờ hoặc đang tan thì không được nhận tiêu điểm, kẻo bàn phím rơi vào một cửa sổ không ai thấy
        const int Quiet = 0x08000000;
        protected override int ExStyle { get { return 0x80 | Quiet; } }
        void Mute(bool on) { int x = GetWindowLongW(Hwnd, -20); SetWindowLongW(Hwnd, -20, on ? x | Quiet : x & ~Quiet); }
        protected override IntPtr Hook(IntPtr h, int msg, IntPtr w, IntPtr l, ref bool done)
        {
            if (msg == 0x21 && run == null) { done = true; return new IntPtr(4); } // bấm trúng lúc đang tan: bỏ qua cú bấm
            return IntPtr.Zero;
        }
        protected override void OnSourceInitialized(EventArgs e)
        {
            base.OnSourceInitialized(e);
            // Nền trong suốt theo từng điểm ảnh, do DWM ghép
            HwndSource.FromHwnd(Hwnd).CompositionTarget.BackgroundColor = Colors.Transparent;
            IntPtr r = CreateRectRgn(0, 0, -1, -1); BLUR b = new BLUR { Flags = 3, Enable = 1, Region = r }; DwmEnableBlurBehindWindow(Hwnd, ref b); DeleteObject(r);
        }

        // Nạp sẵn icon và mã vẽ lúc máy rảnh, để lần bấm đầu tiên cũng nhanh
        public void Warm()
        {
            if (Busy || seen) return;
            foreach (Win w in Windows0.List()) Art(w);
            bool c; List<Win> l = Recent.List(out c); if (l.Count > 0) { Fill(l, TabPlan.For(l.Count, 1200, 700)); Clear(); }
        }
        public void End() { Finish(); Leave(null); }

        public void Begin(TabRun r)
        {
            bool current; List<Win> l = Recent.List(out current);
            if (r.Cancel || l.Count == 0) { r.Closed = true; return; }
            if (r.Done) { r.Closed = true; Recent.Go(l[TabPlan.Start(l.Count, current, r.First, r.Moves)].H); return; }
            Forms.Screen on = Forms.Screen.FromPoint(Forms.Cursor.Position); System.Drawing.Rectangle a = on.WorkingArea, full = on.Bounds;
            was = Windows0.GetForegroundWindow(); run = r; turn++; moves = r.Moves; rows = r.Rows;
            TabPlan p = TabPlan.For(l.Count, a.Width / Dpi * 0.86, a.Height / Dpi * 0.86); sel = TabPlan.Start(p.Count, current, r.First, moves);
            bool again = seen; // bảng cũ đang tan dở: dùng tiếp ngay tại chỗ, nền kính giữ nguyên vì chụp lại sẽ dính chính nó
            if (again) Clear();
            Fill(l, p); sx.Jump(p.X(sel)); sy.Jump(p.Y(sel));
            int w = (int)Math.Round(p.W * Dpi), h = (int)Math.Round(p.H * Dpi), x = a.X + (a.Width - w) / 2, y = a.Y + (a.Height - h) * 2 / 5;
            place = new System.Drawing.Point(x, y);
            System.Drawing.Rectangle area = System.Drawing.Rectangle.Intersect(System.Drawing.Rectangle.Inflate(new System.Drawing.Rectangle(x, y, w, h), 80, 80), full);
            if (!again || behind == null) behind = Task.Factory.StartNew(delegate { return Look(area); });
            poll.Start();
            if (again) Reveal(); else { wait.Interval = TimeSpan.FromMilliseconds(Math.Max(1, Hold - r.Age)); wait.Start(); }
        }
        System.Drawing.Point place;

        // Chụp nền ở luồng khác, trong lúc còn đợi xem người dùng có thả phím ngay không
        static Backdrop Look(System.Drawing.Rectangle r)
        {
            using (System.Drawing.Bitmap b = new System.Drawing.Bitmap(r.Width, r.Height, System.Drawing.Imaging.PixelFormat.Format32bppRgb))
            {
                try { using (System.Drawing.Graphics g = System.Drawing.Graphics.FromImage(b)) g.CopyFromScreen(r.X, r.Y, 0, 0, b.Size); }
                catch (Win32Exception) { } // màn hình đang khoá
                return new Backdrop(r, b);
            }
        }

        void Reveal()
        {
            if (run == null) return;
            if (!behind.IsCompleted) { int t = turn; behind.ContinueWith(delegate { Dispatcher.BeginInvoke(DispatcherPriority.Send, (Action)delegate { if (t == turn) Reveal(); }); }); return; }
            Sync(); if (run == null) return;
            MoveCard(place.X, place.Y); // tới chỗ trước rồi mới chọn sáng tối theo nền ở đó
            if (!seen) Untone();
            if (behind.IsFaulted) { Debug.WriteLine(behind.Exception); behind = null; } else SetBackdrop(behind.Result);
            seen = true; Mute(false); SetForegroundWindow(Hwnd); Activate();
            show.Response = 0.2; show.Damping = 1; show.Done = null; show.To(1); Reflex();
        }

        void Fill(List<Win> wins, TabPlan p)
        {
            plan = p; Resize(p.W, p.H); Root.Children.Clear(); cards.Clear();
            ring.Width = p.CardW; ring.Height = p.CardH; ring.HorizontalAlignment = HorizontalAlignment.Left; ring.VerticalAlignment = VerticalAlignment.Top; Root.Children.Add(ring);
            for (int i = 0; i < p.Count; i++)
            {
                int k = i; Card c = new Card { W = wins[i] }; cards.Add(c); double x = p.X(i), y = p.Y(i);
                Tap t = Ui.At(Root, new Tap(Pal.Fill, 18, 0), x, y, p.CardW, p.CardH);
                c.Small = Ui.At(t, new Image(), 11, 8, 20, 20); c.Small.IsHitTestVisible = false; RenderOptions.SetBitmapScalingMode(c.Small, BitmapScalingMode.HighQuality);
                Ui.At(t, Ui.Text(c.W.Title, 12.5, true, Pal.Text), 38, 2, p.CardW - 50, TabPlan.Head - 2);
                t.Click += delegate { if (run == null) return; Select(k); Commit(); };
                Rect room = new Rect(x + 8, y + TabPlan.Head, p.CardW - 16, p.PicH); SIZE z;
                if (!Windows0.IsIconic(c.W.H) && DwmRegisterThumbnail(Hwnd, c.W.H, out c.Live) == 0 && DwmQueryThumbnailSourceSize(c.Live, out z) == 0 && z.W > 0 && z.H > 0)
                {
                    double s = Math.Min(room.Width / z.W, room.Height / z.H), w = z.W * s, h = z.H * s;
                    c.Box = new Rect(room.X + (room.Width - w) / 2, room.Y + (room.Height - h) / 2, w, h);
                }
                else
                {
                    Unhook(c); // cửa sổ đang thu nhỏ thì không có hình, dùng icon lớn
                    c.Pic = Ui.At(t, new Border(), 8, TabPlan.Head, room.Width, room.Height); c.Pic.CornerRadius = new CornerRadius(12); c.Pic.IsHitTestVisible = false; c.Pic.Background = Pal.Fill;
                    c.Big = new Image { Width = 44, Height = 44 }; RenderOptions.SetBitmapScalingMode(c.Big, BitmapScalingMode.HighQuality); c.Pic.Child = c.Big;
                }
            }
            Pictures();
        }
        static void Unhook(Card c) { if (c.Live != IntPtr.Zero) DwmUnregisterThumbnail(c.Live); c.Live = IntPtr.Zero; }
        void Clear() { foreach (Card c in cards) Unhook(c); }

        // Kính phóng nhẹ và rõ dần khi hiện: ảnh thu nhỏ đi theo đúng từng khung
        protected override void Flexed(double scale, double ink)
        {
            if (cards == null || cards.Count == 0) return;
            if (run == null && seen && show.Value < 0.03) { Park(); return; } // mắt không còn thấy gì: cất luôn, không đợi lò xo dừng hẳn
            double mx = plan.W / 2, my = plan.H / 2, ox = (Width - plan.W) / 2 + mx, oy = (Height - plan.H) / 2 + my;
            foreach (Card c in cards)
            {
                if (c.Live == IntPtr.Zero) continue;
                RECT d; d.L = Px(ox + (c.Box.Left - mx) * scale); d.T = Px(oy + (c.Box.Top - my) * scale); d.R = Px(ox + (c.Box.Right - mx) * scale); d.B = Px(oy + (c.Box.Bottom - my) * scale);
                PROPS p = new PROPS { Flags = 1 | 4 | 8, Dest = d, Opacity = (byte)Math.Round(255 * ink), Visible = ink > 0.004 ? 1 : 0 };
                DwmUpdateThumbnailProperties(c.Live, ref p);
            }
        }
        static int Px(double v) { return (int)Math.Round(v * Dpi); }

        // Luồng nghe phím vừa ghi thêm gì đó
        public void Sync()
        {
            if (run == null) return;
            if (run.Cancel) { Cancel(); return; }
            int m = run.Moves, r = run.Rows;
            if (m != moves || r != rows) { Select(plan.Vertical(TabPlan.Wrap(sel + m - moves, plan.Count), r - rows)); moves = m; rows = r; }
            if (run.Done) Commit();
        }

        void Select(int i) { sel = i; if (seen) { sx.To(plan.X(i)); sy.To(plan.Y(i)); } else { sx.Jump(plan.X(i)); sy.Jump(plan.Y(i)); } }

        void Commit()
        {
            IntPtr h = cards[sel].W.H; run.Closed = true;
            bool shown = seen; seen = false; // cửa sổ kia lên trước là bảng mất tiêu điểm, đừng coi đó là bấm ra ngoài
            if (!Windows0.IsWindow(h)) { if (shown) Back(); } // cửa sổ vừa tự đóng
            else Recent.Go(h); // đổi cửa sổ trước khi đóng bảng: lúc này app còn quyền
            seen = shown; Finish();
        }

        void Cancel()
        {
            bool shown = seen; seen = false; if (shown) Back(); seen = shown; Finish();
        }

        // Huỷ: trả bàn phím về cửa sổ cũ. Cửa sổ đó có thể vừa tự ẩn (ô tìm file), khi ấy lấy cửa sổ đang hiện gần nhất
        void Back()
        {
            if (was != IntPtr.Zero && Windows0.IsWindowVisible(was)) { Windows0.Activate(was); return; }
            foreach (Card c in cards) if (Windows0.IsWindowVisible(c.W.H) && !Windows0.IsIconic(c.W.H)) { Windows0.Activate(c.W.H); return; }
        }

        // Hết lượt: tan nhanh rồi nằm chờ ngoài màn hình
        void Finish()
        {
            if (run != null) run.Closed = true;
            run = null; turn++; poll.Stop(); wait.Stop();
            if (!seen) { Clear(); behind = null; return; }
            Mute(true); show.Response = 0.13; show.Damping = 1; show.Done = null; show.To(0);
        }
        void Park()
        {
            seen = false; behind = null; Clear(); MoveCard(Away, Away);
            if (Windows0.GetForegroundWindow() == Hwnd) Back();
        }

        ImageSource Art(Win w)
        {
            BitmapSource b = w.Aumid.Length > 0 ? icons.Get("shell:AppsFolder\\" + w.Aumid, 0) : null;
            return b ?? (w.Exe.Length > 0 ? icons.Get(w.Exe, 0) : null);
        }
        public void Pictures()
        {
            foreach (Card c in cards) { ImageSource b = Art(c.W); if (b != null && c.Small.Source != b) { c.Small.Source = b; if (c.Big != null) c.Big.Source = b; } }
        }
    }
}

using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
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

    // Bảng kính thay Alt + Tab: ảnh thu nhỏ của mọi cửa sổ, thả Alt là chuyển.
    class Switcher : GlassPopup
    {
        class Card { public Win W; public Border Pic; public Image Small, Big; }

        readonly TabRun run; readonly TabPlan plan; readonly List<Card> cards = new List<Card>(); readonly Thumbs icons;
        readonly Spring sx, sy; readonly IntPtr was;
        readonly DispatcherTimer poll = new DispatcherTimer(), wait = new DispatcherTimer();
        int sel, moves, rows;

        // Mở bảng, hoặc chuyển luôn nếu đã thả Alt. Trả null khi không cần bảng.
        public static Switcher Open(TabRun run, Thumbs icons)
        {
            bool current; List<Win> l = Recent.List(out current);
            if (run.Cancel || l.Count == 0) { run.Closed = true; return null; }
            if (run.Done) { run.Closed = true; Recent.Go(l[TabPlan.Start(l.Count, current, run.First, run.Moves)].H); return null; }
            System.Drawing.Rectangle a = Forms.Screen.FromPoint(Forms.Cursor.Position).WorkingArea;
            Switcher s = new Switcher(l, TabPlan.For(l.Count, a.Width / Dpi * 0.86, a.Height / Dpi * 0.86), current, run, icons);
            s.Center(); return s;
        }

        Switcher(List<Win> wins, TabPlan plan, bool current, TabRun run, Thumbs icons) : base(plan.W, plan.H, 30)
        {
            this.plan = plan; this.run = run; this.icons = icons; was = Windows0.GetForegroundWindow(); Title = "SuperWidgets Alt+Tab";
            moves = run.Moves; sel = TabPlan.Start(plan.Count, current, run.First, moves);

            Border ring = Ui.At(Root, new Border(), 0, 0, plan.CardW, plan.CardH); ring.CornerRadius = new CornerRadius(18); ring.Background = Pal.Fill; ring.BorderBrush = Pal.Accent; ring.BorderThickness = new Thickness(2); ring.IsHitTestVisible = false;
            TranslateTransform at = new TranslateTransform(); ring.RenderTransform = at;
            sx = new Spring(plan.X(sel), 0.22, 0.86, delegate(double v) { at.X = v; }); sy = new Spring(plan.Y(sel), 0.22, 0.86, delegate(double v) { at.Y = v; });
            at.X = sx.Value; at.Y = sy.Value;

            for (int i = 0; i < plan.Count; i++)
            {
                int k = i; Card c = new Card { W = wins[i] }; cards.Add(c);
                Tap t = Ui.At(Root, new Tap(Pal.Fill, 18, 0), plan.X(i), plan.Y(i), plan.CardW, plan.CardH);
                c.Small = Ui.At(t, new Image(), 11, 8, 20, 20); c.Small.IsHitTestVisible = false; RenderOptions.SetBitmapScalingMode(c.Small, BitmapScalingMode.HighQuality);
                Ui.At(t, Ui.Text(c.W.Title, 12.5, true, Pal.Text), 38, 2, plan.CardW - 50, TabPlan.Head - 2);
                c.Pic = Ui.At(t, new Border(), 8, TabPlan.Head, plan.CardW - 16, plan.PicH); c.Pic.CornerRadius = new CornerRadius(12); c.Pic.IsHitTestVisible = false; c.Pic.Background = Pal.Fill;
                c.Big = new Image { Width = 44, Height = 44 }; RenderOptions.SetBitmapScalingMode(c.Big, BitmapScalingMode.HighQuality); c.Pic.Child = c.Big;
                t.Click += delegate { Select(k); Commit(); };
            }
            Pictures();

            // Đang giữ Alt: mọi phím còn lọt tới đây đều bỏ qua, để Windows không mở menu hệ thống của bảng
            PreviewKeyDown += delegate(object s, KeyEventArgs e) { e.Handled = true; }; PreviewKeyUp += delegate(object s, KeyEventArgs e) { e.Handled = true; };
            // Thả Alt lúc Windows không cho app nghe phím (hộp thoại quyền, màn hình khoá) thì vẫn phải biết
            poll.Interval = TimeSpan.FromMilliseconds(60); poll.Tick += delegate { Sync(); if (!TabKey.AltHeld) Commit(); }; poll.Start();
            wait.Interval = TimeSpan.FromMilliseconds(90); wait.Tick += delegate { wait.Stop(); if (Leaving) return; base.Appear(); Shoot(); };
        }

        // Bấm Alt + Tab thật nhanh thì chuyển luôn, không chớp bảng ra
        public override void Appear() { wait.Start(); }

        // Luồng nghe phím vừa ghi thêm gì đó
        public void Sync()
        {
            if (Leaving) return;
            if (run.Cancel) { Dismiss(); Back(); return; }
            int m = run.Moves, r = run.Rows;
            if (m != moves || r != rows) { Select(plan.Vertical(TabPlan.Wrap(sel + m - moves, plan.Count), r - rows)); moves = m; rows = r; }
            if (run.Done) Commit();
        }

        // Huỷ: trả bàn phím về cửa sổ cũ. Cửa sổ đó có thể vừa tự ẩn (ô tìm file), khi ấy lấy cửa sổ đang hiện gần nhất
        void Back()
        {
            if (was != IntPtr.Zero && Windows0.IsWindowVisible(was)) { Windows0.Activate(was); return; }
            foreach (Card c in cards) if (Windows0.IsWindowVisible(c.W.H) && !Windows0.IsIconic(c.W.H)) { Windows0.Activate(c.W.H); return; }
        }

        void Select(int i) { sel = i; sx.To(plan.X(i)); sy.To(plan.Y(i)); }

        void Commit()
        {
            if (Leaving || run.Closed) return;
            run.Closed = true; IntPtr h = cards[sel].W.H;
            if (Windows0.IsWindow(h)) Recent.Go(h); // đổi cửa sổ trước khi đóng bảng: lúc này app còn quyền
            Dismiss();
        }

        public override void Dismiss() { run.Closed = true; poll.Stop(); wait.Stop(); base.Dismiss(); }

        public void Pictures()
        {
            foreach (Card c in cards)
            {
                BitmapSource b = c.W.Aumid.Length > 0 ? icons.Get("shell:AppsFolder\\" + c.W.Aumid, 0) : null;
                if (b == null && c.W.Exe.Length > 0) b = icons.Get(c.W.Exe, 0);
                if (b != null && c.Small.Source != b) { c.Small.Source = b; c.Big.Source = b; }
            }
        }

        // Chụp các cửa sổ ở luồng nền, cửa sổ đang chọn trước. Cửa sổ thu nhỏ hoặc bị treo thì giữ icon.
        void Shoot()
        {
            Queue<Card> todo = new Queue<Card>(); for (int i = 0; i < cards.Count; i++) todo.Enqueue(cards[(sel + i) % cards.Count]);
            int w = (int)((plan.CardW - 16) * Dpi * 1.5), h = (int)(plan.PicH * Dpi * 1.5);
            for (int n = 0; n < 3; n++)
                ThreadPool.QueueUserWorkItem(delegate
                {
                    while (!run.Closed)
                    {
                        Card c; lock (todo) { if (todo.Count == 0) return; c = todo.Dequeue(); }
                        BitmapSource b = null;
                        try { b = Windows0.Shot(c.W.H, w, h); } catch (Exception) { } // thiếu bộ nhớ, cửa sổ vừa đóng…: giữ icon
                        if (b == null) continue;
                        Dispatcher.BeginInvoke((Action)delegate { if (Leaving) return; c.Pic.Child = null; c.Pic.Background = new ImageBrush(b) { Stretch = Stretch.Uniform }; c.Pic.Opacity = 0; Ui.Fade(c.Pic, 1, 0.16); });
                    }
                });
        }
    }
}

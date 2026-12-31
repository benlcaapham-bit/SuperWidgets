using System;
using System.Collections.Generic;

namespace SuperWidgets
{
    // Phần tính toán của bảng Alt + Tab, không đụng tới Windows để kiểm thử được.

    // Một lần giữ Alt. Luồng nghe phím ghi, luồng giao diện đọc.
    class TabRun
    {
        public readonly int First;               // hướng của lần bấm đầu: 1 tới, -1 lùi
        public volatile int Moves, Rows;         // tổng số bước đã đi, tính từ cửa sổ đang dùng
        public volatile bool Done, Cancel;       // đã thả Alt, đã bấm Esc
        public volatile bool Closed;             // giao diện đã xử lý xong
        readonly System.Diagnostics.Stopwatch age = System.Diagnostics.Stopwatch.StartNew();
        public int Age { get { return (int)age.ElapsedMilliseconds; } } // từ lúc bấm phím (ms)
        public TabRun(int first) { First = Moves = first; }
    }

    // Phím nào thuộc về bảng Alt + Tab. Key trả true nếu phím đó không được tới app khác.
    class TabLogic
    {
        public Action<TabRun> Begin; public Action Changed;
        const int Tab = 9, Esc = 0x1B, Left = 0x25, Up = 0x26, Right = 0x27, Down = 0x28;
        const int Pace = 110; // giữ phím thì đi chậm lại cho kịp nhìn (ms)
        const int Stale = 1500; // lâu hơn mọi nhịp lặp phím: lần thả phím trước đã lọt vào cửa sổ quản trị hay màn hình khoá
        readonly Dictionary<int, long> eaten = new Dictionary<int, long>(); TabRun run; long last;

        static bool IsAlt(int vk) { return vk == 0x12 || vk == 0xA4 || vk == 0xA5; }

        // other: đang giữ Ctrl hoặc phím Windows, khi đó để Windows tự xử lý
        public bool Key(int vk, bool up, bool alt, bool shift, bool other, long ms)
        {
            bool live = run != null && !run.Closed && !run.Cancel;
            if (up)
            {
                if (IsAlt(vk)) { TabRun r = run; run = null; if (live) { r.Done = true; Changed(); } return false; }
                return eaten.Remove(vk);
            }
            long at; bool repeat = eaten.TryGetValue(vk, out at);
            if (repeat) { if (ms - at > Stale || ms < at) { eaten.Remove(vk); repeat = false; } else eaten[vk] = ms; }
            if (vk == Tab)
            {
                if (!alt) return repeat; // đã thả Alt mà vẫn giữ Tab: đừng gõ Tab vào cửa sổ vừa mở
                if (other && !live) return repeat;
                if (repeat && (!live || ms - last < Pace)) return true;
                last = ms; eaten[vk] = ms; int d = shift ? -1 : 1;
                if (live) { run.Moves += d; Changed(); } else { run = new TabRun(d); Begin(run); }
                return true;
            }
            if (vk != Esc && (vk < Left || vk > Down)) return false;
            if (!live) return repeat;
            if (repeat && (vk == Esc || ms - last < Pace)) return true;
            last = ms; eaten[vk] = ms;
            if (vk == Esc) run.Cancel = true;
            else if (vk == Left) run.Moves--; else if (vk == Right) run.Moves++;
            else if (vk == Up) run.Rows--; else run.Rows++;
            Changed(); return true;
        }
    }

    // Cỡ thẻ và cách xếp hàng cho vừa màn hình.
    class TabPlan
    {
        public const double Pad = 14, Gap = 8, Head = 34, Foot = 8;
        public int Count, Cols, Rows; public double CardW, PicH;
        public double CardH { get { return Head + PicH + Foot; } }
        public double W { get { return 2 * Pad + Cols * (CardW + Gap) - Gap; } }
        public double H { get { return 2 * Pad + Rows * (CardH + Gap) - Gap; } }

        public static TabPlan For(int n, double maxW, double maxH)
        {
            TabPlan p = new TabPlan();
            foreach (double w in new double[] { 256, 220, 186, 156, 130 })
            {
                p.CardW = w; p.PicH = Math.Round((w - 16) * 0.6);
                int across = Math.Max(1, (int)((maxW - 2 * Pad + Gap) / (w + Gap))), down = Math.Max(1, (int)((maxH - 2 * Pad + Gap) / (p.CardH + Gap)));
                p.Count = Math.Min(n, across * down); // quá nhiều cửa sổ thì chỉ hiện những cái dùng gần đây
                p.Rows = (p.Count + across - 1) / across;
                p.Cols = (p.Count + p.Rows - 1) / p.Rows; // chia đều các hàng thay vì để hàng cuối lẻ loi
                if (p.Count == n) break;
            }
            return p;
        }

        // Hàng cuối nằm giữa
        public double X(int i) { int last = Count - (Rows - 1) * Cols, inRow = i / Cols == Rows - 1 ? last : Cols; return Pad + (i % Cols + (Cols - inRow) / 2.0) * (CardW + Gap); }
        public double Y(int i) { return Pad + i / Cols * (CardH + Gap); }

        // current: cửa sổ đầu danh sách đang được dùng, nên bước đầu tiên là sang cửa sổ thứ hai
        public static int Start(int n, bool current, int first, int moves) { return Wrap((current || first < 0 ? 0 : -1) + moves, n); }
        public static int Wrap(int i, int n) { return ((i % n) + n) % n; }
        public int Vertical(int i, int rows)
        {
            for (; rows > 0; rows--) if (i / Cols < Rows - 1) i = Math.Min(Count - 1, i + Cols);
            for (; rows < 0; rows++) if (i >= Cols) i -= Cols;
            return i;
        }
    }
}

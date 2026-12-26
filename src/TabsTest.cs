using System;
using System.Collections.Generic;

namespace SuperWidgets
{
    static class TabTests
    {
        const int Tab = 9, Alt = 0xA4, Esc = 0x1B, Left = 0x25, Right = 0x27, Down = 0x28;

        public static void Run(Action<bool, string> check)
        {
            List<TabRun> begun = new List<TabRun>(); int changed = 0; long t = 0;
            TabLogic k = new TabLogic { Begin = begun.Add, Changed = delegate { changed++; } };
            Func<int, bool> down = delegate(int v) { return k.Key(v, false, true, false, false, t += 500); }, up = delegate(int v) { return k.Key(v, true, true, false, false, t += 10); };

            check(!k.Key(Tab, false, false, false, false, t) && !up(Tab) && begun.Count == 0, "Alt+Tab: Tab thường không bị chặn");
            check(!k.Key(Tab, false, true, false, true, t) && begun.Count == 0, "Alt+Tab: Ctrl+Alt+Tab để Windows xử lý");
            check(!down(Left) && !down(Esc) && !down(0x73) && begun.Count == 0, "Alt+Tab: Alt+mũi tên, Alt+Esc, Alt+F4 vẫn như cũ khi chưa mở bảng");
            check(!down(Alt) && down(Tab) && up(Tab) && !up(Alt) && begun.Count == 1 && begun[0].Moves == 1 && begun[0].Done && changed == 1, "Alt+Tab: bấm nhanh rồi thả");
            check(!down(Tab + 100) && !up(Tab), "Alt+Tab: thả xong không giữ lại phím nào");

            down(Tab); up(Tab); down(Tab); up(Tab); k.Key(Tab, false, true, true, false, t += 500); up(Tab); down(Right); up(Right); down(Down); up(Down);
            TabRun r = begun[1]; check(begun.Count == 2 && r.Moves == 2 && r.Rows == 1 && !r.Done, "Alt+Tab: Tab, Shift+Tab và mũi tên cộng dồn đúng");
            check(!down(0x41), "Alt+Tab: phím khác không bị chặn");
            check(down(Esc) && r.Cancel && up(Esc) && !up(Alt) && !r.Done, "Alt+Tab: Esc là huỷ, thả Alt không chuyển nữa");

            down(Tab); r = begun[2]; for (int i = 0; i < 10; i++) k.Key(Tab, false, true, false, false, t += 30);
            check(r.Moves >= 3 && r.Moves <= 4, "Alt+Tab: giữ Tab thì đi chậm lại (" + r.Moves + " bước trong 0,3 giây)");
            up(Alt); check(k.Key(Tab, false, false, false, false, t += 30) && up(Tab) && !k.Key(Tab, false, false, false, false, t += 30), "Alt+Tab: thả Alt trước thì Tab đang giữ không lọt vào app");
            up(Tab); down(Tab); up(Tab); begun[3].Closed = true; down(Tab); check(begun.Count == 5, "Alt+Tab: bảng đã đóng mà vẫn giữ Alt thì Tab mở bảng mới"); up(Tab); up(Alt);
            k.Key(Tab, false, true, true, false, t += 500); check(begun[5].First == -1 && begun[5].Moves == -1, "Alt+Shift+Tab: đi lùi");

            up(Tab); up(Alt); int had = begun.Count; down(Tab); k.Key(Alt, true, true, false, false, t += 10); check(!k.Key(Tab, false, false, false, false, t += 5000), "Alt+Tab: lần thả Tab bị lạc thì lần gõ Tab sau vẫn tới app"); down(Tab); check(begun.Count == had + 2, "Alt+Tab: và vẫn mở được bảng"); up(Tab); up(Alt);
            check(TabPlan.Start(5, true, 1, 1) == 1 && TabPlan.Start(5, true, -1, -1) == 4 && TabPlan.Start(5, false, 1, 1) == 0 && TabPlan.Start(5, false, -1, -1) == 4 && TabPlan.Start(1, true, 1, 1) == 0, "Alt+Tab: cửa sổ được chọn lúc mở");
            bool fit = true, apart = true; string bad = "";
            foreach (double[] s in new[] { new double[] { 1366, 728 }, new double[] { 1920, 1040 }, new double[] { 2560, 1400 }, new double[] { 1080, 1880 }, new double[] { 1024, 560 } })
                for (int n = 1; n <= 60; n++)
                {
                    TabPlan p = TabPlan.For(n, s[0] * 0.86, s[1] * 0.86);
                    if (p.W > s[0] * 0.86 || p.H > s[1] * 0.86 || p.Count < Math.Min(n, 18) || p.Rows * p.Cols < p.Count || (p.Rows - 1) * p.Cols >= p.Count) { fit = false; bad = n + " cửa sổ, " + s[0] + "x" + s[1]; }
                    for (int i = 0; i < p.Count; i++)
                    {
                        if (p.X(i) < TabPlan.Pad - 0.01 || p.X(i) + p.CardW > p.W - TabPlan.Pad + 0.01) apart = false;
                        if (i > 0 && p.Y(i) == p.Y(i - 1) && p.X(i) < p.X(i - 1) + p.CardW) apart = false;
                        foreach (int d in new[] { -9, -1, 1, 9 }) { int v = p.Vertical(i, d); if (v < 0 || v >= p.Count) apart = false; }
                    }
                }
            check(fit, "Alt+Tab: 1 đến 60 cửa sổ đều vừa mọi cỡ màn hình " + bad); check(apart, "Alt+Tab: thẻ không đè nhau, lên xuống không ra ngoài");
        }
    }
}

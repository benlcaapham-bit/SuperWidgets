using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Windows;
using System.Windows.Media;

namespace SuperWidgets
{
    // Nhịp khung hình dùng chung. Không có gì chuyển động thì không tốn CPU.
    static class Ticker
    {
        static readonly List<Func<double, bool>> live = new List<Func<double, bool>>();
        static readonly Stopwatch clock = Stopwatch.StartNew();
        static double last; static bool on;

        // step nhận số giây từ khung trước, trả false khi đã xong
        public static void Add(Func<double, bool> step)
        {
            if (!live.Contains(step)) live.Add(step);
            if (on) return;
            on = true; last = clock.Elapsed.TotalSeconds;
            CompositionTarget.Rendering += Frame;
        }

        static readonly List<Action> after = new List<Action>();
        // Việc làm một lần ở cuối khung này, sau khi mọi lò xo đã tính xong
        public static void Once(Action a) { after.Add(a); if (!on) Add(delegate { return false; }); }

        static TimeSpan seen;
        static void Frame(object s, EventArgs e)
        {
            TimeSpan t = ((RenderingEventArgs)e).RenderingTime;
            if (t == seen) return; // WPF có thể gọi hai lần cho cùng một khung
            seen = t;
            double now = clock.Elapsed.TotalSeconds, dt = Math.Min(0.05, now - last);
            last = now;
            foreach (Func<double, bool> f in live.ToArray()) if (!f(dt)) live.Remove(f);
            Action[] run = after.ToArray(); after.Clear();
            foreach (Action a in run) a();
            if (live.Count == 0 && after.Count == 0) { CompositionTarget.Rendering -= Frame; on = false; }
        }
    }

    // Lò xo: luôn đi tiếp từ vị trí và vận tốc hiện tại, nên có thể đổi hướng giữa chừng mà không khựng.
    class Spring
    {
        public double Value, Velocity, Target, Response, Damping;
        public Action<double> Changed; public Action Done;
        readonly Func<double, bool> step; double span;

        // damping 1 = dừng êm; < 1 = nảy nhẹ. response = thời gian phản ứng (giây)
        public Spring(double v, double response, double damping, Action<double> changed)
        {
            Value = Target = v; Response = response; Damping = damping; Changed = changed; step = Step;
        }

        public static bool Instant; // đang cập nhật một widget bị che: nhảy thẳng tới đích cho đỡ tốn CPU
        static bool Still { get { return Instant || !SystemParameters.ClientAreaAnimation; } }

        public void To(double t)
        {
            Target = t; span = Math.Abs(Value - t);
            if (Still) { Jump(t); return; }
            if (Value != t || Velocity != 0) Ticker.Add(step); else if (Done != null) { Action d = Done; Done = null; d(); }
        }
        public void To(double t, double velocity) { Velocity = velocity; To(t); }
        public void Jump(double t) { Value = Target = t; Velocity = 0; Changed(t); if (Done != null) { Action d = Done; Done = null; d(); } }
        public bool Moving { get { return Value != Target || Velocity != 0; } }

        bool Step(double dt)
        {
            if (Value == Target && Velocity == 0) return false;
            double w = 2 * Math.PI / Response, h = 1 / 480.0;
            for (double t = dt; t > 1e-9; t -= h)
            {
                double s = Math.Min(h, t);
                Velocity += (-w * w * (Value - Target) - 2 * Damping * w * Velocity) * s;
                Value += Velocity * s;
            }
            double tiny = Math.Max(1e-4, Math.Min(0.3, span * 0.002)); // phần còn lại mắt không thấy được
            if (Math.Abs(Value - Target) < tiny && Math.Abs(Velocity) < tiny * 40) { Value = Target; Velocity = 0; }
            Changed(Value);
            if (Value == Target && Velocity == 0) { if (Done != null) { Action d = Done; Done = null; d(); } return Value != Target || Velocity != 0; }
            return true;
        }
    }
}

using System;

namespace SuperWidgets
{
    // Âm lịch Việt Nam (múi giờ +7), theo thuật toán thiên văn công bố của Hồ Ngọc Đức.
    struct Lunar
    {
        public int Day, Month, Year;
        public bool Leap;

        static readonly string[] Can = { "Giáp", "Ất", "Bính", "Đinh", "Mậu", "Kỷ", "Canh", "Tân", "Nhâm", "Quý" };
        static readonly string[] Chi = { "Tý", "Sửu", "Dần", "Mão", "Thìn", "Tỵ", "Ngọ", "Mùi", "Thân", "Dậu", "Tuất", "Hợi" };
        public string YearName { get { return Can[(Year + 6) % 10] + " " + Chi[(Year + 8) % 12]; } }

        static int Int(double d) { return (int)Math.Floor(d); }

        static int Jd(int d, int m, int y)
        {
            int a = (14 - m) / 12, yy = y + 4800 - a, mm = m + 12 * a - 3;
            return d + (153 * mm + 2) / 5 + 365 * yy + yy / 4 - yy / 100 + yy / 400 - 32045;
        }

        // Ngày Julius của lần sóc thứ k, theo giờ Việt Nam
        static int NewMoon(int k)
        {
            double t = k / 1236.85, t2 = t * t, t3 = t2 * t, r = Math.PI / 180;
            double jd = 2415020.75933 + 29.53058868 * k + 0.0001178 * t2 - 0.000000155 * t3 + 0.00033 * Math.Sin((166.56 + 132.87 * t - 0.009173 * t2) * r);
            double m = 359.2242 + 29.10535608 * k - 0.0000333 * t2 - 0.00000347 * t3;
            double mp = 306.0253 + 385.81691806 * k + 0.0107306 * t2 + 0.00001236 * t3;
            double f = 21.2964 + 390.67050646 * k - 0.0016528 * t2 - 0.00000239 * t3;
            double c = (0.1734 - 0.000393 * t) * Math.Sin(m * r) + 0.0021 * Math.Sin(2 * r * m) - 0.4068 * Math.Sin(mp * r) + 0.0161 * Math.Sin(2 * r * mp)
                - 0.0004 * Math.Sin(3 * r * mp) + 0.0104 * Math.Sin(2 * r * f) - 0.0051 * Math.Sin(r * (m + mp)) - 0.0074 * Math.Sin(r * (m - mp))
                + 0.0004 * Math.Sin(r * (2 * f + m)) - 0.0004 * Math.Sin(r * (2 * f - m)) - 0.0006 * Math.Sin(r * (2 * f + mp)) + 0.0010 * Math.Sin(r * (2 * f - mp))
                + 0.0005 * Math.Sin(r * (2 * mp + m));
            double dt = t < -11 ? 0.001 + 0.000839 * t + 0.0002261 * t2 - 0.00000845 * t3 - 0.000000081 * t * t3 : -0.000278 + 0.000265 * t + 0.000262 * t2;
            return Int(jd + c - dt + 0.5 + 7 / 24.0);
        }

        // Cung hoàng đạo (0-11) của Mặt Trời lúc 0 giờ Việt Nam
        static int SunSector(int jdn)
        {
            double t = (jdn - 2451545.5 - 7 / 24.0) / 36525, t2 = t * t, r = Math.PI / 180;
            double m = 357.52910 + 35999.05030 * t - 0.0001559 * t2 - 0.00000048 * t * t2;
            double l = 280.46645 + 36000.76983 * t + 0.0003032 * t2;
            double d = (1.914600 - 0.004817 * t - 0.000014 * t2) * Math.Sin(r * m) + (0.019993 - 0.000101 * t) * Math.Sin(2 * r * m) + 0.000290 * Math.Sin(3 * r * m);
            double x = (l + d) * r;
            x -= Math.PI * 2 * Math.Floor(x / (Math.PI * 2));
            return Int(x / Math.PI * 6);
        }

        // Ngày đầu tháng 11 âm lịch (tháng chứa Đông chí)
        static int Month11(int y)
        {
            int off = Jd(31, 12, y) - 2415021, k = Int(off / 29.530588853), nm = NewMoon(k);
            return SunSector(nm) >= 9 ? NewMoon(k - 1) : nm;
        }

        static int LeapOffset(int a11)
        {
            int k = Int((a11 - 2415021.076998695) / 29.530588853 + 0.5), i = 1, last, arc = SunSector(NewMoon(k + 1));
            do { last = arc; i++; arc = SunSector(NewMoon(k + i)); } while (arc != last && i < 14);
            return i - 1;
        }

        public static Lunar From(DateTime d)
        {
            int day = Jd(d.Day, d.Month, d.Year), k = Int((day - 2415021.076998695) / 29.530588853), start = NewMoon(k + 1);
            if (start > day) start = NewMoon(k);
            if (start > day) start = NewMoon(k - 1); // ước lượng k đôi khi lệch một tháng ở sát ngày sóc
            int a11 = Month11(d.Year), b11 = a11;
            Lunar r = new Lunar();
            if (a11 >= start) { r.Year = d.Year; a11 = Month11(d.Year - 1); }
            else { r.Year = d.Year + 1; b11 = Month11(d.Year + 1); }
            r.Day = day - start + 1;
            int diff = (start - a11) / 29;
            r.Month = diff + 11;
            if (b11 - a11 > 365)
            {
                int leap = LeapOffset(a11);
                if (diff >= leap) { r.Month = diff + 10; r.Leap = diff == leap; }
            }
            if (r.Month > 12) r.Month -= 12;
            if (r.Month >= 11 && diff < 4) r.Year--;
            return r;
        }
    }
}

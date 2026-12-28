// Âm lịch Việt Nam (múi giờ +7), theo thuật toán thiên văn công bố của Hồ Ngọc Đức. Dịch từ ../src/Lunar.cs.
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lunar {
    pub day: i32,
    pub month: i32,
    pub year: i32,
    pub leap: bool,
}
const CAN: [&str; 10] = ["Giáp", "Ất", "Bính", "Đinh", "Mậu", "Kỷ", "Canh", "Tân", "Nhâm", "Quý"];
const CHI: [&str; 12] = ["Tý", "Sửu", "Dần", "Mão", "Thìn", "Tỵ", "Ngọ", "Mùi", "Thân", "Dậu", "Tuất", "Hợi"];

fn int(d: f64) -> i32 {
    d.floor() as i32
}
/// Số ngày Julius; chia 7 dư 0 là thứ hai.
pub fn jd(d: i32, m: i32, y: i32) -> i32 {
    let a = (14 - m) / 12;
    let (yy, mm) = (y + 4800 - a, m + 12 * a - 3);
    d + (153 * mm + 2) / 5 + 365 * yy + yy / 4 - yy / 100 + yy / 400 - 32045
}
/// Ngày Julius của lần sóc thứ k, theo giờ Việt Nam
fn new_moon(k: i32) -> i32 {
    let (k, r) = (k as f64, PI / 180.0);
    let t = k / 1236.85;
    let (t2, t3) = (t * t, t * t * t);
    let jd = 2415020.75933 + 29.53058868 * k + 0.0001178 * t2 - 0.000000155 * t3 + 0.00033 * ((166.56 + 132.87 * t - 0.009173 * t2) * r).sin();
    let m = 359.2242 + 29.10535608 * k - 0.0000333 * t2 - 0.00000347 * t3;
    let mp = 306.0253 + 385.81691806 * k + 0.0107306 * t2 + 0.00001236 * t3;
    let f = 21.2964 + 390.67050646 * k - 0.0016528 * t2 - 0.00000239 * t3;
    let s = |x: f64| (x * r).sin();
    let c = (0.1734 - 0.000393 * t) * s(m) + 0.0021 * s(2.0 * m) - 0.4068 * s(mp) + 0.0161 * s(2.0 * mp) - 0.0004 * s(3.0 * mp) + 0.0104 * s(2.0 * f) - 0.0051 * s(m + mp) - 0.0074 * s(m - mp)
        + 0.0004 * s(2.0 * f + m) - 0.0004 * s(2.0 * f - m) - 0.0006 * s(2.0 * f + mp) + 0.0010 * s(2.0 * f - mp) + 0.0005 * s(2.0 * mp + m);
    let dt = if t < -11.0 { 0.001 + 0.000839 * t + 0.0002261 * t2 - 0.00000845 * t3 - 0.000000081 * t * t3 } else { -0.000278 + 0.000265 * t + 0.000262 * t2 };
    int(jd + c - dt + 0.5 + 7.0 / 24.0)
}
/// Cung hoàng đạo (0-11) của Mặt Trời lúc 0 giờ Việt Nam
fn sun_sector(jdn: i32) -> i32 {
    let (t, r) = ((jdn as f64 - 2451545.5 - 7.0 / 24.0) / 36525.0, PI / 180.0);
    let t2 = t * t;
    let m = 357.52910 + 35999.05030 * t - 0.0001559 * t2 - 0.00000048 * t * t2;
    let l = 280.46645 + 36000.76983 * t + 0.0003032 * t2;
    let d = (1.914600 - 0.004817 * t - 0.000014 * t2) * (r * m).sin() + (0.019993 - 0.000101 * t) * (2.0 * r * m).sin() + 0.000290 * (3.0 * r * m).sin();
    let x = (l + d) * r;
    int((x - PI * 2.0 * (x / (PI * 2.0)).floor()) / PI * 6.0)
}
/// Ngày đầu tháng 11 âm lịch (tháng chứa Đông chí)
fn month11(y: i32) -> i32 {
    let k = int((jd(31, 12, y) - 2415021) as f64 / 29.530588853);
    let nm = new_moon(k);
    if sun_sector(nm) >= 9 { new_moon(k - 1) } else { nm }
}
fn leap_offset(a11: i32) -> i32 {
    let k = int((a11 as f64 - 2415021.076998695) / 29.530588853 + 0.5);
    let (mut i, mut arc) = (1, sun_sector(new_moon(k + 1)));
    loop {
        let last = arc;
        i += 1;
        arc = sun_sector(new_moon(k + i));
        if arc == last || i >= 14 {
            return i - 1;
        }
    }
}

impl Lunar {
    pub fn from(d: i32, m: i32, y: i32) -> Lunar {
        let day = jd(d, m, y);
        let k = int((day as f64 - 2415021.076998695) / 29.530588853);
        let mut start = new_moon(k + 1);
        for back in 0..2 {
            // ước lượng k đôi khi lệch một tháng ở sát ngày sóc
            if start > day {
                start = new_moon(k - back);
            }
        }
        let mut a11 = month11(y);
        let mut b11 = a11;
        let year = if a11 >= start {
            a11 = month11(y - 1);
            y
        } else {
            b11 = month11(y + 1);
            y + 1
        };
        let diff = (start - a11) / 29;
        let mut r = Lunar { day: day - start + 1, month: diff + 11, year, leap: false };
        if b11 - a11 > 365 {
            let leap = leap_offset(a11);
            if diff >= leap {
                r.month = diff + 10;
                r.leap = diff == leap;
            }
        }
        if r.month > 12 {
            r.month -= 12;
        }
        if r.month >= 11 && diff < 4 {
            r.year -= 1;
        }
        r
    }
    pub fn year_name(&self) -> String {
        format!("{} {}", CAN[(self.year + 6) as usize % 10], CHI[(self.year + 8) as usize % 12])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_days() {
        for (y, m, d, ld, lm, ly, leap) in [
            (2024, 2, 10, 1, 1, 2024, false), (2025, 1, 29, 1, 1, 2025, false), (2026, 2, 17, 1, 1, 2026, false),
            (2007, 2, 17, 1, 1, 2007, false), (1985, 1, 21, 1, 1, 1985, false), // Tết Việt Nam sớm hơn Trung Quốc
            (2023, 3, 22, 1, 2, 2023, true), (2025, 7, 25, 1, 6, 2025, true), (2025, 9, 6, 15, 7, 2025, false),
        ] {
            assert_eq!(Lunar::from(d, m, y), Lunar { day: ld, month: lm, year: ly, leap }, "{d}/{m}/{y}");
        }
        assert_eq!(Lunar::from(25, 12, 2026).year_name(), "Bính Ngọ");
    }
    #[test]
    fn every_day_follows_the_day_before() {
        let mut p = Lunar::from(1, 1, 1901);
        for y in 1901..2100 {
            for m in 1..=12 {
                let n = match m { 2 => if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, _ => 31 };
                for d in (1..=n).skip((y == 1901 && m == 1) as usize) {
                    let l = Lunar::from(d, m, y);
                    let ok = if l.day == p.day + 1 {
                        (l.month, l.year, l.leap) == (p.month, p.year, p.leap) && l.day <= 30
                    } else {
                        l.day == 1 && p.day >= 29 && (if l.leap { l.month == p.month && !p.leap } else { l.month == p.month % 12 + 1 }) && l.year == p.year + (l.month == 1 && !l.leap) as i32
                    };
                    assert!(ok, "{d}/{m}/{y}: {p:?} -> {l:?}");
                    p = l;
                }
            }
        }
    }
}

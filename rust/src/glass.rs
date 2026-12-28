// Ảnh phía sau kính, chọn kính sáng hay tối, lò xo và bảng màu. Phần tính toán ở đây không đụng tới Windows nên kiểm thử được.
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

pub const K: usize = 4;

/// Thu nhỏ 4 lần rồi làm mờ ba lượt.
pub fn soften(px: &[u32], w: usize, h: usize) -> (Vec<u32>, usize, usize) {
    let (sw, sh) = (w.div_ceil(K), h.div_ceil(K));
    let mut s = vec![0u32; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let (mut a, mut b, mut c, mut n) = (0, 0, 0, 0);
            for j in y * K..h.min(y * K + K) {
                for &v in &px[j * w + x * K..j * w + w.min(x * K + K)] {
                    a += (v >> 16) & 255;
                    b += (v >> 8) & 255;
                    c += v & 255;
                    n += 1;
                }
            }
            s[y * sw + x] = (a / n) << 16 | (b / n) << 8 | (c / n);
        }
    }
    let mut t = vec![0u32; s.len()];
    for _ in 0..3 {
        for y in 0..sh {
            line(&s, &mut t, y * sw, 1, sw);
        }
        for x in 0..sw {
            line(&t, &mut s, x, sw, sh);
        }
    }
    (s, sw, sh)
}
fn line(src: &[u32], dst: &mut [u32], o: usize, step: usize, n: usize) {
    const R: isize = 4;
    const D: i32 = 2 * R as i32 + 1;
    let at = |i: isize| src[o + i.clamp(0, n as isize - 1) as usize * step];
    let part = |p: u32| [(p >> 16 & 255) as i32, (p >> 8 & 255) as i32, (p & 255) as i32];
    let mut s = [0i32; 3];
    for i in -R..=R {
        let p = part(at(i));
        (0..3).for_each(|k| s[k] += p[k]);
    }
    for i in 0..n as isize {
        dst[o + i as usize * step] = ((s[0] / D) << 16 | (s[1] / D) << 8 | (s[2] / D)) as u32;
        let (q, e) = (part(at(i + R + 1)), part(at(i - R)));
        (0..3).for_each(|k| s[k] += q[k] - e[k]);
    }
}

/// Phân bố độ sáng của nền đã mờ trong vùng `r` (toạ độ màn hình); `area` là vùng mà ảnh phủ.
pub fn histogram(soft: &[u32], sw: usize, sh: usize, area: RECT, r: RECT) -> [u32; 256] {
    let c = |v: i32, n: usize| (v.max(0) as usize / K).min(n - 1);
    let mut h = [0; 256];
    for y in (c(r.top - area.top, sh)..=c(r.bottom - area.top, sh)).step_by(2) {
        for x in (c(r.left - area.left, sw)..=c(r.right - area.left, sw)).step_by(2) {
            let p = soft[y * sw + x];
            h[((54 * (p >> 16 & 255) + 183 * (p >> 8 & 255) + 19 * (p & 255)) >> 8) as usize] += 1;
        }
    }
    h
}
/// Có độ trễ để không nhấp nháy ở ranh giới.
pub fn want_dark(h: &[u32; 256], was: bool) -> bool {
    let (s, n) = h.iter().enumerate().fold((0u64, 0u64), |(s, n), (i, &c)| (s + i as u64 * c as u64, n + c as u64));
    (s as f64 / n.max(1) as f64) < if was { 142.0 } else { 116.0 }
}
/// Độ đậm lớp phủ để chữ luôn đạt tương phản tối thiểu 4,5:1.
pub fn cover(h: &[u32; 256], dark: bool) -> f32 {
    let cut = h.iter().sum::<u32>() / 200;
    let mut sum = 0;
    let mut hit = |i: &usize| {
        sum += h[*i];
        sum > cut
    };
    if dark {
        let v = (0..256).rev().find(&mut hit).unwrap_or(0) as f32;
        ((v - 50.0) / (v - 21.0).max(1.0)).clamp(0.30, 0.92)
    } else {
        let v = (0..256).find(&mut hit).unwrap_or(255) as f32;
        ((216.0 - v) / (250.0 - v).max(1.0)).clamp(0.34, 0.92)
    }
}

pub type Color = [f32; 4];
pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0]
}
pub const DARK: Color = rgba(20, 21, 26, 255);
pub const LIGHT: Color = rgba(250, 250, 252, 255);
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
pub fn d2(c: Color, o: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] * o }
}
#[derive(Clone, Copy)]
pub struct Palette {
    pub text: Color,
    pub dim: Color,
    pub accent: Color,
    pub fill: Color,
    pub track: Color,
    pub on_accent: Color,
    pub thumb: Color, // phần đang chọn
}
impl Palette {
    pub fn at(dark: f32) -> Self {
        let m = |l, d| mix(l, d, dark.clamp(0.0, 1.0));
        Palette {
            text: m(rgba(16, 18, 22, 255), rgba(250, 251, 253, 255)),
            dim: m(rgba(58, 62, 72, 255), rgba(208, 213, 222, 255)),
            accent: m(rgba(0, 74, 190, 255), rgba(140, 196, 255, 255)),
            fill: m(rgba(0, 0, 0, 20), rgba(255, 255, 255, 26)),
            track: m(rgba(0, 0, 0, 34), rgba(255, 255, 255, 44)),
            thumb: m(rgba(255, 255, 255, 205), rgba(255, 255, 255, 52)),
            on_accent: m(rgba(255, 255, 255, 255), rgba(12, 22, 40, 255)),
        }
    }
}

/// Lò xo: luôn đi tiếp từ vị trí và vận tốc hiện tại, nên đổi hướng giữa chừng không khựng.
#[derive(Clone, Copy)]
pub struct Spring {
    pub v: f32,
    pub vel: f32,
    pub to: f32,
    pub response: f32,
    pub damping: f32,
    span: f32,
}
impl Spring {
    pub fn new(v: f32, response: f32, damping: f32) -> Self {
        Spring { v, vel: 0.0, to: v, response, damping, span: 0.0 }
    }
    pub fn go(&mut self, to: f32) {
        if self.to != to {
            self.span = (self.v - to).abs();
        }
        self.to = to;
    }
    pub fn jump(&mut self, v: f32) {
        (self.v, self.to, self.vel) = (v, v, 0.0);
    }
    pub fn moving(&self) -> bool {
        self.v != self.to || self.vel != 0.0
    }
    /// Trả true nếu vừa đổi giá trị.
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.moving() {
            return false;
        }
        let w = std::f32::consts::TAU / self.response;
        let mut t = dt;
        while t > 1e-6 {
            let s = t.min(1.0 / 480.0);
            self.vel += (-w * w * (self.v - self.to) - 2.0 * self.damping * w * self.vel) * s;
            self.v += self.vel * s;
            t -= s;
        }
        let tiny = (self.span * 0.002).clamp(1e-3, 0.3);
        if (self.v - self.to).abs() < tiny && self.vel.abs() < tiny * 40.0 {
            self.jump(self.to);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lum(c: Color) -> f32 {
        let l = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * l(c[0]) + 0.7152 * l(c[1]) + 0.0722 * l(c[2])
    }
    #[test]
    fn text_is_readable_on_any_flat_background() {
        for g in 0..=255u32 {
            let mut h = [0; 256];
            h[g as usize] = 1000;
            for was in [true, false] {
                let dark = want_dark(&h, was);
                let glass = mix(rgba(g as u8, g as u8, g as u8, 255), if dark { DARK } else { LIGHT }, cover(&h, dark));
                let (a, b) = (lum(glass), lum(Palette::at(dark as u8 as f32).dim));
                assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5, "nền {g}, tối {dark}");
            }
        }
    }
    #[test]
    fn blur_keeps_a_flat_colour_and_size() {
        let (s, w, h) = soften(&vec![0x336699; 37 * 21], 37, 21);
        assert_eq!((w, h), (10, 6));
        assert!(s.iter().all(|&p| p == 0x336699));
    }
    #[test]
    fn spring_settles_exactly_and_then_rests() {
        for damping in [0.45, 0.72, 1.0] {
            let mut s = Spring::new(0.0, 0.34, damping);
            s.go(100.0);
            let n = (0..2000).take_while(|_| s.step(1.0 / 120.0)).count();
            assert!(n < 400 && s.v == 100.0 && !s.moving(), "{damping}: {n}");
        }
    }
    #[test]
    fn histogram_stays_inside_the_picture() {
        let a = RECT { left: 100, top: 100, right: 140, bottom: 120 };
        let h = histogram(&vec![0xFFFFFF; 50], 10, 5, a, RECT { left: -500, top: -500, right: 900, bottom: 900 });
        assert!(h[255] > 0 && h[..255].iter().all(|&c| c == 0));
    }
}

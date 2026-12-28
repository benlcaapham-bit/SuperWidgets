// Launchpad: mọi app đã cài trên nền màn hình mờ, có ô tìm và lật trang.
use crate::{dock::*, gfx::*, glass::*, start::{Apps, Do, Edit}, sys, widget::within};
use std::{collections::HashMap, time::{Duration, Instant}};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::*;

const TOP: f32 = 112.0;
const FOOT: f32 = 78.0;
const FIND: [f32; 2] = [340.0, 38.0];

/// Lưới app của một trang, giữa màn hình.
#[derive(Clone, Copy, Debug)]
struct Grid {
    w: f32,
    cols: usize,
    rows: usize,
    cell: [f32; 2],
}
impl Grid {
    fn new(w: f32, h: f32) -> Self {
        let room = h - TOP - FOOT;
        let (cols, rows) = (((w - 120.0) / 140.0).clamp(3.0, 7.0) as usize, (room / 128.0).clamp(2.0, 5.0) as usize);
        Grid { w, cols, rows, cell: [(w * 0.86 / cols as f32).min(196.0), (room / rows as f32).min(176.0)] }
    }
    fn page(&self) -> usize {
        self.cols * self.rows
    }
    fn pages(&self, n: usize) -> usize {
        n.div_ceil(self.page()).max(1)
    }
    fn icon(&self) -> f32 {
        (self.cell[1] * 0.5).min(84.0)
    }
    /// Ô thứ i trong trang của nó.
    fn at(&self, i: usize) -> [f32; 4] {
        let (i, [cw, ch]) = (i % self.page(), self.cell);
        [(self.w - cw * self.cols as f32) / 2.0 + cw * (i % self.cols) as f32, TOP + ch * (i / self.cols) as f32, cw, ch]
    }
    /// Phím mũi tên dời ô đang chọn; chưa chọn gì thì chọn ô đầu của trang đang xem.
    fn walk(&self, sel: Option<usize>, page: usize, by: isize, n: usize) -> Option<usize> {
        match sel {
            _ if n == 0 => None,
            None => Some((page * self.page()).min(n - 1)),
            Some(s) => s.checked_add_signed(by).filter(|&t| t < n).or(sel),
        }
    }
}

pub struct Pad {
    pub p: Panel,
    pub dock: usize,
    pub leaving: bool,
    pub was: isize,
    pub ed: Edit,
    pub icons: HashMap<String, Option<ID2D1Bitmap1>>, // riêng của bảng này, đóng là trả lại hết
    grid: Grid,
    h: f32,
    list: Vec<usize>,
    page: usize,
    x: Spring,
    sel: Option<usize>,
    hot: Option<usize>,
    lit: Spring,
    held: Option<usize>,
    roll: f32,
    turned: Instant,
    born: Instant,
    blink: bool,
}
impl Pad {
    pub fn new(g: &Gfx, screen: RECT, k: f32, dock: usize, was: isize, apps: &Apps) -> Option<Self> {
        let back = g.mist(screen)?;
        let mut p = Panel::new(g, screen, k, true).ok()?;
        p.ink = 0.5;
        p.set_back(back, screen);
        p.catch(Some(screen));
        p.visible(true);
        p.show.go(1.0);
        let (w, h) = ((screen.right - screen.left) as f32 / k, (screen.bottom - screen.top) as f32 / k);
        let now = Instant::now();
        let mut s = Pad { p, dock, was, h, leaving: false, ed: Edit::default(), icons: HashMap::new(), grid: Grid::new(w, h), list: vec![], page: 0, x: Spring::new(0.0, 0.42, 0.9), sel: None, hot: None, lit: Spring::new(0.0, 0.2, 1.0), held: None, roll: 0.0, turned: now, born: now, blink: true };
        s.refresh(apps);
        Some(s)
    }
    /// Danh sách app hoặc chữ trong ô tìm vừa đổi.
    pub fn refresh(&mut self, apps: &Apps) {
        let q = self.ed.text();
        let find = !q.trim().is_empty();
        self.list = if find { apps.find(&q) } else { apps.shown() };
        (self.sel, self.hot, self.held) = ((find && !self.list.is_empty()).then_some(0), None, None);
        self.page = if find { 0 } else { self.page.min(self.grid.pages(self.list.len()) - 1) };
        self.x.jump(self.page as f32);
        (self.born, self.p.dirty) = (Instant::now(), true);
    }
    /// Icon còn thiếu của trang đang xem, rồi tới hai trang bên cạnh.
    pub fn wants(&mut self, apps: &Apps) -> Vec<(String, i32)> {
        let (n, size) = (self.grid.page(), (self.grid.icon() * self.p.scale).round() as i32);
        let near = [Some(self.page), Some(self.page + 1), self.page.checked_sub(1)];
        let keys: Vec<String> = near.into_iter().flatten().flat_map(|p| self.list.iter().skip(p * n).take(n)).filter_map(|&i| apps.all.get(i)).map(|a| a.key()).collect();
        keys.into_iter().filter(|k| !self.icons.contains_key(k)).collect::<Vec<_>>().into_iter().map(|k| {
            self.icons.insert(k.clone(), None);
            (k, size)
        }).collect()
    }

    // ---------- Chuột và phím ----------

    fn dots(&self) -> (usize, f32) {
        let n = self.grid.pages(self.list.len());
        (n, self.grid.w / 2.0 - n as f32 * 10.0)
    }
    fn hit(&self, at: [f32; 2]) -> Option<usize> {
        let a = self.page * self.grid.page();
        (a..self.list.len().min(a + self.grid.page())).find(|&i| within(self.grid.at(i), at))
    }
    /// App nằm dưới con trỏ, để mở menu chuột phải.
    pub fn under(&self, at: [f32; 2]) -> Option<usize> {
        self.hit(at).map(|i| self.list[i])
    }
    pub fn point(&mut self, at: [f32; 2]) {
        let hot = self.hit(at);
        if hot != self.hot {
            self.hot = hot;
            self.lit.jump(0.0);
            self.lit.go(hot.is_some() as u8 as f32);
            self.p.dirty = true;
        }
    }
    pub fn down(&mut self, at: [f32; 2]) {
        self.held = self.hit(at);
        self.p.dirty = true;
    }
    /// Bấm vào app thì mở, vào dấu chấm thì sang trang đó, vào chỗ trống thì đóng.
    pub fn up(&mut self, at: [f32; 2], apps: &Apps) -> Do {
        let (was, now) = (self.held.take(), self.hit(at));
        self.p.dirty = true;
        if was.is_some() || now.is_some() {
            return if was == now { self.open(now, apps) } else { Do::None };
        }
        let (n, x) = self.dots();
        if at[1] > self.h - FOOT && at[0] >= x && at[0] < x + n as f32 * 20.0 {
            self.turn(((at[0] - x) / 20.0) as usize);
            return Do::None;
        }
        if within([(self.grid.w - FIND[0]) / 2.0, 0.0, FIND[0], TOP - 16.0], at) { Do::None } else { Do::Close }
    }
    fn open(&self, i: Option<usize>, apps: &Apps) -> Do {
        i.and_then(|i| apps.all.get(*self.list.get(i)?)).map_or(Do::None, |a| Do::App(a.id.clone(), false))
    }
    pub fn turn(&mut self, to: usize) {
        self.page = to.min(self.grid.pages(self.list.len()) - 1);
        self.x.go(self.page as f32);
        (self.hot, self.p.dirty) = (None, true);
        if self.sel.is_some_and(|s| s / self.grid.page() != self.page) {
            self.sel = None;
        }
    }
    /// Mỗi nấc lăn một trang; bàn di gửi nhiều nấc nhỏ thì cộng dồn, và nghỉ một nhịp giữa hai trang.
    pub fn wheel(&mut self, by: f32) {
        self.roll = if self.roll * by < 0.0 { by } else { self.roll + by };
        if self.roll.abs() >= 1.0 {
            if self.turned.elapsed() > Duration::from_millis(220) {
                self.turn(if self.roll > 0.0 { self.page.saturating_sub(1) } else { self.page + 1 });
                self.turned = Instant::now();
            }
            self.roll = 0.0;
        }
    }
    pub fn key(&mut self, vk: u16, apps: &Apps) -> Do {
        (self.born, self.p.dirty) = (Instant::now(), true);
        let row = self.grid.cols as isize;
        let by = match VIRTUAL_KEY(vk) {
            VK_ESCAPE if self.ed.text().is_empty() => return Do::Close,
            VK_ESCAPE => {
                self.ed = Edit::default();
                self.refresh(apps);
                return Do::None;
            }
            VK_RETURN => return self.open(self.sel, apps),
            VK_LEFT => -1,
            VK_RIGHT => 1,
            VK_UP => -row,
            VK_DOWN => row,
            VK_PRIOR => {
                self.turn(self.page.saturating_sub(1));
                return Do::None;
            }
            VK_NEXT => {
                self.turn(self.page + 1);
                return Do::None;
            }
            _ => {
                if self.ed.key(vk, sys::down(VK_SHIFT), sys::down(VK_CONTROL)) && vk == VK_DELETE.0 {
                    self.refresh(apps);
                }
                return Do::None;
            }
        };
        self.sel = self.grid.walk(self.sel, self.page, by, self.list.len());
        if let Some(s) = self.sel {
            self.turn(s / self.grid.page());
        }
        Do::None
    }
    pub fn typed(&mut self, c: char, apps: &Apps) {
        if self.ed.typed(c) {
            self.refresh(apps);
        }
    }

    // ---------- Chuyển động và vẽ ----------

    pub fn pulse(&mut self) {
        let on = self.born.elapsed().as_millis() / 530 % 2 == 0;
        self.p.dirty |= on != self.blink;
        self.blink = on;
    }
    pub fn step(&mut self, dt: f32) -> bool {
        let m = self.p.step(dt) | self.x.step(dt) | self.lit.step(dt);
        self.p.dirty |= m;
        m
    }
    pub fn draw(&mut self, g: &Gfx, apps: &Apps) -> Result<()> {
        let (n, dx) = self.dots();
        let Pad { p, ed, icons, grid, h, list, page, x, sel, hot, lit, held, blink, .. } = self;
        let (w, h, size) = (grid.w, *h, grid.icon());
        // Tấm kính lớn hơn màn hình để viền của nó luôn ở ngoài, kể cả lúc còn đang phóng to
        let (mx, my) = (w * 0.06 + 40.0, h * 0.06 + 40.0);
        p.draw(g, [-mx, -my, w + 2.0 * mx, h + 2.0 * my], 0.0, 0.0, |g, pal, o| g.nest(mx, my, 1.0, 0.0, 0.0, |g| {
            let fx = (w - FIND[0]) / 2.0;
            g.pill(fx, 42.0, FIND[0], FIND[1], FIND[1] / 2.0, pal.fill, o);
            g.icon("M6,0 A6,6 0 1 1 5.9,0 M10.3,10.3 L15,15", fx + 14.0, 53.0, pal.dim, o, 1.9);
            ed.draw(g, pal, [fx + 40.0, 42.0, FIND[0] - 56.0, FIND[1]], 14.5, *blink, "Tìm ứng dụng", o);
            if list.is_empty() {
                let s = if apps.all.is_empty() { "Đang đọc danh sách ứng dụng…" } else { "Không có ứng dụng nào khớp" };
                g.text(s, 16.0, false, true, [0.0, h * 0.4, w, 30.0], pal.dim, o);
            }
            for q in 0..n {
                let off = (q as f32 - x.v) * w;
                if off.abs() >= w {
                    continue;
                }
                for i in q * grid.page()..list.len().min((q + 1) * grid.page()) {
                    let Some(a) = apps.all.get(list[i]) else { continue };
                    let r = grid.at(i);
                    let (cx, y) = (r[0] + off + r[2] / 2.0, r[1] + (r[3] - size - 28.0) / 2.0);
                    let on = if *sel == Some(i) { 1.7 } else { 0.0 } + if *hot == Some(i) { lit.v } else { 0.0 };
                    g.pill(cx - size * 0.5 - 22.0, y - 10.0, size + 44.0, size + 46.0, 20.0, pal.fill, on * o);
                    let s = size * if *held == Some(i) { 0.9 } else { 1.0 };
                    match icons.get(&a.key()) {
                        Some(Some(b)) => g.image(b, cx - s / 2.0, y + (size - s) / 2.0, s, s, o),
                        _ => g.pill(cx - s / 2.0, y + (size - s) / 2.0, s, s, s * 0.24, pal.fill, o),
                    }
                    let tw = (r[2] - 10.0).min(size + 80.0);
                    g.text(&a.name, 12.5, false, true, [cx - tw / 2.0, y + size + 7.0, tw, 20.0], pal.text, o);
                }
            }
            for i in 0..if n > 1 { n } else { 0 } {
                g.pill(dx + i as f32 * 20.0 + 6.0, h - 46.0, 8.0, 8.0, 4.0, pal.text, if i == *page { 0.95 * o } else { 0.32 * o });
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_grid_fits_every_screen() {
        for (w, h) in [(1536.0, 864.0), (2560.0, 1440.0), (1093.0, 614.0), (1080.0, 1920.0)] {
            let g = Grid::new(w, h);
            let (a, z) = (g.at(0), g.at(g.page() - 1));
            assert!(a[0] >= 0.0 && z[0] + z[2] <= w && z[1] + z[3] <= h - FOOT + 0.1, "{w}x{h}: {g:?}");
            assert!((a[0] - (w - z[0] - z[2])).abs() < 0.1);
            assert_eq!((g.pages(0), g.pages(g.page()), g.pages(g.page() + 1)), (1, 1, 2));
        }
    }
    #[test]
    fn arrows_walk_the_grid_and_stop_at_the_ends() {
        let g = Grid::new(1536.0, 864.0);
        assert_eq!(g.walk(None, 1, 1, 100), Some(g.page()));
        assert_eq!(g.walk(Some(0), 0, -1, 100), Some(0));
        assert_eq!(g.walk(Some(98), 2, 7, 100), Some(98));
        assert_eq!(g.walk(Some(3), 0, 7, 100), Some(10));
        assert_eq!(g.walk(None, 0, 1, 0), None);
    }
}

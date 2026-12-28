// Card đồ hoạ: một thiết bị dùng chung, mỗi bảng kính một chuỗi ảnh nhỏ do Windows (DWM) ghép lên màn hình.
use crate::glass::*;
use std::{cell::RefCell, collections::HashMap};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct2D::Common::*, Direct2D::*, Direct3D::*, Direct3D11::*, DirectComposition::*, DirectWrite::*, Dxgi::Common::*, Dxgi::*, Gdi::*};
use windows::core::*;
use windows_numerics::{Matrix3x2, Vector2};

pub struct Backdrop {
    sharp: ID3D11ShaderResourceView,
    soft: ID3D11ShaderResourceView,
    pub area: RECT,
    px: Vec<u32>,
    sw: usize,
    sh: usize,
}
impl Backdrop {
    pub fn histogram(&self, r: RECT) -> [u32; 256] {
        histogram(&self.px, self.sw, self.sh, self.area, r)
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Params {
    pub size: [f32; 4],
    pub lens: [f32; 4],
    pub tint: [f32; 4],
    pub map: [f32; 4],
    pub touch: [f32; 4],
    pub look: [f32; 4],
    pub center: [f32; 4],
    pub more: [f32; 4],
}

pub struct Gfx {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    dxgi: IDXGIDevice3,
    pub d2d: ID2D1DeviceContext,
    d2f: ID2D1Factory1,
    dw: IDWriteFactory,
    comp: IDCompositionDevice,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cb: ID3D11Buffer,
    smp: ID3D11SamplerState,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
    formats: RefCell<HashMap<(u32, bool, bool, bool, u32), IDWriteTextFormat>>,
    digits: RefCell<HashMap<char, (ID2D1PathGeometry1, f32)>>,
    paths: RefCell<HashMap<&'static str, ID2D1PathGeometry1>>,
}

pub struct Surface {
    chain: IDXGISwapChain1,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    back: Option<(ID3D11RenderTargetView, ID2D1Bitmap1)>,
    pub w: u32,
    pub h: u32,
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            // Card tiết kiệm điện nhất: card rời tốn gấp đôi bộ nhớ và cả pin. Không để driver mở thêm luồng riêng, đỡ khoảng 17 MB nữa
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
            let mut make = |a: Option<&IDXGIAdapter1>, kind| D3D11CreateDevice(a.map(|a| a.cast::<IDXGIAdapter>()).transpose()?.as_ref(), kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx));
            CreateDXGIFactory1::<IDXGIFactory6>()
                .and_then(|f| f.EnumAdapterByGpuPreference::<IDXGIAdapter1>(0, DXGI_GPU_PREFERENCE_MINIMUM_POWER))
                .and_then(|a| make(Some(&a), D3D_DRIVER_TYPE_UNKNOWN))
                .or_else(|_| make(None, D3D_DRIVER_TYPE_HARDWARE))
                .or_else(|_| make(None, D3D_DRIVER_TYPE_WARP))?; // không có card nào dùng được: vẽ bằng CPU
            let (dev, ctx) = (dev.unwrap(), ctx.unwrap());
            let dxgi: IDXGIDevice3 = dev.cast()?;
            let d2f: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2f.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let (mut vs, mut ps, mut cb, mut smp) = (None, None, None, None);
            dev.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/vs.cso")), None, Some(&mut vs))?;
            dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/ps.cso")), None, Some(&mut ps))?;
            dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: size_of::<Params>() as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))?;
            let m = D3D11_TEXTURE_ADDRESS_MIRROR;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT, AddressU: m, AddressV: m, AddressW: m, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut smp))?;
            let brush = d2d.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let cap = D2D1_CAP_STYLE_ROUND;
            let round = d2f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 { startCap: cap, endCap: cap, dashCap: cap, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() }, None)?.cast()?;
            Ok(Gfx { comp: DCompositionCreateDevice(&dxgi)?, dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, dev, ctx, dxgi, d2d, d2f, vs: vs.unwrap(), ps: ps.unwrap(), cb: cb.unwrap(), smp: smp.unwrap(), brush, round, formats: Default::default(), digits: Default::default(), paths: Default::default() })
        }
    }
    /// Thiết bị đã mất (đổi card, cập nhật driver): app phải dựng lại từ đầu.
    pub fn lost(&self) -> bool {
        unsafe { self.dev.GetDeviceRemovedReason().is_err() }
    }
    /// Trả lại bộ nhớ đệm của driver khi không có gì trên màn hình.
    pub fn trim(&self) {
        unsafe {
            self.ctx.ClearState();
            self.ctx.Flush();
            self.dxgi.Trim();
        }
    }

    fn texture(&self, px: &[u32], w: usize, h: usize) -> Result<ID3D11ShaderResourceView> {
        unsafe {
            let d = D3D11_TEXTURE2D_DESC { Width: w as u32, Height: h as u32, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8X8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
            let (mut t, mut v) = (None, None);
            self.dev.CreateTexture2D(&d, Some(&D3D11_SUBRESOURCE_DATA { pSysMem: px.as_ptr() as _, SysMemPitch: w as u32 * 4, SysMemSlicePitch: 0 }), Some(&mut t))?;
            self.dev.CreateShaderResourceView(&t.unwrap(), None, Some(&mut v))?;
            Ok(v.unwrap())
        }
    }
    /// Chụp vùng màn hình ngay sau kính. None khi màn hình đang khoá.
    pub fn backdrop(&self, area: RECT) -> Option<Backdrop> {
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        if w < 8 || h < 8 {
            return None;
        }
        let px = capture(area)?;
        self.behind(area, &px, soften(&px, w as usize, h as usize))
    }
    /// Cả màn hình mờ hẳn đi, cho bảng phủ kín: chỉ giữ ảnh thu nhỏ 16 lần nên rất nhẹ.
    pub fn mist(&self, area: RECT) -> Option<Backdrop> {
        let (w, h) = ((area.right - area.left) as usize, (area.bottom - area.top) as usize);
        let (px, sw, sh) = soften(&capture(area)?, w, h);
        let (far, fw, fh) = soften(&px, sw, sh);
        let t = self.texture(&far, fw, fh).ok()?;
        Some(Backdrop { sharp: t.clone(), soft: t, area, px, sw, sh })
    }
    /// Ảnh nền đã có sẵn điểm ảnh và bản làm mờ của nó.
    pub fn behind(&self, area: RECT, px: &[u32], (soft, sw, sh): (Vec<u32>, usize, usize)) -> Option<Backdrop> {
        let (w, h) = ((area.right - area.left) as usize, (area.bottom - area.top) as usize);
        Some(Backdrop { sharp: self.texture(px, w, h).ok()?, soft: self.texture(&soft, sw, sh).ok()?, area, px: soft, sw, sh })
    }

    pub fn surface(&self, hwnd: HWND, w: u32, h: u32) -> Result<Surface> {
        unsafe {
            let f: IDXGIFactory2 = self.dxgi.GetAdapter()?.GetParent()?;
            let d = DXGI_SWAP_CHAIN_DESC1 { Width: w, Height: h, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED, ..Default::default() };
            let chain = f.CreateSwapChainForComposition(&self.dev, &d, None)?;
            let target = self.comp.CreateTargetForHwnd(hwnd, false)?;
            let visual = self.comp.CreateVisual()?;
            visual.SetContent(&chain)?;
            target.SetRoot(&visual)?;
            self.comp.Commit()?;
            Ok(Surface { chain, _target: target, _visual: visual, back: None, w, h })
        }
    }

    pub fn draw(&self, s: &mut Surface, scale: f32, b: Option<&Backdrop>, p: &Params, content: impl FnOnce(&Gfx)) -> Result<()> {
        unsafe {
            if s.back.is_none() {
                let t: ID3D11Texture2D = s.chain.GetBuffer(0)?;
                let mut v = None;
                self.dev.CreateRenderTargetView(&t, None, Some(&mut v))?;
                let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0 * scale, dpiY: 96.0 * scale, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default() };
                s.back = Some((v.unwrap(), self.d2d.CreateBitmapFromDxgiSurface(&t.cast::<IDXGISurface>()?, Some(&props))?));
            }
            let (view, bmp) = s.back.as_ref().unwrap();
            let c = &self.ctx;
            if let Some(b) = b {
            c.UpdateSubresource(&self.cb, 0, None, p as *const _ as _, 0, 0);
            c.OMSetRenderTargets(Some(&[Some(view.clone())]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: s.w as f32, Height: s.h as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(&self.ps, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.smp.clone())]));
            c.PSSetShaderResources(0, Some(&[Some(b.sharp.clone()), Some(b.soft.clone())]));
            c.Draw(3, 0);
            c.OMSetRenderTargets(None, None);
            c.PSSetShaderResources(0, Some(&[None, None]));
            } else {
                c.ClearRenderTargetView(view, &[0.0; 4]); // không có tấm kính, chỉ có nội dung
            }

            self.d2d.SetTarget(bmp);
            self.d2d.SetDpi(96.0 * scale, 96.0 * scale);
            self.d2d.BeginDraw();
            self.d2d.SetTransform(&Matrix3x2::identity());
            content(self);
            let r = self.d2d.EndDraw(None, None);
            self.d2d.SetTarget(None);
            r?;
            s.chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }

    /// Vẽ ra một ảnh thường, không có kính; trả các điểm ảnh BGRA.
    pub fn snapshot(&self, w: u32, h: u32, scale: f32, content: impl FnOnce(&Gfx)) -> Result<Vec<u32>> {
        unsafe {
            let size = D2D_SIZE_U { width: w, height: h };
            let make = |o| self.d2d.CreateBitmap(size, None, 0, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0 * scale, dpiY: 96.0 * scale, bitmapOptions: o, ..Default::default() });
            let (from, to) = (make(D2D1_BITMAP_OPTIONS_TARGET)?, make(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?);
            self.d2d.SetTarget(&from);
            self.d2d.SetDpi(96.0 * scale, 96.0 * scale);
            self.d2d.BeginDraw();
            self.d2d.SetTransform(&Matrix3x2::identity());
            self.d2d.Clear(None);
            content(self);
            let r = self.d2d.EndDraw(None, None);
            self.d2d.SetTarget(None);
            r?;
            to.CopyFromBitmap(None, &from, None)?;
            let m = to.Map(D2D1_MAP_OPTIONS_READ)?;
            let px = (0..h as usize).flat_map(|y| std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize) as *const u32, w as usize)).copied().collect();
            to.Unmap()?;
            Ok(px)
        }
    }
    /// Số điểm ảnh màn hình trên một đơn vị vẽ.
    pub fn dpi(&self) -> f32 {
        let (mut x, mut y) = (96.0, 96.0);
        unsafe { self.d2d.GetDpi(&mut x, &mut y) };
        x / 96.0
    }

    // ---------- Vẽ nội dung ----------

    pub fn shift(&self, x: f32, y: f32, zoom: f32, cx: f32, cy: f32) {
        // phóng quanh (cx, cy) rồi dời
        unsafe { self.d2d.SetTransform(&Matrix3x2 { M11: zoom, M12: 0.0, M21: 0.0, M22: zoom, M31: x + cx * (1.0 - zoom), M32: y + cy * (1.0 - zoom) }) }
    }
    pub fn place(&self) -> Matrix3x2 {
        let mut m = Matrix3x2::identity();
        unsafe { self.d2d.GetTransform(&mut m) };
        m
    }
    pub fn put(&self, m: &Matrix3x2) {
        unsafe { self.d2d.SetTransform(m) };
    }
    /// Vẽ trong hệ toạ độ con: dời đi (dx, dy) và phóng quanh (cx, cy).
    pub fn nest(&self, dx: f32, dy: f32, zoom: f32, cx: f32, cy: f32, content: impl FnOnce(&Gfx)) {
        unsafe {
            let mut old = Matrix3x2::identity();
            self.d2d.GetTransform(&mut old);
            self.d2d.SetTransform(&(Matrix3x2 { M11: zoom, M12: 0.0, M21: 0.0, M22: zoom, M31: dx + cx * (1.0 - zoom), M32: dy + cy * (1.0 - zoom) } * old));
            content(self);
            self.d2d.SetTransform(&old);
        }
    }
    fn paint(&self, c: Color, o: f32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&d2(c, o.clamp(0.0, 1.0))) };
        &self.brush
    }
    pub fn pill(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color, o: f32) {
        if o > 0.0 && w > 0.0 {
            unsafe { self.d2d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, radiusX: r, radiusY: r }, self.paint(c, o)) }
        }
    }
    fn format(&self, size: f32, bold: bool, center: bool, wrap: bool, line: f32) -> Result<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, bold, center, wrap, (line * 10.0) as u32);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let f = self.dw.CreateTextFormat(w!("Segoe UI"), None, if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL }, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("vi"))?;
            f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            f.SetTextAlignment(if center { DWRITE_TEXT_ALIGNMENT_CENTER } else { DWRITE_TEXT_ALIGNMENT_LEADING })?;
            if line > 0.0 {
                f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, line * 0.8)?;
            }
            let dots = self.dw.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            self.formats.borrow_mut().insert(key, f.clone());
            Ok(f)
        }
    }
    pub fn text(&self, s: &str, size: f32, bold: bool, center: bool, r: [f32; 4], c: Color, o: f32) {
        self.write(s, size, bold, center, false, 0.0, r, c, o);
    }
    /// Một dòng, canh phải.
    pub fn right(&self, s: &str, size: f32, bold: bool, r: [f32; 4], c: Color, o: f32) {
        let w = (self.measure(s, size, bold) + 1.0).min(r[2]);
        self.text(s, size, bold, false, [r[0] + r[2] - w, r[1], w, r[3]], c, o);
    }
    /// Đoạn chữ tự xuống dòng, mỗi dòng cao `line`.
    pub fn block(&self, s: &str, size: f32, bold: bool, center: bool, line: f32, r: [f32; 4], c: Color, o: f32) {
        self.write(s, size, bold, center, true, line, r, c, o);
    }
    /// Chữ tự xuống dòng, canh giữa, bắt đầu từ mép trên; phần thừa bị cắt.
    pub fn lines(&self, s: &str, size: f32, r: [f32; 4], c: Color, o: f32) {
        self.write(s, size, false, true, true, 0.0, r, c, o);
    }
    fn write(&self, s: &str, size: f32, bold: bool, center: bool, wrap: bool, line: f32, r: [f32; 4], c: Color, o: f32) {
        if o <= 0.0 {
            return;
        }
        let Ok(f) = self.format(size, bold, center, wrap, line) else { return };
        let s: Vec<u16> = s.encode_utf16().collect();
        let r = D2D_RECT_F { left: r[0], top: r[1], right: r[0] + r[2], bottom: r[1] + r[3] };
        unsafe { self.d2d.DrawText(&s, &f, &r, self.paint(c, o), D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL) }
    }
    pub fn measure(&self, s: &str, size: f32, bold: bool) -> f32 {
        let s: Vec<u16> = s.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = self.format(size, bold, false, false, 0.0).and_then(|f| self.dw.CreateTextLayout(&s, &f, 9000.0, 40.0)).and_then(|l| l.GetMetrics(&mut m));
        }
        m.widthIncludingTrailingWhitespace
    }
    pub fn ring(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color, o: f32, width: f32) {
        unsafe { self.d2d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, radiusX: r, radiusY: r }, self.paint(c, o), width, None) }
    }
    /// Cung tròn tiến độ, bắt đầu từ đỉnh, theo chiều kim đồng hồ.
    pub fn arc(&self, cx: f32, cy: f32, r: f32, part: f32, c: Color, o: f32, width: f32) {
        let part = part.clamp(0.0, 0.9999);
        if part < 0.002 {
            return;
        }
        let a = part * std::f32::consts::TAU;
        unsafe {
            let _ = self.d2f.CreatePathGeometry().and_then(|g| {
                let s = g.Open()?;
                s.BeginFigure(Vector2 { X: cx, Y: cy - r }, D2D1_FIGURE_BEGIN_HOLLOW);
                s.AddArc(&D2D1_ARC_SEGMENT { point: Vector2 { X: cx + r * a.sin(), Y: cy - r * a.cos() }, size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if part > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
                s.EndFigure(D2D1_FIGURE_END_OPEN);
                s.Close()?;
                self.d2d.DrawGeometry(&g, self.paint(c, o), width, &self.round);
                Ok(())
            });
        }
    }
    fn gradient(&self, a: f32, b: f32) -> Result<ID2D1GradientStopCollection> {
        let stop = |position, a| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a } };
        unsafe { self.d2d.CreateGradientStopCollection(&[stop(0.0, a), stop(1.0, b)], D2D1_COLOR_SPACE_SRGB, D2D1_COLOR_SPACE_SRGB, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_EXTEND_MODE_CLAMP, D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED).map(|g| g.into()) }
    }
    /// Quầng màu toả từ góc trên trái của một tấm bo góc.
    pub fn aura(&self, r: [f32; 4], radius: f32, c: Color, o: f32) {
        let stop = |position, a| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a } };
        unsafe {
            let _ = self.d2d.CreateGradientStopCollection(&[stop(0.0, c[3]), stop(1.0, 0.0)], D2D1_COLOR_SPACE_SRGB, D2D1_COLOR_SPACE_SRGB, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_EXTEND_MODE_CLAMP, D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED).and_then(|s| {
                let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: Vector2 { X: r[0] + r[2] * 0.18, Y: r[1] + r[3] * 0.35 }, gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 }, radiusX: r[2] * 0.85, radiusY: r[3] * 1.2 };
                let b = self.d2d.CreateRadialGradientBrush(&p, Some(&D2D1_BRUSH_PROPERTIES { opacity: o, transform: Matrix3x2::identity() }), &s)?;
                self.d2d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: r[0], top: r[1], right: r[0] + r[2], bottom: r[1] + r[3] }, radiusX: radius, radiusY: radius }, &b);
                Ok(())
            });
        }
    }
    /// Biểu đồ: đường cong mềm qua các điểm, phần dưới tô nhạt dần tới `bottom`.
    pub fn curve(&self, p: &[[f32; 2]], bottom: f32, c: Color, o: f32) {
        let v = |x, y| Vector2 { X: x, Y: y };
        let shape = |closed: bool| -> Result<ID2D1PathGeometry1> {
            unsafe {
                let g = self.d2f.CreatePathGeometry()?;
                let s = g.Open()?;
                if closed {
                    s.BeginFigure(v(p[0][0], bottom), D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLine(v(p[0][0], p[0][1]));
                } else {
                    s.BeginFigure(v(p[0][0], p[0][1]), D2D1_FIGURE_BEGIN_HOLLOW);
                }
                for w in p.windows(2) {
                    let m = (w[0][0] + w[1][0]) / 2.0;
                    s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(m, w[0][1]), point2: v(m, w[1][1]), point3: v(w[1][0], w[1][1]) });
                }
                if closed {
                    s.AddLine(v(p[p.len() - 1][0], bottom));
                }
                s.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
                s.Close()?;
                Ok(g)
            }
        };
        if p.len() > 1 && let (Ok(area), Ok(line)) = (shape(true), shape(false)) {
            unsafe {
                self.d2d.FillGeometry(&area, self.paint(c, 0.13 * o), None);
                self.d2d.DrawGeometry(&line, self.paint(c, o), 2.0, &self.round);
            }
        }
    }
    /// Chữ số lớn bằng kính sáng, dòng cao 152. Trả bề ngang của chữ.
    pub fn digit(&self, c: char, x: f32, y: f32, o: f32) -> f32 {
        const SIZE: f32 = 150.0;
        let found = self.digits.borrow().get(&c).cloned();
        let made = found.map(Ok).unwrap_or_else(|| unsafe {
            let (mut fonts, mut at, mut there) = (None, 0, BOOL(0));
            self.dw.GetSystemFontCollection(&mut fonts, false)?;
            let fonts = fonts.ok_or(Error::empty())?;
            fonts.FindFamilyName(w!("Segoe UI"), &mut at, &mut there)?;
            let face = fonts.GetFontFamily(at)?.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?.CreateFontFace()?;
            let (mut id, mut m, mut f) = (0u16, DWRITE_GLYPH_METRICS::default(), DWRITE_FONT_METRICS::default());
            face.GetGlyphIndices(&(c as u32), 1, &mut id)?;
            face.GetDesignGlyphMetrics(&id, 1, &mut m, false)?;
            face.GetMetrics(&mut f);
            let g = self.d2f.CreatePathGeometry()?;
            let s = g.Open()?;
            face.GetGlyphRunOutline(SIZE, &id, None, None, 1, false, false, &s.cast::<ID2D1SimplifiedGeometrySink>()?)?;
            s.Close()?;
            let r = (g, m.advanceWidth as f32 * SIZE / f.designUnitsPerEm as f32);
            self.digits.borrow_mut().insert(c, r.clone());
            Result::Ok(r)
        });
        let Ok((g, w)) = made else { return 0.0 };
        if o > 0.0 {
            // Segoe UI: chân chữ nằm dưới đỉnh dòng 1,079 lần cỡ chữ
            self.nest(x, y - 26.0 + SIZE * 1.079, 1.0, 0.0, 0.0, |_| unsafe {
                let r = g.GetBounds(None).unwrap_or_default();
                let brush = |a, b, to: Vector2| self.gradient(a, b).and_then(|s| self.d2d.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: r.left, Y: r.top }, endPoint: to }, Some(&D2D1_BRUSH_PROPERTIES { opacity: o, transform: Matrix3x2::identity() }), &s));
                if let (Ok(fill), Ok(edge)) = (brush(0.933, 0.69, Vector2 { X: r.left, Y: r.bottom }), brush(1.0, 0.275, Vector2 { X: r.left + (r.right - r.left) * 0.5, Y: r.top + (r.bottom - r.top) * 0.866 })) {
                    self.d2d.FillGeometry(&g, &fill, None);
                    self.d2d.DrawGeometry(&g, &edge, 1.4, &self.round);
                }
            });
        }
        w
    }
    /// Vẽ nội dung kèm bóng đổ mềm phía dưới.
    pub fn shadowed(&self, blur: f32, down: f32, dark: f32, content: impl FnOnce(&Gfx)) -> Result<()> {
        unsafe {
            let (d, list) = (&self.d2d, self.d2d.CreateCommandList()?);
            let was = d.GetTarget()?;
            d.SetTarget(&list);
            content(self);
            d.SetTarget(&was);
            list.Close()?;
            let e = d.CreateEffect(&CLSID_D2D1Shadow)?;
            e.SetInput(0, &list, true);
            e.SetValue(D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &blur.to_ne_bytes())?;
            e.SetValue(D2D1_SHADOW_PROP_COLOR.0 as u32, D2D1_PROPERTY_TYPE_VECTOR4, &[0.0, 0.0, 0.0, dark].map(f32::to_ne_bytes).concat())?;
            d.SetTransform(&Matrix3x2::identity());
            d.DrawImage(&e.GetOutput()?, Some(&Vector2 { X: 0.0, Y: down }), None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            d.DrawImage(&list, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            Ok(())
        }
    }
    /// Ảnh vuông cạnh `side` điểm ảnh, thu về `size` và bo góc.
    pub fn picture(&self, b: &ID2D1Bitmap1, side: f32, x: f32, y: f32, size: f32, r: f32, o: f32) {
        let k = size / side;
        let look = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
        let how = D2D1_BRUSH_PROPERTIES { opacity: o.clamp(0.0, 1.0), transform: Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y } };
        unsafe {
            if let Ok(p) = self.d2d.CreateBitmapBrush(b, Some(&look), Some(&how)) {
                self.d2d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + size, bottom: y + size }, radiusX: r, radiusY: r }, &p);
            }
        }
    }
    /// Vẽ trong một khung, hai mép trên dưới tan dần (top, bottom: 0 rõ nét, 1 tan hẳn).
    pub fn fade(&self, r: [f32; 4], top: f32, bottom: f32, content: impl FnOnce(&Gfx)) {
        let stop = |position: f32, a: f32| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a } };
        let e = (22.0 / r[3]).min(0.5);
        let stops = [stop(0.0, 1.0 - top), stop(e, 1.0), stop(1.0 - e, 1.0), stop(1.0, 1.0 - bottom)];
        let area = D2D_RECT_F { left: r[0], top: r[1], right: r[0] + r[2], bottom: r[1] + r[3] };
        unsafe {
            let brush = self.d2d.CreateGradientStopCollection(&stops, D2D1_COLOR_SPACE_SRGB, D2D1_COLOR_SPACE_SRGB, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_EXTEND_MODE_CLAMP, D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED)
                .and_then(|g| self.d2d.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: area.top }, endPoint: Vector2 { X: 0.0, Y: area.bottom } }, None, &g))
                .and_then(|b| b.cast::<ID2D1Brush>());
            self.d2d.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let soft = (top > 0.01 || bottom > 0.01) && brush.is_ok();
            if soft {
                let mut p = D2D1_LAYER_PARAMETERS1 { contentBounds: area, maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2::identity(), opacity: 1.0, opacityBrush: std::mem::ManuallyDrop::new(brush.ok()), ..Default::default() };
                self.d2d.PushLayer(&p, None);
                std::mem::ManuallyDrop::drop(&mut p.opacityBrush);
            }
            content(self);
            if soft {
                self.d2d.PopLayer();
            }
            self.d2d.PopAxisAlignedClip();
        }
    }
    /// Hình vẽ theo cú pháp đường của SVG (M L H V A C Z). width 0 = tô đặc.
    pub fn icon(&self, d: &'static str, x: f32, y: f32, c: Color, o: f32, width: f32) {
        let g = {
            let mut all = self.paths.borrow_mut();
            if !all.contains_key(d) {
                let Ok(g) = self.path(d) else { return };
                all.insert(d, g);
            }
            all[d].clone()
        };
        unsafe {
            let mut old = Matrix3x2::identity();
            self.d2d.GetTransform(&mut old);
            self.d2d.SetTransform(&(Matrix3x2::translation(x, y) * old));
            if width > 0.0 {
                self.d2d.DrawGeometry(&g, self.paint(c, o), width, &self.round)
            } else {
                self.d2d.FillGeometry(&g, self.paint(c, o), None)
            }
            self.d2d.SetTransform(&old);
        }
    }
    fn path(&self, d: &str) -> Result<ID2D1PathGeometry1> {
        unsafe {
            let g = self.d2f.CreatePathGeometry()?;
            let s = g.Open()?;
            let (mut cur, mut open) = (Vector2 { X: 0.0, Y: 0.0 }, false);
            for (op, n) in commands(d) {
                match op {
                    'M' => {
                        if open {
                            s.EndFigure(D2D1_FIGURE_END_OPEN);
                        }
                        cur = Vector2 { X: n[0], Y: n[1] };
                        s.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED);
                        open = true;
                    }
                    'Z' => {
                        s.EndFigure(D2D1_FIGURE_END_CLOSED);
                        open = false;
                    }
                    'A' => {
                        cur = Vector2 { X: n[5], Y: n[6] };
                        s.AddArc(&D2D1_ARC_SEGMENT { point: cur, size: D2D_SIZE_F { width: n[0], height: n[1] }, rotationAngle: n[2], sweepDirection: if n[4] > 0.0 { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE }, arcSize: if n[3] > 0.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
                    }
                    'C' => {
                        cur = Vector2 { X: n[4], Y: n[5] };
                        s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: Vector2 { X: n[0], Y: n[1] }, point2: Vector2 { X: n[2], Y: n[3] }, point3: cur });
                    }
                    _ => {
                        match op {
                            'H' => cur.X = n[0],
                            'V' => cur.Y = n[0],
                            _ => cur = Vector2 { X: n[0], Y: n[1] },
                        }
                        s.AddLine(cur);
                    }
                }
            }
            if open {
                s.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            s.Close()?;
            Ok(g)
        }
    }
    pub fn image(&self, b: &ID2D1Bitmap1, x: f32, y: f32, w: f32, h: f32, o: f32) {
        unsafe { self.d2d.DrawBitmap(b, Some(&D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }), o.clamp(0.0, 1.0), D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) }
    }
    pub fn bitmap(&self, px: &[u32], w: u32, h: u32) -> Option<ID2D1Bitmap1> {
        let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        unsafe { self.d2d.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as _), w * 4, &p).ok() }
    }
}

/// Tách chuỗi đường thành lệnh và số; hai lệnh vẽ cung nối nhau vẫn hiểu được.
fn commands(d: &str) -> Vec<(char, Vec<f32>)> {
    let mut out: Vec<(char, Vec<f32>)> = Vec::new();
    for (i, c) in d.char_indices().filter(|(_, c)| c.is_ascii_alphabetic()) {
        let rest = &d[i + 1..];
        let end = rest.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(rest.len());
        out.push((c, rest[..end].split([' ', ',']).filter_map(|s| s.parse().ok()).collect()));
    }
    out
}

pub fn capture(r: RECT) -> Option<Vec<u32>> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    unsafe {
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let out = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok().and_then(|b| {
            let old = SelectObject(dc, b.into());
            let ok = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY).is_ok();
            let _ = GdiFlush();
            let px = ok.then(|| std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec());
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
            px
        });
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn path_commands_are_split() {
        let c = super::commands("M0,4.5 A11,11 0 0 1 16,4.5 H3 V.5 Z");
        assert_eq!(c.iter().map(|c| c.0).collect::<String>(), "MAHVZ");
        assert_eq!(c[1].1, [11.0, 11.0, 0.0, 0.0, 1.0, 16.0, 4.5]);
        assert_eq!(c[3].1, [0.5]);
    }
}

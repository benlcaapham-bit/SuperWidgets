// Biên dịch shader kính lúc build, nên lúc chạy không phải nạp trình biên dịch shader. Gắn icon và manifest vào exe.
use windows::Win32::Graphics::Direct3D::{Fxc::*, ID3DBlob};
use windows::core::{PCSTR, s};

/// Một mục của file .res (dạng 32 bit): đầu mục 32 byte rồi tới dữ liệu, chẵn 4 byte.
fn entry(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    [0xFFFF, kind, 0xFFFF, id, 0, 0, 0, 0x0409, 0, 0, 0, 0].iter().for_each(|v: &u16| out.extend(v.to_le_bytes()));
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}
/// Máy không có trình biên dịch tài nguyên nào, mà LLD đọc thẳng được .res, nên tự ghi.
fn resources(ico: &[u8], manifest: &[u8]) -> Vec<u8> {
    let (icon, group, xml) = (3, 14, 24);
    let mut out = vec![];
    entry(&mut out, 0, 0, &[]);
    let n = u16::from_le_bytes([ico[4], ico[5]]);
    // Bảng trong exe giống bảng của .ico, chỉ thay vị trí ảnh (4 byte) bằng số của ảnh (2 byte)
    let mut table = ico[..6].to_vec();
    for i in 0..n {
        let e = &ico[6 + 16 * i as usize..][..16];
        let at = |k: usize| u32::from_le_bytes(e[k..k + 4].try_into().unwrap()) as usize;
        entry(&mut out, icon, i + 1, &ico[at(12)..][..at(8)]);
        table.extend(&e[..12]);
        table.extend((i + 1).to_le_bytes());
    }
    entry(&mut out, group, 1, &table);
    entry(&mut out, xml, 1, manifest);
    out
}

fn main() {
    println!("cargo:rerun-if-changed=src/glass.hlsl");
    let src = std::fs::read("src/glass.hlsl").unwrap();
    let out = std::env::var("OUT_DIR").unwrap();
    println!("cargo:rerun-if-changed=app.ico\ncargo:rerun-if-changed=app.manifest");
    std::fs::write(format!("{out}/app.res"), resources(&std::fs::read("app.ico").unwrap(), &std::fs::read("app.manifest").unwrap())).unwrap();
    println!("cargo:rustc-link-arg-bins={out}/app.res");
    for (entry, target, file) in [(s!("vs"), s!("vs_5_0"), "vs.cso"), (s!("ps"), s!("ps_5_0"), "ps.cso")] {
        let (mut code, mut err): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
        let r = unsafe { D3DCompile(src.as_ptr() as _, src.len(), PCSTR::null(), None, None, entry, target, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut code, Some(&mut err)) };
        let bytes = |b: &ID3DBlob| unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec() };
        if r.is_err() {
            panic!("{}", err.map(|e| String::from_utf8_lossy(&bytes(&e)).into_owned()).unwrap_or_default());
        }
        std::fs::write(format!("{out}/{file}"), bytes(&code.unwrap())).unwrap();
    }
}

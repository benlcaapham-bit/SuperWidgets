// Kính lỏng: mặt cắt "convex squircle", khúc xạ theo định luật Snell, tán sắc nhẹ, viền sáng và quầng sáng theo con trỏ.
sampler2D sharp : register(s0);   // phần nền ngay sau kính, rộng thêm lề mỗi phía
sampler2D soft  : register(s1);   // toàn bộ nền đã làm mờ
float4 size  : register(c0);      // rộng, cao của cả cửa sổ
float4 lens  : register(c1);      // bề rộng viền cong, độ dày, tán sắc, mức hiện hình 0..1
float4 tint  : register(c2);      // màu phủ và độ đậm
float4 map   : register(c3);      // đổi toạ độ sang ảnh mờ: gốc x, y, tỉ lệ x, y
float4 touch : register(c4);      // con trỏ x, y (điểm ảnh), quầng sáng 0..1, độ nhấc 0..1
float4 box   : register(c6);      // lề ngang, lề dọc, bán kính góc, tâm kính lệch xuống
float4 look  : register(c5);      // độ sáng viền, độ rực màu, bóng đổ, độ trong của viền

float4 main(float2 uv : TEXCOORD) : COLOR
{
    float2 full = size.xy, p0 = uv * full - full * 0.5, p = p0 - float2(0, box.w), h = full * 0.5 - box.xy;
    float r = box.z;
    // Góc "liên tục" kiểu Apple: chuẩn L2.6 thay cho cung tròn
    float2 q = abs(p) - h + r, m = max(q, 0.0001);
    float2 e = pow(m, 2.6);
    float l = pow(e.x + e.y, 1 / 2.6);
    float corner = step(0.001, min(q.x, q.y));
    float d = (max(q.x, q.y) > 0 ? l : max(q.x, q.y)) - r;     // khoảng cách tới mép, âm = bên trong
    float2 g = corner > 0 ? pow(m / l, 1.6) : (q.x > q.y ? float2(1, 0) : float2(0, 1));
    float2 n = normalize(g) * (p >= 0 ? 1 : -1);

    float show = lens.w;
    float cover = saturate(0.5 - d) * show;
    // Bóng đổ mềm phía ngoài
    float2 ps = p - float2(0, 5 + 5 * touch.w);
    float2 qs = max(abs(ps) - h + r, 0);
    float ds = max(length(qs) - r, 0);
    float reach = 7 + 5 * touch.w;
    float shadow = look.z * show * exp(-ds * ds / (reach * reach)) * saturate(1 - ds / (min(min(box.x, box.y), 36) - 6));

    // Mặt kính cong: y = (1-(1-x)^4)^(1/4)
    float x = saturate(-d / lens.x), k = 1 - x;
    float k3 = k * k * k, y = pow(max(1 - k3 * k, 0.0001), 0.25);
    float slope = min(k3 / max(y * y * y, 0.02), 9);
    float a = atan(slope), b = asin(sin(a) / 1.5);
    float bend = tan(a - b) * (lens.y * y + 6) * show;
    bend = min(bend, lens.x * 1.6);
    // Tia sáng gập vào trong; phần giữa phóng to rất nhẹ như một thấu kính mỏng
    float2 s = p0 - n * bend - p * 0.012 * show;
    float2 c0 = s / full + 0.5;
    float2 split = n * bend * lens.z / full;

    float3 blur = tex2D(soft, map.xy + c0 * map.zw).rgb;
    float3 clear = float3(tex2D(sharp, c0 - split).r, tex2D(sharp, c0).g, tex2D(sharp, c0 + split).b);
    float edge = saturate(1 - x);
    float3 col = lerp(blur, clear, look.w * smoothstep(0, 0.9, edge));
    float lum = dot(col, float3(0.2126, 0.7152, 0.0722));
    col = saturate(lum + (col - lum) * look.y);
    col = lerp(col, tint.rgb, tint.a * (1 - 0.45 * edge * edge));

    // Viền sáng: mạnh ở góc trên trái, dội lại ở góc dưới phải
    float2 L = normalize(float2(-0.6, -0.8));
    float nl = dot(n, L), rim = exp(-pow((d + 1.0) / 0.85, 2));
    float spec = rim * (0.16 + 0.84 * (nl > 0 ? nl * nl : 0.55 * nl * nl));
    float sheen = pow(edge, 5) * (nl > 0 ? nl * nl : 0.4 * nl * nl) * 0.22;
    // Quầng sáng toả từ con trỏ, đậm hơn ở viền gần đó
    float2 t = p0 - (touch.xy - full * 0.5);
    float glow = touch.z * exp(-dot(t, t) / 9000);
    col += look.x * (spec + sheen) + glow * (0.07 + 0.55 * rim);
    // Đường tối rất mảnh ngoài cùng để tách khỏi nền sáng
    col *= 1 - 0.16 * exp(-pow((d + 0.1) / 0.5, 2));

    col = saturate(col);
    float alpha = cover + shadow * (1 - cover);
    return float4(col * cover, alpha);
}

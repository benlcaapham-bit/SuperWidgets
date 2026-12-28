// Kính lỏng, dịch từ ../src/Glass.hlsl: mặt cắt "convex squircle", khúc xạ theo định luật Snell, tán sắc nhẹ, viền sáng, quầng sáng theo con trỏ.
Texture2D sharpT : register(t0);  // màn hình ngay sau kính
Texture2D softT : register(t1);   // cùng vùng đó, đã làm mờ
SamplerState smp : register(s0);  // lặp đối xứng ở mép
cbuffer C : register(b0)
{
    float4 size;   // rộng, cao của cửa sổ; tỉ lệ phóng màn hình
    float4 lens;   // bề rộng viền cong, độ dày, tán sắc, mức hiện hình 0..1
    float4 tint;   // màu phủ và độ đậm
    float4 map;    // đổi toạ độ cửa sổ sang ảnh nền: gốc x, y, tỉ lệ x, y
    float4 touch;  // con trỏ x, y, quầng sáng 0..1
    float4 look;   // độ sáng viền, độ rực màu, bóng đổ, độ trong của viền
    float4 box;    // tâm kính x, y; nửa rộng, nửa cao
    float4 more;   // bán kính góc, tầm tối đa của bóng
};
struct V { float4 p : SV_Position; float2 uv : TEXCOORD; };
V vs(uint i : SV_VertexID) { V o; o.uv = float2((i << 1) & 2, i & 2); o.p = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1); return o; }
float2 at(float2 c) { return map.xy + c * map.zw; }

float4 ps(V v) : SV_Target
{
    float2 full = size.xy, p0 = v.uv * full, p = p0 - box.xy, h = box.zw;
    float r = more.x;
    // Góc "liên tục" kiểu Apple: chuẩn L2.6 thay cho cung tròn
    float2 q = abs(p) - h + r, m = max(q, 0.0001);
    float2 e = pow(m, 2.6);
    float l = pow(e.x + e.y, 1 / 2.6);
    bool corner = min(q.x, q.y) > 0.001;
    float d = (max(q.x, q.y) > 0 ? l : max(q.x, q.y)) - r;
    float2 ps0 = p - float2(0, 5), qs = max(abs(ps0) - h + r, 0);
    float ds = max(length(qs) - r, 0), show = lens.w;
    float shadow = look.z * show * exp(-ds * ds / 49) * saturate(1 - ds / (more.y - 6));
    float cover = saturate(0.5 - d * size.z) * show;
    if (cover <= 0) return float4(0, 0, 0, shadow);

    float2 g = corner ? pow(m / l, 1.6) : (q.x > q.y ? float2(1, 0) : float2(0, 1));
    float2 n = normalize(g) * (p >= 0 ? 1 : -1);
    // Mặt kính cong: y = (1-(1-x)^4)^(1/4)
    float x = saturate(-d / lens.x), k = 1 - x;
    float k3 = k * k * k, y = pow(max(1 - k3 * k, 0.0001), 0.25);
    float slope = min(k3 / max(y * y * y, 0.02), 9);
    float a = atan(slope), b = asin(sin(a) / 1.5);
    float bend = min(tan(a - b) * (lens.y * y + 6) * show, lens.x * 1.6);
    float2 c0 = (p0 - n * bend - p * 0.012 * show) / full, split = n * bend * lens.z / full;

    float3 blur = softT.SampleLevel(smp, at(c0), 0).rgb;
    float3 clear = float3(sharpT.SampleLevel(smp, at(c0 - split), 0).r, sharpT.SampleLevel(smp, at(c0), 0).g, sharpT.SampleLevel(smp, at(c0 + split), 0).b);
    float edge = saturate(1 - x);
    float3 col = lerp(blur, clear, look.w * smoothstep(0, 0.9, edge));
    float lum = dot(col, float3(0.2126, 0.7152, 0.0722));
    col = saturate(lum + (col - lum) * look.y);
    col = lerp(col, tint.rgb, tint.a * (1 - 0.45 * edge * edge));

    // Viền sáng: mạnh ở góc trên trái, dội lại ở góc dưới phải
    float nl = dot(n, float2(-0.6, -0.8)), t1 = (d + 1.0) / 0.85, rim = exp(-t1 * t1);
    float spec = rim * (0.16 + 0.84 * (nl > 0 ? nl * nl : 0.55 * nl * nl));
    float sheen = pow(edge, 5) * (nl > 0 ? nl * nl : 0.4 * nl * nl) * 0.22;
    float2 t = p0 - touch.xy;
    float glow = touch.z * exp(-dot(t, t) / 9000);
    col += look.x * (spec + sheen) + glow * (0.07 + 0.55 * rim);
    float t2 = (d + 0.1) / 0.5;
    col = saturate(col * (1 - 0.16 * exp(-t2 * t2)));
    return float4(col * cover, cover + shadow * (1 - cover));
}

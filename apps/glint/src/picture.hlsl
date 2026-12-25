// Everything that happens to the picture between the phone and the webcam.
cbuffer C : register(b0) {
    float2 canvas; float2 src;
    float2 pan; float zoom; float angle;
    float2 flip; float cover; float outside;      // outside: 0 black, 1 blur, 2 colour
    float4 colour;
    float light; float contrast; float colours; float warmth;
    float tint; float sharp; float edge; float grain;
    float look; float amount; float time; float person; // person: 0 as is, 1 blur, 2 colour, 3 picture
    float4 yuv;                                   // matrix (0 = 601, 1 = 709), full range, person blur, soft
    float4 over;                                  // where the overlay sits: x, y, w, h in the canvas
    float4 extra;                                 // overlay opacity, back picture aspect, has mask, smooth skin
};
Texture2D<float> tY : register(t0);
Texture2D<float2> tC : register(t1);
Texture2D<float4> tBlur : register(t2);
Texture2D<float> tMask : register(t3);
Texture2D<float4> tBack : register(t4);
Texture2D<float4> tOver : register(t5);
SamplerState S : register(s0);

struct V { float4 p : SV_Position; float2 uv : TEXCOORD; };
V vs(uint i : SV_VertexID) {
    V v; v.uv = float2((i << 1) & 2, i & 2); v.p = float4(v.uv * float2(2, -2) + float2(-1, 1), 0, 1); return v;
}
float3 rgb(float y, float2 c) {
    if (yuv.y < 0.5) { y = (y - 16.0 / 255) * (255.0 / 219); c = (c - 128.0 / 255) * (255.0 / 224); } else c -= 128.0 / 255;
    float3 a = float3(y + 1.402 * c.y, y - 0.344136 * c.x - 0.714136 * c.y, y + 1.772 * c.x);
    float3 b = float3(y + 1.5748 * c.y, y - 0.187324 * c.x - 0.468124 * c.y, y + 1.8556 * c.x);
    return saturate(lerp(a, b, yuv.x));
}
float3 pic(float2 uv) { return rgb(tY.SampleLevel(S, uv, 0), tC.SampleLevel(S, uv, 0)); }
float luma(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }
float hash(float2 p) { p = frac(p * float2(123.34, 456.21)); p += dot(p, p + 45.32); return frac(p.x * p.y); }

// the small picture the blurs start from
float4 small(V v) : SV_Target { return float4(pic(v.uv), 1); }
float4 blurDir(float2 uv, float2 d) {
    float4 s = 0; float n = 0;
    [unroll] for (int i = -8; i <= 8; i++) { float w = exp(-i * i / 26.0); s += tBlur.SampleLevel(S, uv + d * i, 0) * w; n += w; }
    return s / n;
}
float4 blurX(V v) : SV_Target { uint w, h; tBlur.GetDimensions(w, h); return blurDir(v.uv, float2(1.0 / w, 0)); }
float4 blurY(V v) : SV_Target { uint w, h; tBlur.GetDimensions(w, h); return blurDir(v.uv, float2(0, 1.0 / h)); }

float2 place(float2 uv, out float s) {
    float2 c = (uv - 0.5) * canvas * flip;
    float a = abs(cos(angle)), b = abs(sin(angle));
    float2 box = float2(src.x * a + src.y * b, src.x * b + src.y * a);
    float2 k = canvas / box;
    s = (cover > 0.5 ? max(k.x, k.y) : min(k.x, k.y)) * zoom;
    float2 r = float2(cos(angle) * c.x + sin(angle) * c.y, -sin(angle) * c.x + cos(angle) * c.y);
    return (r / s + pan * src) / src + 0.5;
}
float3 dress(float3 c, float2 uv, float3 soft) {
    c *= exp2(light * 1.1);
    c *= float3(1 + warmth * 0.22, 1 + tint * -0.10, 1 - warmth * 0.24);
    c.rb *= 1 + tint * 0.06;
    c = lerp(0.46, c, 1 + contrast * (contrast > 0 ? 0.9 : 0.6));
    float g = luma(c);
    c = lerp(g, c, 1 + colours * (colours > 0 ? 1.1 : 1.0));
    c = saturate(c);
    float3 o = c; int k = (int)(look + 0.5);
    g = luma(c);
    if (k == 1) o = g;                                                                              // Mono
    else if (k == 2) { o = smoothstep(0.06, 0.92, g); o *= o * 0.25 + 0.75; }                        // Noir
    else if (k == 3) { o = c * float3(1.06, 1.0, 0.90) + float3(0.03, 0.02, 0.05); o = lerp(luma(o), o, 0.86); o = smoothstep(-0.05, 1.06, o); } // Film
    else if (k == 4) o = c * float3(1.13, 1.02, 0.80) + float3(0.03, 0.01, 0);                       // Gold
    else if (k == 5) o = c * float3(0.88, 1.0, 1.14) + float3(0, 0.005, 0.03);                       // Frost
    else if (k == 6) { o = lerp(g, c, 1.55); o = smoothstep(0.02, 0.98, o); }                        // Vivid
    else if (k == 7) { o = lerp(g, c, 0.72) * 0.84 + 0.12; }                                         // Fade
    else if (k == 8) { o = 1 - (1 - c) * (1 - saturate(soft * soft * 0.85)); }                       // Dream
    else if (k == 9) { float3 a = float3(0.02, 0.09, 0.16), b = float3(1.0, 0.86, 0.68); o = lerp(a, b, g) * 0.55 + c * 0.5; } // Cinema
    else if (k == 10) { o = pow(c, 0.62); o = lerp(luma(o), o, 1.12); }                              // Night
    else if (k == 11) { float t = g; o = saturate(float3(smoothstep(0.35, 0.75, t), smoothstep(0.55, 0.98, t) + 0.22 * smoothstep(0.1, 0.3, t) * (1 - smoothstep(0.3, 0.5, t)), smoothstep(0.0, 0.3, t) * (1 - smoothstep(0.42, 0.62, t)) + smoothstep(0.92, 1.0, t))); } // Heat
    else if (k == 12) { float3 a = float3(0.10, 0.02, 0.30), b = float3(1.0, 0.30, 0.62), d = float3(0.40, 0.98, 1.0); o = g < 0.5 ? lerp(a, b, g * 2) : lerp(b, d, g * 2 - 1); } // Neon
    return lerp(c, saturate(o), amount);
}
float4 main(V v) : SV_Target {
    float2 uv = v.uv;
    int k = (int)(look + 0.5);
    if (k == 13) { float n = lerp(400, 70, amount); uv = (floor(uv * n * canvas / canvas.x) + 0.5) / (n * canvas / canvas.x); }     // Blocks
    if (k == 14) { float w = hash(float2(floor(uv.y * 90), floor(time * 14))); uv.x += (w > 0.965 ? (w - 0.98) * 1.6 : 0.0012 * sin(uv.y * 700 + time * 9)) * amount; } // Tape
    if (k == 15 && uv.x > 0.5) uv.x = 1 - uv.x;                                                      // Twin
    float s; float2 at = place(uv, s);
    float3 c;
    if (k == 14 || k == 16) {                                                                        // colours apart
        float2 d = float2((k == 16 ? 0.006 : 0.0025) * amount, 0);
        c = float3(pic(at + d).r, pic(at).g, pic(at - d).b);
    } else c = pic(at);
    float2 px = 1 / src;
    if (sharp > 0.001 || extra.w > 0.001) {
        float3 n = (pic(at + float2(px.x, 0)) + pic(at - float2(px.x, 0)) + pic(at + float2(0, px.y)) + pic(at - float2(0, px.y))) * 0.25;
        c = saturate(c + (c - n) * sharp * 2.2);
        if (extra.w > 0.001) {
            // evens out small differences and leaves edges alone
            float3 a = 0; float m = 0; float g = luma(c);
            [loop] for (int i = 0; i < 16; i++) {
                float r = 2.0 + (i % 4) * 2.2, t = i * 2.399963;
                float3 q = pic(at + float2(cos(t), sin(t)) * r * px * src.y / 1080);
                float w = exp(-pow((luma(q) - g) * 16, 2)); a += q * w; m += w;
            }
            c = lerp(c, a / max(m, 0.001), extra.w * 0.85);
        }
    }
    float3 soft = tBlur.SampleLevel(S, at, 0).rgb;
    c = dress(c, uv, soft);
    if (person > 0.5 && extra.z > 0.5) {
        float m = smoothstep(person > 1.5 ? 0.42 : 0.30, person > 1.5 ? 0.80 : 0.70, tMask.SampleLevel(S, at, 0));
        float3 b;
        if (person < 1.5) b = dress(lerp(pic(at), soft, yuv.z), uv, soft);
        else if (person < 2.5) b = colour.rgb;
        else {
            float2 q = v.uv - 0.5; float have = canvas.x / canvas.y, is = extra.y;
            q *= have > is ? float2(1, is / have) : float2(have / is, 1);
            b = tBack.SampleLevel(S, q + 0.5, 0).rgb;
        }
        c = lerp(b, c, m);
    }
    // where the picture ends
    float2 e = (0.5 - abs(at - 0.5)) * src * s;
    float in_ = saturate(min(e.x, e.y) + 0.5);
    if (in_ < 1) {
        float3 o = 0;
        if (outside > 1.5) o = colour.rgb;
        else if (outside > 0.5) {
            float a = abs(cos(angle)), b = abs(sin(angle));
            float2 box = float2(src.x * a + src.y * b, src.x * b + src.y * a);
            float z = max(canvas.x / box.x, canvas.y / box.y) * 1.08;
            float2 q = (uv - 0.5) * canvas * flip / z;
            q = float2(cos(angle) * q.x + sin(angle) * q.y, -sin(angle) * q.x + cos(angle) * q.y);
            o = dress(tBlur.SampleLevel(S, q / src + 0.5, 0).rgb, uv, soft) * 0.62;
        }
        c = lerp(o, c, in_);
    }
    if (k == 14) c *= 1 - 0.12 * amount * (0.5 + 0.5 * sin(v.uv.y * canvas.y * 1.6));
    if (edge > 0.001) { float2 q = (v.uv - 0.5) * float2(1.0, 0.92); c *= 1 - edge * smoothstep(0.10, 0.55, dot(q, q) * 1.35); }
    if (grain > 0.001) c += (hash(v.uv * canvas * 0.71 + frac(time) * 91.7) - 0.5) * grain * 0.22;
    if (extra.x > 0.001) {
        float2 q = (v.uv - over.xy) / over.zw;
        if (all(q > 0) && all(q < 1)) { float4 t = tOver.SampleLevel(S, q, 0); c = lerp(c, t.rgb, t.a * extra.x); }
    }
    return float4(saturate(c), 1);
}
// and out again: HD colours, 16 to 235
float outY(V v) : SV_Target { return 16.0 / 255 + luma(tBlur.SampleLevel(S, v.uv, 0).rgb) * 219 / 255; }
float2 outC(V v) : SV_Target {
    float3 c = tBlur.SampleLevel(S, v.uv, 0).rgb; float y = luma(c);
    return 128.0 / 255 + float2((c.b - y) / 1.8556, (c.r - y) / 1.5748) * 224 / 255;
}
float4 copy(V v) : SV_Target { return float4(tBlur.SampleLevel(S, v.uv, 0).rgb, 1); }
float grey(V v) : SV_Target { return luma(tBlur.SampleLevel(S, v.uv, 0).rgb); }

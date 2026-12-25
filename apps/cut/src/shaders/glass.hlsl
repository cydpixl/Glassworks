// Liquid glass, the same material as in Stow and Reel (their glass.frag), for Direct3D.
// Every control is a signed-distance shape; neighbours merge with a smooth minimum, like drops of water.
cbuffer C : register(b0) {
    float4 u_clip;
    float2 u_res; float u_n; float u_k;
    float u_bevel, u_thick, u_blur, u_calm;
    float u_alpha, u_time, u_ppp, u_ink;
    float u_shadow, u_wet; float2 u_mouse;
    float4 u_tint;
    float4 u_s[24];   // cx, cy, half w, half h  (px)
    float4 u_p[24];   // radius, lift, tint, -
};
Texture2D u_bg : register(t0);
SamplerState smp : register(s0);

float rr(float2 p, float2 b, float r){ float2 q = abs(p) - b + r; return min(max(q.x,q.y),0.0) + length(max(q,0.0)) - r; }
float sminf(float a, float b, float k){ float h = max(k-abs(a-b),0.0)/k; return min(a,b) - h*h*h*k/6.0; }
float field(float2 p){
    float d = 1e5;
    int n = (int)u_n;
    [loop] for(int i=0;i<n;i++) d = sminf(d, rr(p-u_s[i].xy, u_s[i].zw, u_p[i].x), u_k);
    return d;
}
float3 bg(float2 p, float lod){ return u_bg.SampleLevel(smp, clamp(p/u_res, 0.002, 0.998), min(lod, 6.5)).rgb; }
float box(float x, float a, float b, float s){ return smoothstep(a-s,a+s,x)*(1.0-smoothstep(b-s,b+s,x)); }
float studio(float3 r){
    float q = r.x*0.62 + r.y*0.78;
    float v = 1.25*box(q, -0.98, -0.80, 0.035) + 0.55*box(q, -0.62, -0.52, 0.03)
            + 0.90*box(q,  0.74,  0.90, 0.04)  + 0.30*box(q,  0.42,  0.50, 0.03);
    v -= 0.55*box(q, -0.78, -0.66, 0.025) + 0.60*box(q, 0.56, 0.72, 0.03);
    return v;
}
float3 film(float x){ return 0.5 + 0.5*cos(6.28318*(x + float3(0.0,0.34,0.67))); }

float4 main(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy;
    float px = u_ppp;
    float d = field(p);
    float ds = field(p - float2(0.0, 9.0*px));
    float sh = u_shadow*(0.13*exp(-max(ds,0.0)/(8.0*px)) + 0.11*exp(-max(ds,0.0)/(26.0*px)));
    float a = clamp(0.5 - d, 0.0, 1.0);
    if(a <= 0.0){ if(sh < 0.004) discard; return float4(0.03,0.01,0.06,1.0)*sh*u_alpha; }

    float2 e = float2(1.0, 0.0);
    float2 g = float2(field(p+e.xy)-field(p-e.xy), field(p+e.yx)-field(p-e.yx));
    float gl = length(g); g = gl > 1e-4 ? g/max(gl,1e-4) : float2(0.0,0.0);
    float slopeK = clamp(gl*0.5, 0.0, 1.0);

    float lift = 0.0, tint = 0.0, wsum = 1e-4, minhalf = 1e5;
    int n = (int)u_n;
    [loop] for(int i=0;i<n;i++){
        float di = rr(p-u_s[i].xy, u_s[i].zw, u_p[i].x);
        float w = exp(-2.0*max(di,0.0)/(5.0*px));
        lift += w*u_p[i].y; tint += w*u_p[i].z; wsum += w;
        if(di < 1.0) minhalf = min(minhalf, max(min(u_s[i].z,u_s[i].w), 1.0));
    }
    lift /= wsum; tint /= wsum;
    float bev = minhalf < 1e4 ? min(u_bevel, minhalf*0.98) : u_bevel;

    float t = clamp(-d/bev, 0.0, 1.0);
    float m = 1.0 - t;
    float z = pow(max(1.0 - m*m*m*m, 1e-4), 0.25);
    float slope = min((m*m*m)/max(z*z*z, 0.02), 7.0)*slopeK;
    float3 N = normalize(float3(g*slope, 1.0));

    float thick = (u_thick + z*bev*0.55)*(1.0 + 0.35*lift);
    float edge = 1.0 - t;
    float3 acc = 0.0, ws = 0.0;
    [loop] for(int j=0;j<8;j++){
        float l = float(j)/7.0;
        float3 r = refract(float3(0.0,0.0,-1.0), N, 1.0/lerp(1.42, 1.60, l));
        float2 off = r.xy/max(-r.z,0.25)*thick;
        float3 w = max(float3(1.0-abs(l-0.12)*2.4, 1.0-abs(l-0.5)*2.6, 1.0-abs(l-0.88)*2.4), 0.0);
        float ang = float(j)*2.39996;
        float2 jt = float2(cos(ang),sin(ang))*sqrt((float(j)+0.5)/8.0)*exp2(u_blur)*0.9*step(0.01,u_blur);
        acc += w*bg(p + off + jt, max(u_blur - 0.6, 0.0) + edge*0.6);
        ws += w;
    }
    float3 col = acc/ws;
    float3 soft = (bg(p, u_blur+4.0) + bg(p+float2(14.0,9.0)*px, u_blur+4.5) + bg(p-float2(14.0,9.0)*px, u_blur+4.5))/3.0;
    col = lerp(col, soft, u_calm*smoothstep(0.35, 1.0, t));
    col = lerp(col, u_tint.rgb, u_tint.a*(0.35+0.65*t));
    col = lerp(col, u_ink.xxx, (0.07 + 0.20*u_calm)*smoothstep(0.1, 0.7, t));
    col = lerp(col, (1.0-u_ink).xxx, tint);
    float lum = dot(col, float3(0.299,0.587,0.114));
    col = lerp(lum.xxx, col, 1.12);

    float3 R = reflect(float3(0.0,0.0,-1.0), N);
    float F = 0.05 + 0.95*pow(max(1.0 - N.z,0.0), 3.0);
    float2 L = normalize(float2(-0.62,-0.78));
    float2 tm = (p-u_mouse)/px;
    float near = exp(-min(dot(tm,tm)/(150.0*150.0),80.0));
    float3 S = float3(studio(R), studio(normalize(R+float3(0.035,0.02,0.0))), studio(normalize(R+float3(0.07,0.04,0.0))));
    col += max(S,0.0)*(0.10+0.75*F)*(0.85+0.5*near)*u_wet;
    col *= 1.0 + min(S,0.0)*F*0.95*u_wet;
    float bx = (t-0.22)/0.13;
    col += (film(t*2.2 + dot(g,L)*0.55 + u_time*0.015)-0.35)*exp(-bx*bx)*0.20*slopeK*u_wet;
    float fr = max(dot(g,-L),0.0);
    float cx = (t-0.34)/0.20;
    col += float3(1.0,0.97,0.94)*fr*fr*0.34*exp(-cx*cx)*u_wet;
    float l0 = (d+1.1*px)/(0.85*px), l1 = (d+3.2*px)/(1.3*px);
    float dir = pow(max(abs(dot(g,L)),1e-4),1.6);
    col *= 1.0 - exp(-min(l1*l1,80.0))*(0.20 - 0.08*dir)*u_wet;
    col += exp(-min(l0*l0,80.0))*(0.10 + (0.62*dir + 0.55*near)*(0.25+0.75*u_wet));
    col += lift*(0.07 + 0.10*near);

    col = clamp(col, 0.0, 1.0);
    return (float4(col, 1.0)*a + float4(0.03,0.01,0.06,1.0)*sh*(1.0-a))*u_alpha;
}

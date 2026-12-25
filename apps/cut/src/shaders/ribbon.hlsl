// The room Cut lives in. Stow's ribbon.frag, for Direct3D.
#define vec2 float2
#define vec3 float3
#define vec4 float4
#define mix lerp
#define fract frac
#define LOOP [loop]
cbuffer C : register(b0) {
    float4 u_clip;
    float2 u_res; float u_time, u_level;
    float3 u_c0; float u_dark;
    float3 u_c1; float u_show;
    float3 u_c2; float u_kind;
    float3 u_glow; float u_react;
    float3 u_glow2; float u_round;
    float3 u_light; float pad1;
    float2 u_at; float2 u_off;
    float4 u_rip[10];
};
float sq(float x){ return x*x; }
float box(float x, float a, float b, float s){ return smoothstep(a-s,a+s,x)*(1.0-smoothstep(b-s,b+s,x)); }
float3 room(float2 p){
    float3 c = lerp(u_c1, u_c0, smoothstep(-0.7,0.7, p.y + 0.25*p.x));
    return lerp(c, u_c2, 0.55*(1.0-smoothstep(0.0,1.3,length(p-float2(-0.55,-0.35)))));
}
float3 env(float3 d, float k){
    float3 c = room(d.xy*0.9 + float2(0.0,0.1));
    float q = d.x + 0.22*d.y + k;
    float s = clamp(fwidth(q)*1.2, 0.0, 0.35);
    float w = box(q,-0.93,-0.74,0.045+s) + 0.60*box(q,-0.50,-0.41,0.04+s) + 0.85*box(q,0.62,0.80,0.045+s)
            + 0.30*box(q,0.30,0.37,0.04+s) + 0.35*box(q,-0.22,-0.15,0.07+s);
    float b = 0.80*box(q,-0.71,-0.58,0.035+s) + 0.80*box(q,0.84,0.95,0.04+s) + 0.45*box(q,0.44,0.56,0.05+s) + 0.25*box(q,-0.40,-0.32,0.04+s);
    c *= 1.0 - b*lerp(0.62,0.80,u_dark);
    return c + w*lerp(0.72,0.62,u_dark)*u_light;
}
float H(float2 p, float s, float t, out float u){
    float y = p.y*1.35 + s*2.1;
    float c = 0.24*sin(y*1.9 + t*0.30 + s) + 0.10*sin(y*3.7 - t*0.21 + s*3.0);
    float dc = 1.35*(0.456*cos(y*1.9 + t*0.30 + s) + 0.37*cos(y*3.7 - t*0.21 + s*3.0));
    float w = 0.255 + 0.055*sin(y*2.3 + t*0.24 + s*1.7) + 0.02*u_level;
    u = (p.x - c)/w/sqrt(1.0+dc*dc);
    float au = min(abs(u), 1.0);
    float dome = sqrt(max(1.0 - au*au*au*au*au, 0.0));
    float ph = 1.25*sin(y*1.5 - t*0.17 + s*2.0);
    float fold = 0.30*exp(-min(sq((u-0.62-0.16*ph)/0.17),80.0)) + 0.26*exp(-min(sq((u+0.60+0.14*cos(y*1.7+t*0.2))/0.15),80.0));
    return abs(u) >= 1.0 ? 0.0 : (dome*0.62 - fold*(0.8+0.4*sin(y*1.9+1.0)))*w*1.35;
}
float3 film(float x){ return 0.5+0.5*cos(6.28318*(x+float3(0.0,0.33,0.62))); }
float3 through(float3 N, float3 N2, float ior){
    float3 T = refract(float3(0.0,0.0,-1.0), N, 1.0/ior);
    float3 a = refract(T, -N2, ior);
    return dot(a,a) < 0.1 ? reflect(T, N2) : a;
}
float4 ribbon(float2 p, float s, float t){
    float u, q; H(p,s,t,u);
    float e = 2.5/u_res.y;
    float2 g = float2(H(p+float2(e,0),s,t,q)-H(p-float2(e,0),s,t,q), H(p+float2(0,e),s,t,q)-H(p-float2(0,e),s,t,q))/(2.0*e);
    g = clamp(g, -9.0, 9.0);
    float3 N = normalize(float3(-g*1.15,1.0));
    float3 N2 = normalize(float3(g*0.75,1.0));
    float k = 0.10*sin(p.y*2.0+t*0.1);
    float3 thr = float3(env(through(N,-N2,1.445),k).r, env(through(N,-N2,1.47),k).g, env(through(N,-N2,1.50),k).b);
    float3 R = reflect(float3(0.0,0.0,-1.0),N);
    float3 rf = float3(env(R,-0.016).r, env(R,0.0).g, env(R,0.016).b);
    float steep = 1.0-N.z;
    float F = 0.05+0.95*pow(max(steep,1e-5),3.2);
    float3 c = lerp(room(p - N.xy*0.10), thr, smoothstep(0.02,0.42,steep));
    c = lerp(c, rf, clamp(F,0.0,0.85));
    float y = p.y*1.35 + s*2.1;
    float x0 = 0.10*sin(y*2.6 + t*0.25) - 0.12 + 0.3*sin(y*1.1);
    float on = smoothstep(-0.2,0.9,sin(y*2.1+t*0.2+0.6));
    c += float3(1.0,0.95,0.90)*exp(-min(sq((u-x0)/0.055),80.0))*on*0.46*(1.0+u_level) + (film((u-x0)*2.6+0.05)-0.25)*exp(-min(sq((u-x0)/0.15),80.0))*on*0.20;
    c += (film(steep*2.0+u*0.6)-0.5)*0.11*smoothstep(0.15,0.55,steep);
    c += smoothstep(0.93,0.985,abs(u))*(1.0-smoothstep(0.985,1.0,abs(u)))*0.35;
    c = lerp(dot(c,float3(0.299,0.587,0.114)).xxx, c, 0.82);
    float aa = clamp((1.0-abs(u))*0.255*u_res.y*0.5, 0.0, 1.0);
    return float4(clamp(c,0.0,1.0),1.0)*aa;
}
//#backs
float2 rot(float a, float2 v){ float c=cos(a), s=sin(a); return float2(c*v.x+s*v.y, -s*v.x+c*v.y); }
float3 scene(float2 fc){
    float2 p = (fc*2.0-u_res)/u_res.y*0.5;
    float asp = u_res.x/u_res.y, t = u_time;
    float3 c = room(p);
    [branch] if(u_kind > 0.5) return lerp(c, back((int)(u_kind + 0.5), p, c, asp), u_show);
    p += push(p, 0.26, 0.42);
    float2 q = rot(-0.32, p - float2(asp*0.30,0.0));
    float u; H(q+float2(-0.05,0.05),0.0,t,u);
    c *= 1.0 - 0.13*exp(-min(sq(max(abs(u)-0.75,0.0)/0.42),80.0));
    float4 r2 = ribbon(rot(0.5, p - float2(-asp*0.60,-0.10))*1.15, 1.7, t*0.8);
    c = lerp(c, r2.rgb/max(r2.a,1e-3), r2.a*0.38*u_show);
    float4 r1 = ribbon(q,0.0,t);
    return c*(1.0-r1.a*u_show)+r1.rgb*u_show;
}
float4 main(float4 pos : SV_Position) : SV_Target {
    float2 f = float2(pos.x - u_off.x, u_off.y + u_res.y - pos.y);
    float a = 1.0;
    if(u_round > 0.0){ float2 q = abs(f - u_res*0.5) - u_res*0.5 + u_round; a = saturate(0.5 - (min(max(q.x,q.y),0.0) + length(max(q,0.0)) - u_round)); }
    float3 c;
    [branch] if(u_kind < 0.5) c = (scene(f+float2(-0.125,-0.375))+scene(f+float2(0.375,-0.125))+scene(f+float2(0.125,0.375))+scene(f+float2(-0.375,0.125)))*0.25;
    else c = saturate(scene(f));
    float n = frac(sin(dot(f,float2(12.9898,78.233)))*43758.5453);
    float lum = max(c.r, max(c.g, c.b));
    return float4(c + (n-0.5)/255.0*smoothstep(0.0, 0.012, lum), 1.0)*a;
}

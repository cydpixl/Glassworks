#version 330 core
// Liquid glass. Every control is a signed-distance shape; neighbouring shapes are
// merged with a smooth minimum, so they flow into each other like drops of water.
// The surface is a real convex lens: light is bent per wavelength (dispersion).
out vec4 o;
uniform sampler2D u_bg;
uniform vec2 u_res;
uniform int u_n;
uniform vec4 u_s[24];   // cx, cy, half w, half h   (px, y down)
uniform vec4 u_p[24];   // radius, lift, tint, -
uniform float u_k, u_bevel, u_thick, u_blur, u_calm, u_alpha, u_time, u_ppp, u_ink, u_shadow;
uniform float u_wet;    // 1 fully liquid, 0 a plain calm sheet
uniform vec2 u_mouse;
uniform vec4 u_tint;

float rr(vec2 p, vec2 b, float r){ vec2 q = abs(p) - b + r; return min(max(q.x,q.y),0.0) + length(max(q,0.0)) - r; }
float smin(float a, float b, float k){ float h = max(k-abs(a-b),0.0)/k; return min(a,b) - h*h*h*k/6.0; }
float field(vec2 p){
    float d = 1e5;
    for(int i=0;i<u_n;i++) d = smin(d, rr(p-u_s[i].xy, u_s[i].zw, u_p[i].x), u_k);
    return d;
}
vec3 bg(vec2 p, float lod){
    vec2 uv = clamp(vec2(p.x, u_res.y - p.y)/u_res, vec2(0.002), vec2(0.998));
    return textureLod(u_bg, uv, min(lod, 6.5)).rgb; // softer levels would see the whole window
}
float box(float x, float a, float b, float s){ return smoothstep(a-s,a+s,x)*(1.0-smoothstep(b-s,b+s,x)); }
// A photographer's light tent: long softboxes with black flags between them.
float studio(vec3 r){
    float q = r.x*0.62 + r.y*0.78;
    float v = 1.25*box(q, -0.98, -0.80, 0.035) + 0.55*box(q, -0.62, -0.52, 0.03)
            + 0.90*box(q,  0.74,  0.90, 0.04)  + 0.30*box(q,  0.42,  0.50, 0.03);
    v -= 0.55*box(q, -0.78, -0.66, 0.025) + 0.60*box(q, 0.56, 0.72, 0.03);
    return v;
}
vec3 film(float x){ return 0.5 + 0.5*cos(6.28318*(x + vec3(0.0,0.34,0.67))); }

void main(){
    vec2 p = vec2(gl_FragCoord.x, u_res.y - gl_FragCoord.y);
    float px = u_ppp;
    float d = field(p);
    float ds = field(p - vec2(0.0, 9.0*px));
    float sh = u_shadow*(0.13*exp(-max(ds,0.0)/(8.0*px)) + 0.11*exp(-max(ds,0.0)/(26.0*px)));
    float a = clamp(0.5 - d, 0.0, 1.0);
    if(a <= 0.0){ if(sh < 0.004) discard; o = vec4(0.03,0.01,0.06,1.0)*sh*u_alpha; return; }

    vec2 e = vec2(1.0, 0.0);
    vec2 g = vec2(field(p+e.xy)-field(p-e.xy), field(p+e.yx)-field(p-e.yx));
    float gl = length(g); g = gl > 1e-4 ? g/gl : vec2(0.0);
    float slopeK = clamp(gl*0.5, 0.0, 1.0);

    // each shape carries its own glow and tint
    float lift = 0.0, tint = 0.0, wsum = 1e-4, minhalf = 1e5;
    for(int i=0;i<u_n;i++){
        float di = rr(p-u_s[i].xy, u_s[i].zw, u_p[i].x);
        float w = exp(-2.0*max(di,0.0)/(5.0*px));
        lift += w*u_p[i].y; tint += w*u_p[i].z; wsum += w;
        if(di < 1.0) minhalf = min(minhalf, max(min(u_s[i].z,u_s[i].w), 1.0));
    }
    lift /= wsum; tint /= wsum;
    float bev = minhalf < 1e4 ? min(u_bevel, minhalf*0.98) : u_bevel;

    float t = clamp(-d/bev, 0.0, 1.0);
    float m = 1.0 - t;
    // superellipse dome: flat in the middle, diving steeply at the rim
    float z = pow(max(1.0 - m*m*m*m, 1e-4), 0.25);
    float slope = min((m*m*m)/max(z*z*z, 0.02), 7.0)*slopeK;
    vec3 N = normalize(vec3(g*slope, 1.0));

    // refraction, split into 8 wavelengths
    float thick = (u_thick + z*bev*0.55)*(1.0 + 0.35*lift);
    float edge = 1.0 - t;
    vec3 acc = vec3(0.0), ws = vec3(0.0);
    for(int i=0;i<8;i++){
        float l = float(i)/7.0;
        vec3 r = refract(vec3(0.0,0.0,-1.0), N, 1.0/mix(1.42, 1.60, l));
        vec2 off = r.xy/max(-r.z,0.25)*thick;
        vec3 w = max(vec3(1.0-abs(l-0.12)*2.4, 1.0-abs(l-0.5)*2.6, 1.0-abs(l-0.88)*2.4), 0.0);
        float ang = float(i)*2.39996;
        vec2 j = vec2(cos(ang),sin(ang))*sqrt((float(i)+0.5)/8.0)*exp2(u_blur)*0.9*step(0.01,u_blur);
        acc += w*bg(p + off + j, max(u_blur - 0.6, 0.0) + edge*0.6);
        ws += w;
    }
    vec3 col = acc/ws;
    // calm: quiet busy detail behind text without frosting the glass
    vec3 soft = (bg(p, u_blur+4.0) + bg(p+vec2(14.0,9.0)*px, u_blur+4.5) + bg(p-vec2(14.0,9.0)*px, u_blur+4.5))/3.0;
    col = mix(col, soft, u_calm*smoothstep(0.35, 1.0, t));
    col = mix(col, u_tint.rgb, u_tint.a*(0.35+0.65*t));
    // lean a little towards the ink's opposite, so symbols hold on a mixed picture
    col = mix(col, vec3(u_ink), (0.07 + 0.20*u_calm)*smoothstep(0.1, 0.7, t));
    col = mix(col, vec3(1.0-u_ink), tint);
    float lum = dot(col, vec3(0.299,0.587,0.114));
    col = mix(vec3(lum), col, 1.12); // glass gathers colour

    // reflections of the light tent, strongest where the surface turns away
    vec3 R = reflect(vec3(0.0,0.0,-1.0), N);
    float F = 0.05 + 0.95*pow(1.0 - N.z, 3.0);
    vec2 L = normalize(vec2(-0.62,-0.78));
    vec2 tm = (p-u_mouse)/px;
    float near = exp(-dot(tm,tm)/(150.0*150.0));
    vec3 S = vec3(studio(R), studio(normalize(R+vec3(0.035,0.02,0.0))), studio(normalize(R+vec3(0.07,0.04,0.0))));
    col += max(S,0.0)*(0.10+0.75*F)*(0.85+0.5*near)*u_wet;
    col *= 1.0 + min(S,0.0)*F*0.95*u_wet;
    // thin-film colour along the caustic just inside the rim
    float bx = (t-0.22)/0.13;
    col += (film(t*2.2 + dot(g,L)*0.55 + u_time*0.015)-0.35)*exp(-bx*bx)*0.20*slopeK*u_wet;
    // light focused by the lens onto the far side
    float far = max(dot(g,-L),0.0);
    float cx = (t-0.34)/0.20;
    col += vec3(1.0,0.97,0.94)*far*far*0.34*exp(-cx*cx)*u_wet;
    // crisp wet rim: a bright hairline with a dark one just inside it
    float l0 = (d+1.1*px)/(0.85*px), l1 = (d+3.2*px)/(1.3*px);
    float dir = pow(abs(dot(g,L)),1.6);
    col *= 1.0 - exp(-l1*l1)*(0.20 - 0.08*dir)*u_wet;
    col += exp(-l0*l0)*(0.10 + (0.62*dir + 0.55*near)*(0.25+0.75*u_wet));
    // pressed / hovered shapes glow from within
    col += lift*(0.07 + 0.10*near);

    col = clamp(col, 0.0, 1.0);
    o = (vec4(col, 1.0)*a + vec4(0.03,0.01,0.06,1.0)*sh*(1.0-a))*u_alpha;
}

// The backgrounds other than the ribbon. This part is written so that it is both GLSL and HLSL: Stow and Reel read it
// as the first, Cut as the second. So: no matrices, no vec3(x) from one number, no mod().
float hash1(vec2 p){ vec3 q = fract(vec3(p.x, p.y, p.x)*0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y)*q.z); }
float noise1(vec2 p){
    vec2 i = floor(p), f = fract(p);
    f = f*f*(3.0 - 2.0*f);
    return mix(mix(hash1(i), hash1(i + vec2(1.0,0.0)), f.x), mix(hash1(i + vec2(0.0,1.0)), hash1(i + vec2(1.0,1.0)), f.x), f.y);
}
float fbm(vec2 p){ return 0.5*noise1(p) + 0.25*noise1(p*2.03 + 7.1) + 0.125*noise1(p*4.01 + 3.7) + 0.0625*noise1(p*8.1 + 1.3); }
float gauss(float x){ return exp(-min(x*x, 80.0)); }
// the pointer pushes softly at whatever is near it
vec2 push(vec2 p, float r, float k){ vec2 d = p - u_at; return d*exp(-min(dot(d,d)/(r*r), 80.0))*k*u_react; }
// height and slope of the rings left by presses and by the pointer
vec3 rings(vec2 p){
    vec3 s = vec3(0.0, 0.0, 0.0);
    LOOP for(int i = 0; i < 10; i++){
        vec4 a = u_rip[i];
        if(a.w > 0.001){
            vec2 d = p - a.xy; float l = max(length(d), 1e-4);
            float x = (l - a.z*0.34)/0.055;
            float f = gauss(x*0.55)*a.w*exp(-a.z*1.1);
            s.x += cos(x*2.2)*f;
            s.yz += d/l*(-sin(x*2.2))*f;
        }
    }
    return s;
}
vec3 aurora(vec2 p, vec3 c){
    vec2 q = p + push(p, 0.30, 0.5);
    vec3 sum = vec3(0.0, 0.0, 0.0); float cover = 0.0;
    LOOP for(int i = 0; i < 3; i++){
        float k = float(i);
        float x = q.x*(1.1 + 0.25*k) + k*3.1;
        float base = -0.10 + 0.17*k + 0.16*sin(x*1.3 + u_time*0.16 + k) + 0.10*(fbm(vec2(x*1.4, u_time*0.07 + k*9.0)) - 0.5);
        float up = q.y - base;
        float rays = 0.30 + 1.7*pow(noise1(vec2(x*13.0 + u_time*0.22, k*5.0 + u_time*0.05)), 1.5)*noise1(vec2(x*3.1 - u_time*0.10, k + 0.5));
        float tall = 0.13 + 0.22*noise1(vec2(x*2.6, u_time*0.10 + k));
        float a = smoothstep(-0.035, 0.03, up)*exp(-max(up, 0.0)/tall)*rays;
        vec3 h = mix(u_glow, u_glow2, clamp(up/0.42 + 0.22*k, 0.0, 1.0));
        sum += h*a; cover += a;
    }
    float a = 1.0 - exp(-cover*mix(0.75, 0.95, u_dark));
    return mix(c, sum/max(cover, 1e-3), a*mix(0.62, 0.85, u_dark));
}
vec3 silk(vec2 p, vec3 c){
    vec2 q = p*1.05 + push(p, 0.34, 0.55);
    float t = u_time*0.10;
    q += 0.16*vec2(sin(q.y*2.7 + t*1.7), cos(q.x*2.3 - t*1.3));
    q += 0.10*vec2(sin(q.y*4.9 - t*1.1 + 1.0), cos(q.x*4.1 + t*1.9));
    float f = q.x*0.75 + q.y*1.25 + 0.25*sin(q.x*2.1 + t);
    float a = sin(f*9.0 + t*3.0), b = cos(f*9.0 + t*3.0);
    float fold = pow(0.5 + 0.5*a, 3.0);
    float fine = pow(0.5 + 0.5*sin(f*23.0 - t*2.0), 6.0);
    vec3 lit = mix(u_glow, u_glow2, 0.5 + 0.5*sin(f*2.0 + 1.0));
    c *= 1.0 - mix(0.16, 0.55, u_dark)*(0.5 - 0.5*b)*(1.0 - fold);
    c = mix(c, lit, fold*mix(0.42, 0.34, u_dark));
    return c + (0.35 + 0.65*lit)*fine*fold*mix(0.30, 0.28, u_dark);
}
vec3 stars(vec2 p, vec3 c){
    vec3 ink = mix(u_glow*0.45, vec3(1.0, 1.0, 1.0), u_dark);
    float haze = fbm(p*1.6 + vec2(u_time*0.012, 3.0));
    c = mix(c, u_glow, smoothstep(0.42, 0.85, haze)*mix(0.30, 0.20, u_dark));
    LOOP for(int i = 0; i < 4; i++){
        float k = float(i);
        float z = 7.0 + 6.5*k;
        vec2 q = p*z + vec2(u_time*(0.055 - 0.010*k), k*17.3) - u_at*u_react*(1.9 - 0.4*k);
        vec2 cell = floor(q), f = fract(q) - 0.5;
        float h = hash1(cell + k*31.0);
        if(h > 0.62){
            vec2 o = (vec2(hash1(cell + 5.2), hash1(cell + 9.7)) - 0.5)*0.7;
            float l = length(f - o);
            float size = (0.020 + 0.055*pow((h - 0.62)/0.38, 6.0))*(1.0 + 0.12*k);
            float tw = 0.62 + 0.38*sin(u_time*(0.5 + 1.6*hash1(cell + 2.0)) + h*40.0);
            float s = exp(-min(l*l/(size*size), 80.0)) + 0.16*exp(-min(l/(size*3.2), 80.0));
            c = mix(c, mix(ink, u_glow2, 0.45*hash1(cell + 1.0)), clamp(s*tw, 0.0, 1.0)*(0.95 - 0.13*k));
        }
    }
    // now and then one falls
    float n = floor(u_time/9.0), x = fract(u_time/9.0)*9.0;
    if(x < 1.1){
        vec2 a = vec2((hash1(vec2(n, 1.0)) - 0.5)*1.5, 0.15 + 0.35*hash1(vec2(n, 2.0)));
        vec2 d = normalize(vec2(-0.86, -0.36));
        vec2 r = p - a - d*x*0.75;
        float along = dot(r, -d), off = abs(r.x*d.y - r.y*d.x);
        float s = smoothstep(-0.004, 0.0, along)*exp(-max(along, 0.0)/0.10)*gauss(off/0.0022)*sin(x/1.1*3.14159);
        c = mix(c, ink, clamp(s, 0.0, 1.0));
    }
    return c;
}
vec3 water(vec2 p, vec3 c0){
    float t = u_time;
    vec3 r = rings(p);
    vec2 g = r.yz*0.75;
    // the slow swell that is always there
    g += 0.16*vec2(cos(p.x*5.1 + p.y*2.0 + t*0.45) + 0.6*cos(p.x*9.3 - p.y*4.0 - t*0.6), cos(p.y*6.3 - p.x*2.6 - t*0.38) + 0.6*cos(p.y*11.0 + p.x*3.0 + t*0.55));
    g += 0.45*vec2(noise1(p*5.0 + t*0.16) - 0.5, noise1(p*5.0 + 40.0 - t*0.14) - 0.5);
    vec3 N = normalize(vec3(-g, 1.0));
    vec3 c = room(p + N.xy*0.55);
    vec3 L = normalize(vec3(-0.45, 0.62, 0.62));
    float d = max(dot(N, L), 0.0);
    float s = pow(max(dot(reflect(vec3(0.0,0.0,-1.0), N), L), 0.0), 26.0);
    // light gathered on the bottom
    vec2 q = p*6.0 + N.xy*1.2 - 250.0, i = q; float net = 1.0;
    LOOP for(int k = 0; k < 4; k++){
        float a = t*0.32*(1.0 - 3.5/float(k + 1));
        i = q + vec2(cos(a - i.x) + sin(a + i.y), sin(a - i.y) + cos(a + i.x));
        net += 1.0/max(length(vec2(q.x/(sin(i.x + a)/0.006 + 1e-3), q.y/(cos(i.y + a)/0.006 + 1e-3))), 1e-3);
    }
    net = clamp(pow(abs(1.17 - pow(net/4.0, 1.4)), 8.0), 0.0, 1.0);
    c = mix(c, u_glow, clamp((d - 0.42)*1.4, 0.0, 1.0)*mix(0.30, 0.26, u_dark));
    c += mix(u_glow, vec3(1.0,1.0,1.0), 0.4)*(net*mix(0.22, 0.20, u_dark) + s*0.55 + clamp(r.x, 0.0, 1.0)*0.16);
    return c;
}
vec3 lava(vec2 p, vec3 c, float asp){
    float f = 0.0; vec2 g = vec2(0.0, 0.0); float hue = 0.0;
    LOOP for(int i = 0; i < 9; i++){
        float k = float(i), h = hash1(vec2(k, 3.0));
        float r = 0.085 + 0.085*h;
        vec2 o = vec2(asp*0.44*sin(k*2.4 + u_time*(0.05 + 0.04*h)), 0.44*sin(k*1.7 + u_time*(0.10 + 0.07*h) + h*6.0));
        if(i == 8){ o = u_at; r = 0.105*u_react; }
        vec2 d = p - o; float q = max(dot(d,d), 1e-5);
        float a = r*r/q;
        f += a; g += -2.0*d*a/q; hue += a*h;
    }
    hue /= max(f, 1e-4);
    float gl = max(length(g), 1e-4);
    float dist = (f - 1.0)/gl;                       // roughly how far inside
    float aa = smoothstep(-0.002, 0.002, dist);
    float inn = clamp(max(dist/0.055, (f - 1.0)*0.75), 0.0, 1.0);
    vec2 n = -g/gl*(1.0 - inn);
    vec3 body = mix(u_glow, u_glow2, clamp(hue*1.3 - 0.15 + p.y*0.5, 0.0, 1.0));
    float lit = 0.62 + 0.38*dot(n, normalize(vec2(-0.5, 0.8)));
    vec3 b = body*lit*mix(1.0, 0.72, u_dark);
    b += vec3(1.0,1.0,1.0)*(gauss((inn - 0.18)/0.13)*pow(max(dot(n, normalize(vec2(-0.5, 0.8))), 0.0), 2.0)*0.85);
    c = mix(c, body, mix(0.22, 0.10, u_dark)*pow(clamp(f, 0.0, 1.0), 2.0)*(1.0 - aa));
    return mix(c, b, aa*mix(0.62, 0.70, u_dark));
}
vec3 glow(vec2 p, vec3 c, float asp){
    float t = u_time*0.16;
    vec2 a = vec2(asp*0.34*sin(t*0.9), 0.26*cos(t*0.7 + 1.0)), b = vec2(asp*0.38*cos(t*0.6 + 2.0), 0.30*sin(t*0.8));
    vec2 d = vec2(asp*0.30*sin(t*0.5 + 4.0), 0.34*sin(t*0.6 + 2.6));
    vec2 q = p + 0.10*vec2(sin(p.y*4.0 + t), cos(p.x*3.4 - t));
    float k = mix(0.72, 0.50, u_dark);
    c = mix(c, u_glow, k*exp(-dot(q-a,q-a)/0.105));
    c = mix(c, u_glow2, k*exp(-dot(q-b,q-b)/0.125));
    c = mix(c, mix(u_glow, u_c2, 0.5), 0.8*k*exp(-dot(q-d,q-d)/0.10));
    return mix(c, mix(u_glow, vec3(1.0,1.0,1.0), 0.35), 0.42*k*u_react*exp(-dot(p-u_at,p-u_at)/0.035));
}
vec3 dots(vec2 p, vec3 c){
    float n = 26.0;
    vec2 q = p*n, cell = floor(q) + 0.5, w = cell/n;
    vec3 r = rings(w);
    float wave = 0.5 + 0.5*sin(w.x*4.2 + w.y*3.0 + 1.7*sin(w.y*3.6 - u_time*0.23) + u_time*0.42);
    vec2 d = w - u_at;
    float near = u_react*exp(-dot(d,d)/0.022);
    float size = 0.045 + 0.085*wave*wave + 0.24*near + 0.24*clamp(r.x, 0.0, 1.0);
    float l = length(q - cell);
    float e = 1.4*n/u_res.y;
    float a = 1.0 - smoothstep(size - e, size + e, l);
    vec3 h = mix(u_glow, u_glow2, clamp(wave*0.7 + near, 0.0, 1.0));
    h = mix(h, mix(u_glow*0.4, vec3(1.0,1.0,1.0), u_dark), 0.55*near);
    return mix(c, h, a*(0.22 + 0.45*wave + 0.4*near));
}
vec3 back(int kind, vec2 p, vec3 c, float asp){
    if(kind == 1) return aurora(p, c);
    if(kind == 2) return silk(p, c);
    if(kind == 3) return stars(p, c);
    if(kind == 4) return water(p, c);
    if(kind == 5) return lava(p, c, asp);
    if(kind == 6) return glow(p, c, asp);
    if(kind == 7) return dots(p, c);
    return c;
}

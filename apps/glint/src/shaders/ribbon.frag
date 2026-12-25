#version 330 core
// The room behind everything: a slow ribbon of clear glass hanging in coloured light, or one of the others in backs.inc.
out vec4 o;
uniform vec2 u_res;
uniform float u_time, u_level, u_dark, u_show;
uniform vec3 u_c0, u_c1, u_c2;
uniform int u_kind;
uniform vec2 u_off;    // where it starts, for the small ones in Settings
uniform float u_round;
uniform vec2 u_at;      // the pointer, in the room's own units, trailing a little
uniform float u_react;  // how much it matters, 0 to 1
uniform vec4 u_rip[10]; // rings: where, how old, how strong
uniform vec3 u_glow, u_glow2, u_light;
float sq(float x){ return x*x; }
float box(float x, float a, float b, float s){ return smoothstep(a-s,a+s,x)*(1.0-smoothstep(b-s,b+s,x)); }
vec3 room(vec2 p){
    vec3 c = mix(u_c1, u_c0, smoothstep(-0.7,0.7, p.y + 0.25*p.x));
    return mix(c, u_c2, 0.55*smoothstep(1.3,0.0,length(p-vec2(-0.55,-0.35))));
}
vec3 env(vec3 d, float k){
    vec3 c = room(d.xy*0.9 + vec2(0.0,0.1));
    float q = d.x + 0.22*d.y + k;
    // widen every edge to at least the size of a pixel, so thin reflections stay smooth
    float s = clamp(fwidth(q)*1.2, 0.0, 0.35);
    float w = box(q,-0.93,-0.74,0.045+s) + 0.60*box(q,-0.50,-0.41,0.04+s) + 0.85*box(q,0.62,0.80,0.045+s)
            + 0.30*box(q,0.30,0.37,0.04+s) + 0.35*box(q,-0.22,-0.15,0.07+s);
    float b = 0.80*box(q,-0.71,-0.58,0.035+s) + 0.80*box(q,0.84,0.95,0.04+s) + 0.45*box(q,0.44,0.56,0.05+s) + 0.25*box(q,-0.40,-0.32,0.04+s);
    c *= 1.0 - b*mix(0.62,0.80,u_dark);
    return c + w*mix(0.72,0.62,u_dark)*u_light;
}
// height of the glass over the picture plane; u is the position across the ribbon
float H(vec2 p, float s, float t, out float u){
    float y = p.y*1.35 + s*2.1;
    float c = 0.24*sin(y*1.9 + t*0.30 + s) + 0.10*sin(y*3.7 - t*0.21 + s*3.0);
    float dc = 1.35*(0.456*cos(y*1.9 + t*0.30 + s) + 0.37*cos(y*3.7 - t*0.21 + s*3.0));
    float w = 0.255 + 0.055*sin(y*2.3 + t*0.24 + s*1.7) + 0.02*u_level;
    u = (p.x - c)/w/sqrt(1.0+dc*dc);
    float au = abs(u);
    if(au >= 1.0) return 0.0;
    float dome = sqrt(1.0 - pow(au,5.0));
    float ph = 1.25*sin(y*1.5 - t*0.17 + s*2.0);
    float fold = 0.30*exp(-sq((u-0.62-0.16*ph)/0.17)) + 0.26*exp(-sq((u+0.60+0.14*cos(y*1.7+t*0.2))/0.15));
    return (dome*0.62 - fold*(0.8+0.4*sin(y*1.9+1.0)))*w*1.35;
}
vec3 film(float x){ return 0.5+0.5*cos(6.28318*(x+vec3(0.0,0.33,0.62))); }
vec3 through(vec3 N, vec3 N2, float ior){
    vec3 T = refract(vec3(0.0,0.0,-1.0), N, 1.0/ior);
    vec3 a = refract(T, -N2, ior);
    return dot(a,a) < 0.1 ? reflect(T, N2) : a;
}
vec4 ribbon(vec2 p, float s, float t){
    float u, q; H(p,s,t,u);
    if(abs(u) >= 1.0) return vec4(0.0);
    float e = 2.5/u_res.y;
    vec2 g = vec2(H(p+vec2(e,0),s,t,q)-H(p-vec2(e,0),s,t,q), H(p+vec2(0,e),s,t,q)-H(p-vec2(0,e),s,t,q))/(2.0*e);
    g = clamp(g, vec2(-9.0), vec2(9.0));
    vec3 N = normalize(vec3(-g*1.15,1.0));
    vec3 N2 = normalize(vec3(g*0.75,1.0));
    float k = 0.10*sin(p.y*2.0+t*0.1);
    vec3 thr = vec3(env(through(N,-N2,1.445),k).r, env(through(N,-N2,1.47),k).g, env(through(N,-N2,1.50),k).b);
    vec3 R = reflect(vec3(0.0,0.0,-1.0),N);
    vec3 ref = vec3(env(R,-0.016).r, env(R,0.0).g, env(R,0.016).b);
    float steep = 1.0-N.z;
    float F = 0.05+0.95*pow(steep,3.2);
    vec3 c = mix(room(p - N.xy*0.10), thr, smoothstep(0.02,0.42,steep));
    c = mix(c, ref, clamp(F,0.0,0.85));
    // the warm-to-cool caustic that runs down the body of the ribbon
    float y = p.y*1.35 + s*2.1;
    float x0 = 0.10*sin(y*2.6 + t*0.25) - 0.12 + 0.3*sin(y*1.1);
    float on = smoothstep(-0.2,0.9,sin(y*2.1+t*0.2+0.6));
    c += vec3(1.0,0.95,0.90)*exp(-sq((u-x0)/0.055))*on*0.46*(1.0+u_level) + (film((u-x0)*2.6+0.05)-0.25)*exp(-sq((u-x0)/0.15))*on*0.20;
    c += (film(steep*2.0+u*0.6)-0.5)*0.11*smoothstep(0.15,0.55,steep);
    c += smoothstep(0.93,0.985,abs(u))*(1.0-smoothstep(0.985,1.0,abs(u)))*0.35;
    c = mix(vec3(dot(c,vec3(0.299,0.587,0.114))), c, 0.82);
    float aa = clamp((1.0-abs(u))*0.255*u_res.y*0.5, 0.0, 1.0);
    return vec4(clamp(c,0.0,1.0),1.0)*aa;
}
#define LOOP
//#backs
mat2 rot(float a){ float c=cos(a), s=sin(a); return mat2(c,-s,s,c); }
vec3 scene(vec2 fc){
    vec2 p = (fc*2.0-u_res)/u_res.y*0.5;
    float asp = u_res.x/u_res.y, t = u_time;
    vec3 c = room(p);
    if(u_kind != 0) return mix(c, back(u_kind, p, c, asp), u_show);
    p += push(p, 0.26, 0.42);
    vec2 q = rot(-0.32)*(p - vec2(asp*0.30,0.0));
    float u; H(q+vec2(-0.05,0.05),0.0,t,u);
    c *= 1.0 - 0.13*exp(-sq(max(abs(u)-0.75,0.0)/0.42)); // contact shadow
    vec4 r2 = ribbon(rot(0.5)*(p - vec2(-asp*0.60,-0.10))*1.15, 1.7, t*0.8);
    c = mix(c, r2.rgb/max(r2.a,1e-3), r2.a*0.38*u_show);
    vec4 r1 = ribbon(q,0.0,t);
    return c*(1.0-r1.a*u_show)+r1.rgb*u_show;
}
void main(){
    vec2 f = gl_FragCoord.xy - u_off;
    float a = 1.0;
    if(u_round > 0.0){ vec2 q = abs(f - u_res*0.5) - u_res*0.5 + u_round; a = clamp(0.5 - (min(max(q.x,q.y),0.0) + length(max(q,vec2(0.0))) - u_round), 0.0, 1.0); }
    vec3 c;
    // four rotated samples: refraction edges are hard, and this is what keeps them wet, not jagged. The others are soft
    if(u_kind == 0) c = (scene(f+vec2(-0.125,-0.375))+scene(f+vec2(0.375,-0.125))+scene(f+vec2(0.125,0.375))+scene(f+vec2(-0.375,0.125)))*0.25;
    else c = clamp(scene(f), 0.0, 1.0);
    float n = fract(sin(dot(f,vec2(12.9898,78.233)))*43758.5453);
    // black stays black: a screen that turns its pixels off should be able to
    float lum = max(c.r, max(c.g, c.b));
    o = vec4(c + (n-0.5)/255.0*smoothstep(0.0, 0.012, lum), 1.0)*a;
}

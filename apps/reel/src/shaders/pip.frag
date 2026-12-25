#version 330 core
// The playing picture, small, with round corners, for the pill in the library.
out vec4 o;
uniform sampler2D u_tex;
uniform vec2 u_res;
uniform vec4 u_rect;   // px, y down
uniform float u_radius, u_alpha, u_ratio;  // u_ratio: picture aspect
void main(){
    vec2 p = vec2(gl_FragCoord.x, u_res.y - gl_FragCoord.y);
    vec2 sz = u_rect.zw - u_rect.xy, c = (u_rect.xy + u_rect.zw)*0.5;
    vec2 q = abs(p-c) - sz*0.5 + u_radius;
    float d = min(max(q.x,q.y),0.0) + length(max(q,0.0)) - u_radius;
    float a = clamp(0.5 - d, 0.0, 1.0);
    if(a <= 0.0) discard;
    vec2 uv = (p - c)/sz;
    float r = sz.x/sz.y;
    if(u_ratio > r) uv.x *= r/u_ratio; else uv.y *= u_ratio/r;
    o = vec4(texture(u_tex, vec2(0.5+uv.x, 0.5-uv.y)).rgb, 1.0)*a*u_alpha;
}

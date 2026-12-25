#version 330 core
// Puts the picture on screen; the empty bars are filled with the picture's own light.
out vec4 o;
uniform sampler2D u_tex;
uniform vec2 u_res;
uniform vec4 u_rect;    // picture area in px, y down: x0,y0,x1,y1
uniform float u_ambient, u_alpha;
void main(){
    vec2 p = vec2(gl_FragCoord.x, u_res.y - gl_FragCoord.y);
    vec3 c = textureLod(u_tex, gl_FragCoord.xy/u_res, 0.0).rgb;
    vec2 dd = max(max(u_rect.xy-p, p-u_rect.zw), 0.0);
    float dist = max(dd.x,dd.y);
    if(u_ambient > 0.0 && dist > 0.0){
        vec2 q = clamp(p, u_rect.xy + 0.06*(u_rect.zw-u_rect.xy), u_rect.zw - 0.06*(u_rect.zw-u_rect.xy));
        vec3 s = vec3(0.0);
        for(int i=0;i<12;i++){
            float an = float(i)*2.39996, r = sqrt((float(i)+0.5)/12.0)*(60.0+dist*0.35);
            vec2 z = clamp(q + vec2(cos(an),sin(an))*r, u_rect.xy+8.0, u_rect.zw-8.0);
            s += textureLod(u_tex, vec2(z.x, u_res.y-z.y)/u_res, 5.5).rgb;
        }
        c = max(c, s/12.0*u_ambient*0.62*exp(-dist/(0.45*u_res.y)));
    }
    o = vec4(c,1.0)*u_alpha;
}

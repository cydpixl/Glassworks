#version 330 core
out vec4 o;
uniform sampler2D u_tex;
uniform vec2 u_res;
void main(){ o = vec4(textureLod(u_tex, gl_FragCoord.xy/u_res, 0.0).rgb, 1.0); }

#version 330 core
uniform vec4 u_clip; // x0,y0,x1,y1 in NDC
void main(){
    vec2 p = vec2((gl_VertexID & 1) == 0 ? u_clip.x : u_clip.z, (gl_VertexID & 2) == 0 ? u_clip.y : u_clip.w);
    gl_Position = vec4(p, 0.0, 1.0);
}

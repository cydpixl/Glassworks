cbuffer C : register(b0) { float4 u_clip; }; // x0,y0,x1,y1, -1 to 1
float4 main(uint id : SV_VertexID) : SV_Position {
    return float4((id & 1) == 0 ? u_clip.x : u_clip.z, (id & 2) == 0 ? u_clip.y : u_clip.w, 0.0, 1.0);
}

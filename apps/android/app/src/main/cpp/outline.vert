#version 450

layout(push_constant) uniform Segment {
    vec4 a;
    vec4 b;
    vec4 color;
    vec2 viewport;
    vec2 rotation;
} segment;
layout(location = 0) out vec4 color;

void main() {
    vec2 delta = (segment.b.xy / segment.b.w - segment.a.xy / segment.a.w) * segment.viewport;
    vec2 normal = normalize(vec2(-delta.y, delta.x));
    vec4 p = gl_VertexIndex < 2 ? segment.a : segment.b;
    // A three-dp reference rim remains visible outside the Canvas hairline.
    p.xy += normal * (gl_VertexIndex % 2 == 0 ? -3.0 : 3.0) * p.w / segment.viewport;
    float c = segment.rotation.x, s = segment.rotation.y;
    gl_Position = vec4(c * p.x + s * p.y, s * p.x - c * p.y, p.w * 0.5, p.w);
    color = segment.color;
}

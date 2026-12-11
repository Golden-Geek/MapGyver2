uniform int block_size;

void main() {
    vec2 size = iResolution.xy;
    vec2 extent = vec2(float(block_size));
    vec2 origin = floor(gl_FragCoord.xy / extent) * extent;
    vec2 center = origin + 0.5 * min(extent, size - origin);
    fragColor = texture(iChannel0, center / size);
}

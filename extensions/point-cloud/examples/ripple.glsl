// Paste into the GLSL editor and click Apply GLSL behavior.
// Map a live value to Live Input to change the height and brightness.
float wave = sin(length(rest) * frequency - time * 2.0);
float ring = pow(max(0.0, wave), 6.0);
p.y += ring * (amount + react * 0.1);
radius *= 1.0 + ring * (0.8 + react);
color.rgb = mix(color.rgb * 0.35, vec3(0.15, 0.9, 1.0), ring);

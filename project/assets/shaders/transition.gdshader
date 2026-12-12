shader_type canvas_item;

// Metal / GLES3 (gl_compatibility) 兼容舞台转场着色器
// mode = 0: 平滑淡出旧帧 (Crossfade)
// mode = 1: 横向百叶窗/推进擦除 (Horizontal Wipe)
// mode = 2: 径向扩散擦除 (Radial Wipe)
// mode = 3: 竖向百叶窗擦除 (Vertical Blinds)

uniform int mode = 0;
uniform float progress : hint_range(0.0, 1.0) = 1.0;
uniform float softness : hint_range(0.01, 0.5) = 0.14;

void fragment() {
	vec4 old_col = texture(TEXTURE, UV);
	float p = clamp(progress, 0.0, 1.0);
	float alpha_factor = 1.0 - p;

	if (mode == 1) {
		float edge = p * (1.0 + softness) - softness;
		alpha_factor = smoothstep(edge, edge + softness, UV.x);
	} else if (mode == 2) {
		float dist = distance(UV, vec2(0.5, 0.5)) * 1.42;
		float edge = p * (1.0 + softness) - softness;
		alpha_factor = smoothstep(edge, edge + softness, dist);
	} else if (mode == 3) {
		float band = fract(UV.y * 12.0);
		float edge = p * (1.0 + softness) - softness;
		alpha_factor = smoothstep(edge, edge + softness, band);
	}

	COLOR = vec4(old_col.rgb, old_col.a * alpha_factor);
}

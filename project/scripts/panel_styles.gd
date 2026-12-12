class_name CelciaThemeFactory
extends RefCounted

## 统一中文字体与融合 data07.odn 皇家圣蓝金边视觉风格的主题工厂。
## 保障 Windows / iOS 15 / iOS 16 真机零中文方块，且所有触控热区 >= 44pt。

const EMBEDDED_FONT_PATH := "res://assets/fonts/NotoSansSC-Regular.otf"


static func build_global_theme() -> Theme:
	var theme := Theme.new()
	var font := load_chinese_font()
	if font != null:
		theme.default_font = font
	theme.default_font_size = 22
	return theme


static func load_chinese_font() -> Font:
	var fallback := SystemFont.new()
	fallback.font_names = PackedStringArray([
		"PingFang SC",
		"Hiragino Sans GB",
		"Microsoft YaHei UI",
		"Microsoft YaHei",
		"Noto Sans CJK SC",
		"Heiti SC",
		"SimHei",
	])
	if ResourceLoader.exists(EMBEDDED_FONT_PATH):
		var ff := load(EMBEDDED_FONT_PATH) as FontFile
		if ff != null:
			ff.fallbacks = [fallback]
			return ff
	return fallback


static func make_panel_box(bg: Color = Color8(12, 22, 66, 238), border: Color = Color8(218, 188, 114, 225), radius: int = 12) -> StyleBoxFlat:
	var sb := StyleBoxFlat.new()
	sb.bg_color = bg
	sb.border_color = border
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(radius)
	sb.set_content_margin_all(14)
	return sb


static func make_button_box(bg: Color, border: Color, radius: int = 10) -> StyleBoxFlat:
	var sb := StyleBoxFlat.new()
	sb.bg_color = bg
	sb.border_color = border
	sb.set_border_width_all(2)
	sb.set_corner_radius_all(radius)
	sb.set_content_margin_all(10)
	return sb


static func style_action_button(btn: Button, min_size: Vector2 = Vector2(140.0, 62.0), font_size: int = 22, accent: bool = false) -> void:
	btn.custom_minimum_size = min_size
	btn.mouse_filter = Control.MOUSE_FILTER_STOP
	btn.add_theme_font_size_override("font_size", font_size)
	btn.add_theme_color_override("font_color", Color(1.0, 0.98, 0.92, 1.0))
	var normal_bg := Color8(36, 58, 134, 236) if accent else Color8(20, 34, 88, 228)
	var hover_bg := Color8(52, 82, 168, 244) if accent else Color8(34, 54, 126, 238)
	var pressed_bg := Color8(24, 42, 102, 250)
	var border_col := Color8(236, 206, 128, 235) if accent else Color8(146, 174, 226, 200)
	btn.add_theme_stylebox_override("normal", make_button_box(normal_bg, border_col))
	btn.add_theme_stylebox_override("hover", make_button_box(hover_bg, Color8(248, 222, 146, 255)))
	btn.add_theme_stylebox_override("pressed", make_button_box(pressed_bg, Color8(255, 234, 168, 255)))
	btn.add_theme_stylebox_override("disabled", make_button_box(Color8(26, 30, 44, 180), Color8(84, 92, 118, 140)))

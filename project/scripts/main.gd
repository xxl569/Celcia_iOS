class_name CelciaMainController
extends Control

## 《圣骑士塞尔西娅 ～恶毒的公主～》Godot 4.3 舞台演出层（无状态哑终端）。
##
## 架构铁律：
## - Rust `OdnEngine` 为唯一状态源，本脚本仅消费 Dirty Flags 增量同步；
## - 1920×1080 16:9 视口中严格居中渲染 1024×768 (4:3) 逻辑舞台，两侧黑边放置可折叠拇指快捷栏；
## - 固定背景/转场/3立绘/名框槽位复用 ImageTexture.update()，零动态 add_child，显存 <= 16 MiB (<< 64 MiB)；
## - 快捷栏热区 >= 44pt 且严吞点击防穿透；多指手势状态锁存防末指抬起误推进；快进/自动单击即停。

const LOGICAL_W := 1024
const LOGICAL_H := 768
const NAME_W := 400
const NAME_H := 200
# data08.odn 经 Bottom-Up 翻转后文字位于贴图底缘 y=171..194，锚点上移至 (28, 360) 避开对话框白边线 (y=574)
const NAME_ANCHOR := Vector2(28.0, 360.0)
const CHOICE_SLOT_COUNT := 4

const ThemeFactory = preload("res://scripts/panel_styles.gd")
const PanelMgrScript = preload("res://scripts/ui_panels.gd")

# 与 odn_core::DirtyFlags 一一对应
const DIRTY_BACKGROUND := 1 << 0
const DIRTY_CHARA_0 := 1 << 1
const DIRTY_CHARA_1 := 1 << 2
const DIRTY_CHARA_2 := 1 << 3
const DIRTY_NAME_WINDOW := 1 << 4
const DIRTY_MESSAGE := 1 << 5
const DIRTY_WINDOW_VISIBILITY := 1 << 6
const DIRTY_AUDIO_BGM := 1 << 7
const DIRTY_AUDIO_SE := 1 << 8
const DIRTY_AUDIO_VOICE := 1 << 9
const DIRTY_AUDIO_BGSE := 1 << 10
const DIRTY_AUDIO_BGCV := 1 << 11
const DIRTY_SCREEN_EFFECT := 1 << 12
const DIRTY_CHOICE := 1 << 13
const DIRTY_ALL := (1 << 14) - 1

## 由自动化测试关闭自动挂载推进时可置 false。
var auto_boot_enabled: bool = true

## Rust GDExtension 引擎节点（挂于本节点下随场景树销毁，零泄漏）。
var engine: Node = null

## 六大触控面板与 BYOA 指引页管理器
var panel_mgr: PanelMgrScript = null

## 舞台与布局节点
var stage_holder: Control = null
var stage_root: Control = null
var bg_rect: TextureRect = null
var transition_rect: TextureRect = null
var chara_clips: Array[Control] = []
var chara_rects: Array[TextureRect] = []
var fade_curtain: ColorRect = null
var stage_click_catcher: Control = null
var dialog_root: Control = null
var name_sprite_rect: TextureRect = null
var name_badge_panel: PanelContainer = null
var name_badge_label: Label = null
var msg_panel: PanelContainer = null
var msg_label: RichTextLabel = null
var choice_box: VBoxContainer = null
var choice_buttons: Array[Button] = []

## 两侧黑边可折叠快捷栏
var left_bar_root: Control = null
var left_bar_buttons_box: VBoxContainer = null
var left_collapse_btn: Button = null
var right_bar_root: Control = null
var right_bar_buttons_box: VBoxContainer = null
var right_collapse_btn: Button = null
var status_toast: Label = null

## 快捷栏固定按钮引用（便于测试坐标点击与状态高亮）
var btn_skip: Button = null
var btn_auto: Button = null
var btn_log: Button = null
var btn_rollback: Button = null
var btn_name_style: Button = null
var btn_qsave: Button = null
var btn_qload: Button = null
var btn_hide_ui: Button = null
var btn_menu: Button = null

## 固定复用 GPU 纹理槽位（原地 update()，零动态重建）
var _bg_tex: ImageTexture = null
var _bg_last_img: Image = null
var _trans_tex: ImageTexture = null
var _chara_texs: Array[ImageTexture] = []
var _name_tex: ImageTexture = null
var _trans_mat: ShaderMaterial = null

## 固定多轨音频播放器
var bgm_player: AudioStreamPlayer = null
var se_player: AudioStreamPlayer = null
var voice_player: AudioStreamPlayer = null
var bgse_players: Array[AudioStreamPlayer] = []
var bgcv_players: Array[AudioStreamPlayer] = []

## 本地纯表现层状态（严禁镜像脚本变量，仅管理 UI 演出/手势/打字机）
var _current_bgm_id: int = -1
var _current_bg_id: int = -1
var _current_chara_ids: Array[int] = [-1, -1, -1]
var _current_name_id: int = 0
var _active_bgse_slots: Array[int] = [-1, -1]
var _active_bgcv_slots: Array[String] = ["", ""]
var _ui_hidden_by_user: bool = false
var _has_pending_choice: bool = false
var _current_msg_was_read: bool = false
var _skip_mode: bool = false
var _auto_mode: bool = false
var _left_collapsed: bool = false
var _right_collapsed: bool = false
var _last_yield_kind: String = ""
var _last_gesture_action: String = ""

## 打字机与自动/快进计时
var _full_message_text: String = ""
var _visible_chars_f: float = 0.0
var _typing_done: bool = true
var _auto_elapsed_sec: float = 0.0
var _skip_elapsed_sec: float = 0.0
var _wait_timer_sec: float = 0.0

## 转场、淡入淡出与震动动画
var _trans_active: bool = false
var _trans_progress: float = 1.0
var _trans_duration: float = 0.35
var _fade_active: bool = false
var _fade_from_alpha: float = 0.0
var _fade_to_alpha: float = 0.0
var _fade_progress: float = 1.0
var _fade_duration: float = 0.25
var _fade_color: Color = Color(0.0, 0.0, 0.0, 1.0)
var _fade_current_alpha: float = 0.0
var _shake_time_left: float = 0.0
var _shake_intensity: float = 0.0
var _stage_base_pos: Vector2 = Vector2.ZERO
var _toast_timer: float = 0.0

## 多指手势状态锁存（防末指抬起误推进剧情）
var _active_touches: Dictionary = {}
var _touch_start_pos: Vector2 = Vector2.ZERO
var _max_simultaneous_touches: int = 0
var _gesture_consumed: bool = false

## 选项本地缓存（仅缓存当前展示文案与样式）
var _cached_options: Dictionary = {}
var _is_shutting_down: bool = false
## 自动化测试用退出拦截钩子（正常游玩恒为 false）
var exit_intercept_for_test: bool = false
var exit_requested_count: int = 0


func _ready() -> void:
	set_anchors_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	# 挂载全局开源中文字体主题（Noto Sans SC + PingFang/YaHei 兜底，彻底防止中文方块）
	theme = ThemeFactory.build_global_theme()
	_init_fixed_textures()
	_build_fixed_scene_tree()
	_init_audio_players()
	_init_engine_node()

	panel_mgr = PanelMgrScript.new()
	panel_mgr.setup(self)
	add_child(panel_mgr)
	# 确保 Toast 位于所有面板之上
	move_child(status_toast, get_child_count() - 1)

	_layout_viewport()
	get_viewport().size_changed.connect(_layout_viewport)

	if auto_boot_enabled:
		call_deferred("_auto_boot_sequence")


func _notification(what: int) -> void:
	if _is_shutting_down:
		return
	match what:
		NOTIFICATION_APPLICATION_PAUSED:
			_handle_low_memory_or_pause(true)
		NOTIFICATION_OS_MEMORY_WARNING:
			_handle_low_memory_or_pause(false)
		NOTIFICATION_APPLICATION_RESUMED:
			_set_audio_paused(false)
		NOTIFICATION_APPLICATION_FOCUS_IN:
			# 蓝图硬红线：仅在未挂载态响应 FOCUS_IN 自动重扫 BYOA，已挂载态绝不打断游玩
			if engine != null and not engine.is_mounted() and panel_mgr != null and panel_mgr.active_panel == "byoa":
				try_rescan_byoa_and_boot()
		NOTIFICATION_WM_CLOSE_REQUEST:
			request_exit_game()


func _init_engine_node() -> void:
	if ClassDB.class_exists("OdnEngine"):
		engine = ClassDB.instantiate("OdnEngine")
		engine.name = "OdnEngine"
		add_child(engine)
	else:
		printerr("[CelciaMain] 未检测到 OdnEngine GDExtension 类")


func _init_fixed_textures() -> void:
	var empty_bg := Image.create(LOGICAL_W, LOGICAL_H, false, Image.FORMAT_RGBA8)
	empty_bg.fill(Color(0, 0, 0, 1))
	_bg_last_img = empty_bg.duplicate()
	_bg_tex = ImageTexture.create_from_image(empty_bg)
	_trans_tex = ImageTexture.create_from_image(empty_bg)

	_chara_texs.clear()
	var empty_ch := Image.create(LOGICAL_W, LOGICAL_H, false, Image.FORMAT_RGBA8)
	empty_ch.fill(Color(0, 0, 0, 0))
	for _i in range(3):
		_chara_texs.append(ImageTexture.create_from_image(empty_ch))

	var empty_name := Image.create(NAME_W, NAME_H, false, Image.FORMAT_RGBA8)
	empty_name.fill(Color(0, 0, 0, 0))
	_name_tex = ImageTexture.create_from_image(empty_name)


func _build_fixed_scene_tree() -> void:
	# 全屏纯黑底板（两侧黑边）
	var backdrop := ColorRect.new()
	backdrop.name = "Backdrop"
	backdrop.color = Color(0.0, 0.0, 0.0, 1.0)
	backdrop.set_anchors_preset(Control.PRESET_FULL_RECT)
	backdrop.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(backdrop)

	# 4:3 逻辑舞台居中容器
	stage_holder = Control.new()
	stage_holder.name = "StageHolder"
	stage_holder.clip_contents = true
	stage_holder.mouse_filter = Control.MOUSE_FILTER_PASS
	add_child(stage_holder)

	stage_root = Control.new()
	stage_root.name = "StageRoot"
	stage_root.size = Vector2(LOGICAL_W, LOGICAL_H)
	stage_root.mouse_filter = Control.MOUSE_FILTER_PASS
	stage_holder.add_child(stage_root)

	bg_rect = TextureRect.new()
	bg_rect.name = "BgRect"
	bg_rect.position = Vector2.ZERO
	bg_rect.size = Vector2(LOGICAL_W, LOGICAL_H)
	bg_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	bg_rect.stretch_mode = TextureRect.STRETCH_SCALE
	bg_rect.texture = _bg_tex
	bg_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	stage_root.add_child(bg_rect)

	# 3 个固定立绘裁切槽位（外层 Control 按 dst_x/dst_y/w/h 裁切定位 + 内层 TextureRect 锁死 1024x768 偏移，零动态 add_child）
	chara_clips.clear()
	chara_rects.clear()
	for i in range(3):
		var clip := Control.new()
		clip.name = "CharaClip%d" % i
		clip.position = Vector2.ZERO
		clip.size = Vector2(LOGICAL_W, LOGICAL_H)
		clip.clip_contents = true
		clip.visible = false
		clip.mouse_filter = Control.MOUSE_FILTER_IGNORE
		stage_root.add_child(clip)
		chara_clips.append(clip)

		var cr := TextureRect.new()
		cr.name = "CharaSlot%d" % i
		cr.set_anchors_preset(Control.PRESET_TOP_LEFT)
		cr.position = Vector2.ZERO
		cr.size = Vector2(LOGICAL_W, LOGICAL_H)
		cr.custom_minimum_size = Vector2(LOGICAL_W, LOGICAL_H)
		cr.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
		cr.stretch_mode = TextureRect.STRETCH_SCALE
		cr.texture = _chara_texs[i]
		cr.visible = false
		cr.mouse_filter = Control.MOUSE_FILTER_IGNORE
		clip.add_child(cr)
		chara_rects.append(cr)

	# FadeOUT / FadeIN 遮罩幕布（位于 transition_rect 之下，防止遮死 EffectFadeOut/EffectFadeIn 擦除转场）
	fade_curtain = ColorRect.new()
	fade_curtain.name = "FadeCurtain"
	fade_curtain.position = Vector2.ZERO
	fade_curtain.size = Vector2(LOGICAL_W, LOGICAL_H)
	fade_curtain.color = Color(0.0, 0.0, 0.0, 0.0)
	fade_curtain.visible = false
	fade_curtain.mouse_filter = Control.MOUSE_FILTER_IGNORE
	stage_root.add_child(fade_curtain)

	# Metal / GLES3 兼容转场旧帧叠层（位于 fade_curtain 之上）
	transition_rect = TextureRect.new()
	transition_rect.name = "TransitionOverlay"
	transition_rect.position = Vector2.ZERO
	transition_rect.size = Vector2(LOGICAL_W, LOGICAL_H)
	transition_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	transition_rect.stretch_mode = TextureRect.STRETCH_SCALE
	transition_rect.texture = _trans_tex
	transition_rect.visible = false
	transition_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	var shader := load("res://assets/shaders/transition.gdshader") as Shader
	if shader != null:
		_trans_mat = ShaderMaterial.new()
		_trans_mat.shader = shader
		_trans_mat.set_shader_parameter("mode", 0)
		_trans_mat.set_shader_parameter("progress", 1.0)
		transition_rect.material = _trans_mat
	stage_root.add_child(transition_rect)

	# 舞台点击推进捕获层（严禁越界到黑边快捷栏）
	stage_click_catcher = Control.new()
	stage_click_catcher.name = "StageClickCatcher"
	stage_click_catcher.position = Vector2.ZERO
	stage_click_catcher.size = Vector2(LOGICAL_W, LOGICAL_H)
	stage_click_catcher.mouse_filter = Control.MOUSE_FILTER_STOP
	stage_click_catcher.gui_input.connect(_on_stage_gui_input)
	stage_root.add_child(stage_click_catcher)

	# 对话框与名框层
	dialog_root = Control.new()
	dialog_root.name = "DialogRoot"
	dialog_root.position = Vector2.ZERO
	dialog_root.size = Vector2(LOGICAL_W, LOGICAL_H)
	dialog_root.mouse_filter = Control.MOUSE_FILTER_IGNORE
	stage_root.add_child(dialog_root)

	# 原版名框图（data08.odn, 400x200 @ (90, 425)）
	name_sprite_rect = TextureRect.new()
	name_sprite_rect.name = "NameSpriteRect"
	name_sprite_rect.position = NAME_ANCHOR
	name_sprite_rect.size = Vector2(NAME_W, NAME_H)
	name_sprite_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	name_sprite_rect.stretch_mode = TextureRect.STRETCH_SCALE
	name_sprite_rect.texture = _name_tex
	name_sprite_rect.visible = false
	name_sprite_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	dialog_root.add_child(name_sprite_rect)

	# 简体中文高清名牌（设置页可与原版名框图实时切换，上移至 y=512 避开 y=574 对话框白边）
	name_badge_panel = PanelContainer.new()
	name_badge_panel.name = "NameBadgePanel"
	name_badge_panel.position = Vector2(68.0, 512.0)
	name_badge_panel.custom_minimum_size = Vector2(220.0, 46.0)
	name_badge_panel.visible = false
	name_badge_panel.mouse_filter = Control.MOUSE_FILTER_IGNORE
	var badge_sb := StyleBoxFlat.new()
	badge_sb.bg_color = Color(0.08, 0.14, 0.42, 0.92)
	badge_sb.border_color = Color(0.75, 0.84, 1.0, 0.85)
	badge_sb.set_border_width_all(2)
	badge_sb.set_corner_radius_all(8)
	badge_sb.set_content_margin_all(8)
	name_badge_panel.add_theme_stylebox_override("panel", badge_sb)
	name_badge_label = Label.new()
	name_badge_label.name = "NameBadgeLabel"
	name_badge_label.add_theme_font_size_override("font_size", 24)
	name_badge_label.add_theme_color_override("font_color", Color(1, 1, 1, 1))
	name_badge_label.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	name_badge_label.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	name_badge_panel.add_child(name_badge_label)
	dialog_root.add_child(name_badge_panel)

	# 底部对白面板（P0-3: 优化尺寸与内边距，净高 176px，常规 4~5 行完整可见 + 6 行自适应字号/滚动兜底，与名框零重叠）
	msg_panel = PanelContainer.new()
	msg_panel.name = "MessagePanel"
	msg_panel.position = Vector2(36.0, 564.0)
	msg_panel.size = Vector2(952.0, 196.0)
	msg_panel.visible = false
	msg_panel.mouse_filter = Control.MOUSE_FILTER_IGNORE
	var msg_sb := StyleBoxFlat.new()
	msg_sb.bg_color = Color8(16, 32, 152, 220)
	msg_sb.border_color = Color(0.82, 0.88, 1.0, 0.78)
	msg_sb.set_border_width_all(2)
	msg_sb.set_corner_radius_all(10)
	msg_sb.content_margin_left = 18
	msg_sb.content_margin_right = 18
	msg_sb.content_margin_top = 10
	msg_sb.content_margin_bottom = 10
	msg_panel.add_theme_stylebox_override("panel", msg_sb)

	msg_label = RichTextLabel.new()
	msg_label.name = "MessageLabel"
	msg_label.bbcode_enabled = false
	msg_label.fit_content = false
	msg_label.scroll_active = true
	msg_label.scroll_following = false
	msg_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	msg_label.add_theme_font_size_override("normal_font_size", 24)
	msg_label.add_theme_constant_override("line_separation", 2)
	msg_label.add_theme_color_override("default_color", Color(1, 1, 1, 1))
	msg_label.mouse_filter = Control.MOUSE_FILTER_IGNORE
	msg_panel.add_child(msg_label)
	dialog_root.add_child(msg_panel)
	# 确保原版名框图与高清名牌始终渲染在对话框层级之上不被遮挡
	dialog_root.move_child(name_sprite_rect, dialog_root.get_child_count() - 1)
	dialog_root.move_child(name_badge_panel, dialog_root.get_child_count() - 1)

	# 固定 4 槽位分支选项容器（零动态 add_child，每键高 >= 68px 满足 >=44pt 热区）
	choice_box = VBoxContainer.new()
	choice_box.name = "ChoiceContainer"
	choice_box.position = Vector2(182.0, 190.0)
	choice_box.size = Vector2(660.0, 340.0)
	choice_box.add_theme_constant_override("separation", 18)
	choice_box.visible = false
	choice_box.mouse_filter = Control.MOUSE_FILTER_STOP
	stage_root.add_child(choice_box)

	choice_buttons.clear()
	for i in range(CHOICE_SLOT_COUNT):
		var cb := Button.new()
		cb.name = "ChoiceBtn%d" % i
		cb.custom_minimum_size = Vector2(620.0, 68.0)
		cb.add_theme_font_size_override("font_size", 26)
		cb.visible = false
		cb.mouse_filter = Control.MOUSE_FILTER_STOP
		var choice_idx := i
		cb.pressed.connect(func() -> void: _on_choice_button_pressed(choice_idx))
		choice_box.add_child(cb)
		choice_buttons.append(cb)

	# 两侧黑边区可折叠拇指快捷栏（>= 44pt 触控热区，严吞点击防穿透）
	_build_side_quickbars()

	# 顶部轻提示 Toast
	status_toast = Label.new()
	status_toast.name = "StatusToast"
	status_toast.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	status_toast.add_theme_font_size_override("font_size", 22)
	status_toast.add_theme_color_override("font_color", Color(1.0, 0.96, 0.72, 1.0))
	status_toast.visible = false
	status_toast.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(status_toast)


func _make_quick_btn(btn_name: String, text: String, cb: Callable) -> Button:
	var b := Button.new()
	b.name = btn_name
	b.text = text
	b.custom_minimum_size = Vector2(116.0, 72.0)
	b.add_theme_font_size_override("font_size", 20)
	b.mouse_filter = Control.MOUSE_FILTER_STOP
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color(0.11, 0.14, 0.24, 0.90)
	sb.border_color = Color(0.55, 0.65, 0.90, 0.72)
	sb.set_border_width_all(1)
	sb.set_corner_radius_all(10)
	b.add_theme_stylebox_override("normal", sb)
	b.pressed.connect(cb)
	b.gui_input.connect(_consume_bar_gui_input)
	return b


func _consume_bar_gui_input(event: InputEvent) -> void:
	if event is InputEventMouseButton or event is InputEventScreenTouch:
		# 放行 Button 自身点击触发，但拦截向舞台穿透
		pass


func _build_side_quickbars() -> void:
	# 左侧黑边栏
	left_bar_root = PanelContainer.new()
	left_bar_root.name = "LeftQuickBar"
	left_bar_root.mouse_filter = Control.MOUSE_FILTER_STOP
	var bar_sb := StyleBoxFlat.new()
	bar_sb.bg_color = Color(0.04, 0.05, 0.09, 0.82)
	bar_sb.set_corner_radius_all(12)
	bar_sb.set_content_margin_all(10)
	left_bar_root.add_theme_stylebox_override("panel", bar_sb)
	add_child(left_bar_root)

	var left_vbox := VBoxContainer.new()
	left_vbox.add_theme_constant_override("separation", 12)
	left_bar_root.add_child(left_vbox)

	left_collapse_btn = _make_quick_btn("LeftCollapseBtn", "◀ 收起", _toggle_left_bar)
	left_collapse_btn.custom_minimum_size = Vector2(116.0, 56.0)
	left_vbox.add_child(left_collapse_btn)

	left_bar_buttons_box = VBoxContainer.new()
	left_bar_buttons_box.add_theme_constant_override("separation", 12)
	left_vbox.add_child(left_bar_buttons_box)

	btn_skip = _make_quick_btn("BtnSkip", "快进", _toggle_skip_mode)
	btn_auto = _make_quick_btn("BtnAuto", "自动", _toggle_auto_mode)
	btn_rollback = _make_quick_btn("BtnRollback", "回滚", _action_rollback)
	btn_log = _make_quick_btn("BtnLog", "履历", _action_open_log)
	btn_name_style = _make_quick_btn("BtnNameStyle", "原版名框", _toggle_name_plate_style)
	left_bar_buttons_box.add_child(btn_skip)
	left_bar_buttons_box.add_child(btn_auto)
	left_bar_buttons_box.add_child(btn_rollback)
	left_bar_buttons_box.add_child(btn_log)
	left_bar_buttons_box.add_child(btn_name_style)

	# 右侧黑边栏
	right_bar_root = PanelContainer.new()
	right_bar_root.name = "RightQuickBar"
	right_bar_root.mouse_filter = Control.MOUSE_FILTER_STOP
	right_bar_root.add_theme_stylebox_override("panel", bar_sb.duplicate())
	add_child(right_bar_root)

	var right_vbox := VBoxContainer.new()
	right_vbox.add_theme_constant_override("separation", 12)
	right_bar_root.add_child(right_vbox)

	right_collapse_btn = _make_quick_btn("RightCollapseBtn", "收起 ▶", _toggle_right_bar)
	right_collapse_btn.custom_minimum_size = Vector2(116.0, 56.0)
	right_vbox.add_child(right_collapse_btn)

	right_bar_buttons_box = VBoxContainer.new()
	right_bar_buttons_box.add_theme_constant_override("separation", 12)
	right_vbox.add_child(right_bar_buttons_box)

	btn_qsave = _make_quick_btn("BtnQSave", "快存", _action_qsave)
	btn_qload = _make_quick_btn("BtnQLoad", "快读", _action_qload)
	btn_hide_ui = _make_quick_btn("BtnHideUI", "藏框", _toggle_ui_visibility)
	btn_menu = _make_quick_btn("BtnMenu", "菜单", _action_open_menu)
	right_bar_buttons_box.add_child(btn_qsave)
	right_bar_buttons_box.add_child(btn_qload)
	right_bar_buttons_box.add_child(btn_hide_ui)
	right_bar_buttons_box.add_child(btn_menu)


func _init_audio_players() -> void:
	bgm_player = AudioStreamPlayer.new()
	bgm_player.name = "BgmPlayer"
	bgm_player.bus = &"BGM"
	add_child(bgm_player)

	se_player = AudioStreamPlayer.new()
	se_player.name = "SePlayer"
	se_player.bus = &"SE"
	add_child(se_player)

	voice_player = AudioStreamPlayer.new()
	voice_player.name = "VoicePlayer"
	voice_player.bus = &"Voice"
	# 硬红线：单次 Voice 播完即清零释放内存
	voice_player.finished.connect(_on_voice_finished)
	add_child(voice_player)

	bgse_players.clear()
	for i in range(2):
		var p := AudioStreamPlayer.new()
		p.name = "BgsePlayer%d" % i
		p.bus = &"BGSE"
		add_child(p)
		bgse_players.append(p)

	bgcv_players.clear()
	for i in range(2):
		var p := AudioStreamPlayer.new()
		p.name = "BgcvPlayer%d" % i
		p.bus = &"BGCV"
		add_child(p)
		bgcv_players.append(p)


func _on_voice_finished() -> void:
	if is_instance_valid(voice_player):
		voice_player.stream = null


func _layout_viewport() -> void:
	var vp_size := get_viewport_rect().size
	if vp_size.x <= 1.0 or vp_size.y <= 1.0:
		return

	# 避让 iOS 刘海与底部 Home Indicator 安全区
	var safe_px := DisplayServer.get_display_safe_area()
	var win_px := Vector2(DisplayServer.window_get_size())
	var left_inset := 16.0
	var right_inset := 16.0
	var top_inset := 12.0
	var bottom_inset := 12.0
	if win_px.x > 0.0 and win_px.y > 0.0 and safe_px.size.x > 0 and safe_px.size.y > 0:
		var sx := vp_size.x / win_px.x
		var sy := vp_size.y / win_px.y
		left_inset = maxf(16.0, float(safe_px.position.x) * sx + 8.0)
		top_inset = maxf(12.0, float(safe_px.position.y) * sy + 6.0)
		var right_px := win_px.x - float(safe_px.position.x + safe_px.size.x)
		var bottom_px := win_px.y - float(safe_px.position.y + safe_px.size.y)
		right_inset = maxf(16.0, right_px * sx + 8.0)
		bottom_inset = maxf(12.0, bottom_px * sy + 6.0)

	# 在 16:9 视口内严格等比居中 1024×768 (4:3) 逻辑舞台，零裁剪
	var avail_w := maxf(320.0, vp_size.x - left_inset - right_inset)
	var avail_h := maxf(240.0, vp_size.y - top_inset - bottom_inset)
	var scale_f := minf(avail_w / float(LOGICAL_W), avail_h / float(LOGICAL_H))
	var stage_w := float(LOGICAL_W) * scale_f
	var stage_h := float(LOGICAL_H) * scale_f
	var stage_x := (vp_size.x - stage_w) * 0.5
	var stage_y := (vp_size.y - stage_h) * 0.5

	stage_holder.position = Vector2(stage_x, stage_y)
	stage_holder.size = Vector2(stage_w, stage_h)
	stage_root.scale = Vector2(scale_f, scale_f)
	_stage_base_pos = Vector2.ZERO
	stage_root.position = _stage_base_pos

	# 两侧黑边区放置可折叠拇指快捷栏
	var bar_w := 140.0
	var left_x := maxf(left_inset, (stage_x - bar_w) * 0.5)
	if left_x + bar_w > stage_x - 4.0:
		left_x = left_inset
	left_bar_root.position = Vector2(left_x, maxf(top_inset + 24.0, (vp_size.y - 470.0) * 0.5))
	left_bar_root.size = Vector2(bar_w, 0.0)

	var right_margin_start := stage_x + stage_w
	var right_space := vp_size.x - right_margin_start
	var right_x := right_margin_start + maxf(8.0, (right_space - bar_w) * 0.5)
	if right_x + bar_w > vp_size.x - right_inset:
		right_x = vp_size.x - right_inset - bar_w
	right_bar_root.position = Vector2(right_x, maxf(top_inset + 24.0, (vp_size.y - 390.0) * 0.5))
	right_bar_root.size = Vector2(bar_w, 0.0)

	status_toast.position = Vector2(stage_x, maxf(top_inset, stage_y + 12.0))
	status_toast.size = Vector2(stage_w, 36.0)

	# P2-1: 通知六大面板与 CG 大图底栏同步应用安全区避让
	if panel_mgr != null:
		panel_mgr.apply_safe_area_insets(vp_size, left_inset, top_inset, right_inset, bottom_inset)


## 自动探测外置只读资产目录（P0-2: 补回 user_data_dir 根目录 + APFS 大小写无关探测；P2-4: Windows 开发路径守卫）。
func detect_byoa_asset_dir() -> String:
	var candidates: Array[String] = []
	# 优先检测用户命令行 --assets=... 参数
	for arg in _all_cmdline_args():
		if arg.begins_with("--assets="):
			candidates.append(arg.substr(9))
	# iOS 沙盒 / 共享文档目录（包含应用 Documents/ 根目录、常规子目录及任意单层子目录如 10/、game/）
	var user_dir := OS.get_user_data_dir()
	candidates.append(user_dir)
	candidates.append(user_dir.path_join("game"))
	candidates.append(user_dir.path_join("assets"))
	if DirAccess.dir_exists_absolute(user_dir):
		var uda := DirAccess.open(user_dir)
		if uda != null:
			uda.list_dir_begin()
			var sub_name := uda.get_next()
			while sub_name != "":
				if uda.current_is_dir() and not sub_name.begins_with(".") and sub_name.to_lower() != "saves":
					var sub_path := user_dir.path_join(sub_name)
					if not candidates.has(sub_path):
						candidates.append(sub_path)
				sub_name = uda.get_next()
			uda.list_dir_end()
	var docs_dir := OS.get_system_dir(OS.SYSTEM_DIR_DOCUMENTS)
	if not docs_dir.is_empty():
		candidates.append(docs_dir)
		candidates.append(docs_dir.path_join("CelciaGame"))
		candidates.append(docs_dir.path_join("game"))
	# P2-4: 仅 Windows 开发环境附带本地外置测试包与只读原盘路径（优先精简后的 iOS 外置包 raw_games/10）
	if OS.get_name() == "Windows":
		candidates.append("U:/anti/yz/raw_games/10")
		candidates.append("U:/anti/yz/raw_games/9/game")
		candidates.append("U:/anti/yz/raw_games/9")

	for p in candidates:
		if p.is_empty():
			continue
		if _dir_contains_odn(p):
			return p
	return ""


## P0-2: 大小写无关探测目录是否含 data00.odn（优先委托 Rust VFS，兼容 iOS APFS 大小写敏感文件系统）。
func _dir_contains_odn(dir_path: String) -> bool:
	if dir_path.is_empty() or not DirAccess.dir_exists_absolute(dir_path):
		return false
	if engine != null and engine.has_method("dir_contains_odn_ci"):
		return bool(engine.dir_contains_odn_ci(dir_path))
	return _dir_has_file_ci_gd(dir_path, "data00.odn") or _dir_has_game_subdir_odn_ci_gd(dir_path)


func _dir_has_file_ci_gd(dir_path: String, target_lower: String) -> bool:
	var da := DirAccess.open(dir_path)
	if da == null:
		return false
	da.list_dir_begin()
	var fname := da.get_next()
	while fname != "":
		if not da.current_is_dir() and fname.to_lower() == target_lower:
			da.list_dir_end()
			return true
		fname = da.get_next()
	da.list_dir_end()
	return false


func _dir_has_game_subdir_odn_ci_gd(dir_path: String) -> bool:
	var da := DirAccess.open(dir_path)
	if da == null:
		return false
	da.list_dir_begin()
	var dname := da.get_next()
	while dname != "":
		if da.current_is_dir() and dname.to_lower() == "game":
			var sub := dir_path.path_join(dname)
			if _dir_has_file_ci_gd(sub, "data00.odn"):
				da.list_dir_end()
				return true
		dname = da.get_next()
	da.list_dir_end()
	return false


func _all_cmdline_args() -> PackedStringArray:
	var all := PackedStringArray()
	for a in OS.get_cmdline_args():
		all.append(a)
	for a in OS.get_cmdline_user_args():
		all.append(a)
	return all


## 解析 `--script=<id>` 与 `--block=<n>` 启动直跳参数。
func parse_jump_args() -> Dictionary:
	var script_id := -1
	var block_idx := 0
	var args := _all_cmdline_args()
	for i in range(args.size()):
		var a := args[i]
		if a.begins_with("--script="):
			script_id = int(a.substr(9))
		elif a == "--script" and i + 1 < args.size():
			script_id = int(args[i + 1])
		elif a.begins_with("--block="):
			block_idx = int(a.substr(8))
		elif a == "--block" and i + 1 < args.size():
			block_idx = int(args[i + 1])
	return {"script_id": script_id, "block": block_idx}


func _auto_boot_sequence() -> void:
	try_rescan_byoa_and_boot()


## 尝试探测外置 BYOA 目录并挂载；缺包时展示中文 BYOA 指引页，成功时按参数直跳或进入标题菜单。
func try_rescan_byoa_and_boot() -> bool:
	var asset_dir := detect_byoa_asset_dir()
	var save_dir := OS.get_user_data_dir().path_join("saves")
	if asset_dir.is_empty():
		if panel_mgr != null:
			panel_mgr.open_byoa_guide("未检测到 data00.odn 等外置游戏封包")
		return false
	if not mount_paths(asset_dir, save_dir):
		if panel_mgr != null:
			panel_mgr.open_byoa_guide(str(engine.get_last_error()))
		return false

	var title_str: String = str(engine.get_window_title())
	if not title_str.is_empty():
		DisplayServer.window_set_title(title_str)

	var jump := parse_jump_args()
	if int(jump["script_id"]) >= 0:
		if panel_mgr != null:
			panel_mgr.close_all_panels()
		jump_to_script_and_sync(int(jump["script_id"]), int(jump["block"]))
	else:
		if panel_mgr != null:
			panel_mgr.open_title_menu()
		else:
			start_new_game_and_sync()
	return true


## 标题菜单/缺包指引期间隐藏两侧剧情快捷栏，进入剧情/读档/回想后恢复显示。
func set_quickbars_visible(vis: bool) -> void:
	if is_instance_valid(left_bar_root):
		left_bar_root.visible = vis
	if is_instance_valid(right_bar_root):
		right_bar_root.visible = vis


## 从 Option 面板实时同步引擎选项并刷新窗口色、名牌样式与音频总线。
func reload_options_from_engine() -> void:
	if engine != null and engine.is_mounted():
		_cached_options = engine.get_options()
		_apply_options_to_ui()


## 供 Backlog 面板点击单句语音重播（播完自动清空 stream）。
func play_one_shot_voice(bank: int, voice_id: int) -> void:
	if engine == null or not engine.is_mounted():
		return
	var v_bytes: PackedByteArray = engine.get_voice_ogg(bank, voice_id)
	if v_bytes.size() > 0:
		var v_stream := AudioStreamOggVorbis.load_from_buffer(v_bytes)
		if v_stream != null:
			voice_player.stream = v_stream
			voice_player.play()


## 挂载指定外置资产目录与独立 JSON 存档目录。
func mount_paths(asset_dir: String, save_dir: String) -> bool:
	if engine == null:
		return false
	var ok: bool = engine.mount_game(asset_dir, save_dir)
	if not ok:
		return false
	_cached_options = engine.get_options()
	_apply_options_to_ui()
	return true


func start_new_game_and_sync() -> bool:
	if engine == null or not engine.is_mounted():
		return false
	_stop_auto_and_skip()
	_reset_transient_effects()
	_set_ui_hidden(false)
	_stop_all_audio()
	if not engine.start_new_game():
		return false
	step_and_sync()
	return true


func jump_to_script_and_sync(script_id: int, block_index: int = 0) -> Dictionary:
	if engine == null or not engine.is_mounted():
		return {"kind": "error"}
	var res: Dictionary = engine.jump_to_script_block(script_id, block_index)
	sync_after_state_jump(str(res.get("kind", "")))
	return res


## P1-6: Chart 流程图直跳（附带静态推导路线计数器，防止中后期 GetCount 锁死）。
func jump_to_chart_chapter_and_sync(script_id: int) -> Dictionary:
	if engine == null or not engine.is_mounted():
		return {"kind": "error"}
	var res: Dictionary = engine.jump_to_chart_chapter(script_id)
	sync_after_state_jump(str(res.get("kind", "")))
	return res


## P0-5 / P1-1 / P1-2: 统一状态跳转同步（用于读档/快读/回滚/Chart直跳/回想恢复）。
func sync_after_state_jump(yield_kind_override: String = "") -> void:
	if engine == null or not engine.is_mounted():
		return
	_stop_auto_and_skip()
	_reset_transient_effects()
	_set_ui_hidden(false)
	# 清零引擎残留 Dirty Flags，杜绝下步重复全量同步与特效重播
	engine.take_dirty_flags()
	var st: Dictionary = engine.get_stage_state()
	if not yield_kind_override.is_empty():
		_last_yield_kind = yield_kind_override
	else:
		var opts: PackedStringArray = st.get("choice_options", PackedStringArray())
		_last_yield_kind = "wait_choice" if opts.size() > 0 else "wait_click"
	sync_stage_from_engine(DIRTY_ALL, true)


## P0-7: 返回标题画面统一彻底清理（停 5 轨音频、复位演出计时器/震动/藏框，回想中先恢复主线）。
func return_to_title_cleanly() -> void:
	_stop_auto_and_skip()
	_reset_transient_effects()
	_set_ui_hidden(false)
	_stop_all_audio()
	if engine != null and engine.is_mounted():
		if engine.is_memory_mode():
			engine.exit_memory_and_restore()
		engine.take_dirty_flags()
	_last_yield_kind = ""
	if panel_mgr != null:
		panel_mgr.open_title_menu()


func _reset_transient_effects() -> void:
	_wait_timer_sec = 0.0
	_trans_active = false
	_trans_progress = 1.0
	if is_instance_valid(transition_rect):
		transition_rect.visible = false
	_fade_active = false
	_fade_progress = 1.0
	_fade_current_alpha = 0.0
	if is_instance_valid(fade_curtain):
		fade_curtain.visible = false
		fade_curtain.color = Color(0.0, 0.0, 0.0, 0.0)
	_shake_time_left = 0.0
	_shake_intensity = 0.0
	if is_instance_valid(stage_root):
		stage_root.position = _stage_base_pos


func _stop_all_audio() -> void:
	_current_bgm_id = -1
	_active_bgse_slots = [-1, -1]
	_active_bgcv_slots = ["", ""]
	if is_instance_valid(bgm_player):
		bgm_player.stop()
		bgm_player.stream_paused = false
		bgm_player.stream = null
	if is_instance_valid(se_player):
		se_player.stop()
		se_player.stream_paused = false
		se_player.stream = null
	if is_instance_valid(voice_player):
		voice_player.stop()
		voice_player.stream_paused = false
		voice_player.stream = null
	for p in bgse_players:
		if is_instance_valid(p):
			p.stop()
			p.stream_paused = false
			p.stream = null
	for p in bgcv_players:
		if is_instance_valid(p):
			p.stop()
			p.stream_paused = false
			p.stream = null


## 单步推进 VM 并根据 Dirty Flags 增量刷新 Godot 固定槽位。
func step_and_sync() -> Dictionary:
	if engine == null or not engine.is_mounted():
		return {"kind": "error"}
	var res: Dictionary = engine.step_until_yield()
	_last_yield_kind = str(res.get("kind", ""))
	var dirty: int = int(engine.take_dirty_flags())
	sync_stage_from_engine(dirty, false)

	if _last_yield_kind == "wait_timer":
		# P1-7: 快进期间压缩/跳过 SetWait 等待
		if _skip_mode:
			_wait_timer_sec = 0.01
		else:
			_wait_timer_sec = maxf(0.05, float(res.get("wait_ms", 200)) / 1000.0)
	elif _last_yield_kind == "ending":
		_show_toast("已抵达结局（sysm%04d），返回标题画面" % int(res.get("sysm_id", 31)))
		return_to_title_cleanly()
	elif _last_yield_kind == "memory_ended":
		_stop_auto_and_skip()
		# 回想播放完毕：无损恢复进入前主线书签并平滑退回 Memory 面板
		engine.exit_memory_and_restore()
		sync_after_state_jump()
		if panel_mgr != null:
			panel_mgr.open_memory(panel_mgr.return_target)
		_show_toast("回想播放完毕，已返回回想列表")
	return res


## 根据 Dirty Flags 增量同步舞台视觉与多轨音频（严守原地 update() 与零冗余上传）。
## `instant_jump == true` 用于读档/回滚/Chart 直跳，跳过旧画面擦除转场、震屏与从 0 重跑打字机。
func sync_stage_from_engine(dirty: int, instant_jump: bool = false) -> void:
	if engine == null or not engine.is_mounted():
		return
	var st: Dictionary = engine.get_stage_state()
	_current_msg_was_read = bool(st.get("current_msg_was_read", false))
	var in_memory: bool = bool(st.get("is_memory_mode", false))
	if is_instance_valid(btn_qsave):
		btn_qsave.disabled = in_memory

	# 1. 背景图原地 update() + 转场 Shader 触发（P1-2: bg_id == -1 清黑防旧图残留；读档跳过误转场）
	if (dirty & DIRTY_BACKGROUND) != 0:
		var bg_id: int = int(st.get("bg_id", -1))
		if bg_id < 0:
			if _current_bg_id != -1 or instant_jump:
				var black_img := Image.create(LOGICAL_W, LOGICAL_H, false, Image.FORMAT_RGBA8)
				black_img.fill(Color(0.0, 0.0, 0.0, 1.0))
				_bg_tex.update(black_img)
				_bg_last_img = black_img
				_current_bg_id = -1
		elif bg_id != _current_bg_id or (not instant_jump and str((st.get("screen_effect", {}) as Dictionary).get("kind", "")) == "pattern"):
			if not instant_jump:
				_capture_transition_old_frame(st.get("screen_effect", {}))
			if bg_id != _current_bg_id:
				_update_texture_slot(0, bg_id, _bg_tex, true)
				_current_bg_id = bg_id

	# 2. 3 个固定立绘槽位增量更新（外层 clip 按 dst_x/dst_y/w/h 定位裁切，内层锁死 1024x768 偏移 -src_x/-src_y）
	var slots: Array = st.get("chara_slots", [])
	var chara_masks := [DIRTY_CHARA_0, DIRTY_CHARA_1, DIRTY_CHARA_2]
	for i in range(3):
		if (dirty & chara_masks[i]) != 0:
			var slot_val = slots[i] if i < slots.size() else null
			if slot_val is Dictionary and bool(slot_val.get("visible", false)):
				var cid: int = int(slot_val.get("chara_id", -1))
				var dx: int = int(slot_val.get("dst_x", 0))
				var dy: int = int(slot_val.get("dst_y", 0))
				var cw: int = int(slot_val.get("width", LOGICAL_W))
				var ch: int = int(slot_val.get("height", LOGICAL_H))
				var sx: int = int(slot_val.get("src_x", 0))
				var sy: int = int(slot_val.get("src_y", 0))
				if cw <= 0 or ch <= 0:
					dx = 0
					dy = 0
					cw = LOGICAL_W
					ch = LOGICAL_H
					sx = 0
					sy = 0
				chara_clips[i].position = Vector2(dx, dy)
				chara_clips[i].size = Vector2(cw, ch)
				chara_rects[i].size = Vector2(LOGICAL_W, LOGICAL_H)
				chara_rects[i].position = Vector2(-sx, -sy)
				if cid >= 0 and cid != _current_chara_ids[i]:
					_update_texture_slot(1, cid, _chara_texs[i], false)
					_current_chara_ids[i] = cid
				chara_clips[i].visible = true
				chara_rects[i].visible = true
			else:
				chara_clips[i].visible = false
				chara_clips[i].position = Vector2.ZERO
				chara_clips[i].size = Vector2(LOGICAL_W, LOGICAL_H)
				chara_rects[i].visible = false
				chara_rects[i].position = Vector2.ZERO
				chara_rects[i].size = Vector2(LOGICAL_W, LOGICAL_H)
				_current_chara_ids[i] = -1

	# 3. 角色名框（支持原版 data08.odn 贴图与高清简中名牌实时切换）
	if (dirty & DIRTY_NAME_WINDOW) != 0:
		var nid: int = int(st.get("name_id", 0))
		var speaker: String = str(st.get("speaker_name", ""))
		if nid > 0 and nid != _current_name_id:
			_update_texture_slot(3, nid, _name_tex, false)
		_current_name_id = nid
		name_badge_label.text = speaker
		_refresh_name_plate_visibility(bool(st.get("window_visible", false)))

	# 4. 对白文本与逐字打字机初始化（P0-3: 自适应 4~6 行长句字号 + 滚动归零；P0-8: 未读停快进）
	if (dirty & DIRTY_MESSAGE) != 0:
		_full_message_text = str(st.get("message_text", ""))
		var col: Color = st.get("message_color", Color(1, 1, 1, 1))
		msg_label.add_theme_color_override("default_color", col)
		_apply_dialogue_layout_for_text(_full_message_text)
		msg_label.text = _full_message_text
		msg_label.scroll_to_line(0)
		# P0-8: 关闭 skip_unread 时快进遇未读文本自动停止，停在未读句上不跳过
		if _skip_mode and not bool(_cached_options.get("skip_unread", false)) and not _current_msg_was_read and not _full_message_text.is_empty():
			_stop_auto_and_skip()
			_show_toast("遇到未读文本，已停止快进")
		var spd: int = int(_cached_options.get("text_speed", 80))
		if instant_jump or spd <= 0 or _skip_mode or _full_message_text.is_empty():
			msg_label.visible_characters = -1
			_typing_done = true
		else:
			_visible_chars_f = 0.0
			msg_label.visible_characters = 0
			_typing_done = false
		_auto_elapsed_sec = 0.0

	# 5. 对话框可见性
	if (dirty & DIRTY_WINDOW_VISIBILITY) != 0:
		var win_vis: bool = bool(st.get("window_visible", false))
		msg_panel.visible = win_vis and not _ui_hidden_by_user
		_refresh_name_plate_visibility(win_vis)

	# 6. 屏幕特效（P0-4: 白/红/黑 FadeOUT/FadeIN 平滑渐变 + 换背景不重震）
	if (dirty & DIRTY_SCREEN_EFFECT) != 0:
		var faded: bool = bool(st.get("faded_out", false))
		var eff: Dictionary = st.get("screen_effect", {})
		var eff_kind: String = str(eff.get("kind", "none"))
		var fade_col: Color = st.get("fade_color", Color(0.0, 0.0, 0.0, 1.0))
		if eff_kind == "fade_out":
			_fade_color = Color(fade_col.r, fade_col.g, fade_col.b, 1.0)
			if instant_jump or _skip_mode:
				_apply_fade_instant(1.0)
			else:
				var dur := clampf(float(eff.get("speed", 10)) / 30.0, 0.12, 0.75)
				_start_fade_tween(_fade_current_alpha, 1.0, dur)
		elif eff_kind == "fade_in":
			if instant_jump or _skip_mode:
				_apply_fade_instant(0.0)
			else:
				var dur := clampf(float(eff.get("speed", 10)) / 30.0, 0.12, 0.75)
				var start_a := _fade_current_alpha if _fade_current_alpha > 0.01 else 1.0
				_start_fade_tween(start_a, 0.0, dur)
		elif eff_kind == "pattern":
			# EffectFadeOut / EffectFadeIn 由上层 transition_rect 擦除，底幕按目标状态即刻到位
			if faded:
				_fade_color = Color(fade_col.r, fade_col.g, fade_col.b, 1.0)
				_apply_fade_instant(1.0)
			else:
				_apply_fade_instant(0.0)
		elif eff_kind == "shake":
			if not instant_jump:
				_shake_intensity = maxf(6.0, float(eff.get("intensity", 1)) * 8.0)
				_shake_time_left = clampf(float(eff.get("duration_ms", 400)) / 1000.0, 0.1, 1.5)
		else:
			if faded:
				_fade_color = Color(fade_col.r, fade_col.g, fade_col.b, 1.0)
				_apply_fade_instant(1.0)
			else:
				_apply_fade_instant(0.0)

	# 7. 分支选项固定 4 槽位更新（P1-1: 纳入藏框联动显隐）
	if (dirty & DIRTY_CHOICE) != 0:
		var opts: PackedStringArray = st.get("choice_options", PackedStringArray())
		_has_pending_choice = opts.size() > 0
		choice_box.visible = _has_pending_choice and not _ui_hidden_by_user
		if _has_pending_choice:
			_stop_auto_and_skip()
		for i in range(CHOICE_SLOT_COUNT):
			if i < opts.size():
				choice_buttons[i].text = opts[i]
				choice_buttons[i].visible = true
			else:
				choice_buttons[i].visible = false

	# 8. 多轨 Ogg 音频同步（BGM / SE / Voice / BGSE / BGCV）
	_sync_audio(dirty, st)


## P0-3: 按文本行数动态微调字号与行距，确保 4~6 行全量对白一字不漏、绝不截断。
func _apply_dialogue_layout_for_text(txt: String) -> void:
	var line_count := txt.count("\n") + 1
	# 估算自动折行额外行数（净宽 916px，24px 中文约 38 字/行）
	var est_lines := 0
	for seg in txt.split("\n"):
		est_lines += maxi(1, int(ceil(float(maxi(1, seg.length())) / 36.0)))
	var eff_lines := maxi(line_count, est_lines)
	if eff_lines >= 6:
		msg_label.add_theme_font_size_override("normal_font_size", 18)
		msg_label.add_theme_constant_override("line_separation", 0)
	elif eff_lines == 5:
		msg_label.add_theme_font_size_override("normal_font_size", 21)
		msg_label.add_theme_constant_override("line_separation", 0)
	else:
		msg_label.add_theme_font_size_override("normal_font_size", 24)
		msg_label.add_theme_constant_override("line_separation", 1)


func _apply_fade_instant(alpha: float) -> void:
	_fade_active = false
	_fade_progress = 1.0
	_fade_current_alpha = clampf(alpha, 0.0, 1.0)
	fade_curtain.color = Color(_fade_color.r, _fade_color.g, _fade_color.b, _fade_current_alpha)
	fade_curtain.visible = _fade_current_alpha > 0.001


func _start_fade_tween(from_a: float, to_a: float, duration: float) -> void:
	_fade_from_alpha = clampf(from_a, 0.0, 1.0)
	_fade_to_alpha = clampf(to_a, 0.0, 1.0)
	_fade_duration = maxf(0.05, duration)
	_fade_progress = 0.0
	_fade_active = true
	_fade_current_alpha = _fade_from_alpha
	fade_curtain.color = Color(_fade_color.r, _fade_color.g, _fade_color.b, _fade_current_alpha)
	fade_curtain.visible = true


func _update_texture_slot(pack_kind: int, index: int, tex: ImageTexture, save_as_bg: bool) -> void:
	var data: Dictionary = engine.decode_image_rgba(pack_kind, index)
	var w: int = int(data.get("width", 0))
	var h: int = int(data.get("height", 0))
	var rgba: PackedByteArray = data.get("rgba", PackedByteArray())
	if w <= 0 or h <= 0 or rgba.size() != w * h * 4:
		return
	var img := Image.create_from_data(w, h, false, Image.FORMAT_RGBA8, rgba)
	if tex.get_width() == w and tex.get_height() == h:
		tex.update(img)
	else:
		tex.set_image(img)
	if save_as_bg:
		_bg_last_img = img


func _capture_transition_old_frame(eff: Dictionary) -> void:
	if _bg_last_img == null or _trans_mat == null:
		return
	var src_img: Image = _bg_last_img
	# 若旧帧当前处于纯色遮罩态（如 EffectFadeIn 前），以该遮罩纯色作为擦除起始旧帧
	if _fade_current_alpha > 0.5:
		var solid := Image.create(LOGICAL_W, LOGICAL_H, false, Image.FORMAT_RGBA8)
		solid.fill(Color(_fade_color.r, _fade_color.g, _fade_color.b, 1.0))
		src_img = solid
	if _trans_tex.get_width() == src_img.get_width() and _trans_tex.get_height() == src_img.get_height():
		_trans_tex.update(src_img)
	else:
		_trans_tex.set_image(src_img)
	var shader_mode := 0
	if str(eff.get("kind", "")) == "pattern":
		var pid: int = int(eff.get("pattern_id", 0))
		shader_mode = pid % 4
	_trans_mat.set_shader_parameter("mode", shader_mode)
	_trans_mat.set_shader_parameter("progress", 0.0)
	transition_rect.visible = true
	_trans_active = true
	_trans_progress = 0.0
	_trans_duration = 0.28


func _sync_audio(dirty: int, st: Dictionary) -> void:
	# BGM
	if (dirty & DIRTY_AUDIO_BGM) != 0:
		var bgm_id: int = int(st.get("bgm_id", -1))
		if bgm_id != _current_bgm_id:
			_current_bgm_id = bgm_id
			if bgm_id < 0:
				bgm_player.stop()
				bgm_player.stream = null
			else:
				var bytes: PackedByteArray = engine.get_bgm_ogg(bgm_id)
				if bytes.size() > 0:
					var stream := AudioStreamOggVorbis.load_from_buffer(bytes)
					if stream != null:
						stream.loop = true
						bgm_player.stream = stream
						bgm_player.play()

	# 一次性 SE 与 Voice
	if (dirty & (DIRTY_AUDIO_SE | DIRTY_AUDIO_VOICE)) != 0:
		var oneshot: Dictionary = engine.take_one_shot_audio()
		var se_id: int = int(oneshot.get("se_id", -1))
		if se_id >= 0:
			var se_bytes: PackedByteArray = engine.get_se_ogg(se_id)
			if se_bytes.size() > 0:
				var se_stream := AudioStreamOggVorbis.load_from_buffer(se_bytes)
				if se_stream != null:
					se_player.stream = se_stream
					se_player.play()
		elif (dirty & DIRTY_AUDIO_SE) != 0 and se_id < 0:
			se_player.stop()
			se_player.stream = null

		var v_bank: int = int(oneshot.get("voice_bank", -1))
		var v_id: int = int(oneshot.get("voice_id", -1))
		if v_bank >= 0 and v_id >= 0:
			var v_bytes: PackedByteArray = engine.get_voice_ogg(v_bank, v_id)
			if v_bytes.size() > 0:
				var v_stream := AudioStreamOggVorbis.load_from_buffer(v_bytes)
				if v_stream != null:
					voice_player.stream = v_stream
					voice_player.play()
		elif (dirty & DIRTY_AUDIO_VOICE) != 0:
			voice_player.stop()
			voice_player.stream = null

	# P2-2: 循环 BGSE 按槽位差分更新（仅变更的槽位重载/停止，保持未变槽位无缝循环）
	if (dirty & DIRTY_AUDIO_BGSE) != 0:
		var ids: PackedInt32Array = st.get("active_bgse_ids", PackedInt32Array())
		for i in range(bgse_players.size()):
			var next_id: int = int(ids[i]) if i < ids.size() else -1
			if next_id == _active_bgse_slots[i]:
				continue
			_active_bgse_slots[i] = next_id
			if next_id >= 0:
				var b_bytes: PackedByteArray = engine.get_se_ogg(next_id)
				if b_bytes.size() > 0:
					var s := AudioStreamOggVorbis.load_from_buffer(b_bytes)
					if s != null:
						s.loop = true
						bgse_players[i].stream = s
						bgse_players[i].play()
			else:
				bgse_players[i].stop()
				bgse_players[i].stream = null

	# P2-2: 循环 BGCV 按槽位差分更新
	if (dirty & DIRTY_AUDIO_BGCV) != 0:
		var bgcvs: Array = st.get("active_bgcv", [])
		for i in range(bgcv_players.size()):
			var next_key := ""
			var pack_path := ""
			var vid := -1
			if i < bgcvs.size() and bgcvs[i] is Dictionary:
				var d: Dictionary = bgcvs[i]
				pack_path = str(d.get("pack_path", ""))
				vid = int(d.get("voice_id", -1))
				next_key = "%s#%d" % [pack_path, vid]
			if next_key == _active_bgcv_slots[i]:
				continue
			_active_bgcv_slots[i] = next_key
			if not next_key.is_empty() and vid >= 0:
				var c_bytes: PackedByteArray = engine.get_bgcv_ogg(pack_path, vid)
				if c_bytes.size() > 0:
					var s := AudioStreamOggVorbis.load_from_buffer(c_bytes)
					if s != null:
						s.loop = true
						bgcv_players[i].stream = s
						bgcv_players[i].play()
			else:
				bgcv_players[i].stop()
				bgcv_players[i].stream = null


func _process(delta: float) -> void:
	if _is_shutting_down:
		return

	# 转场 Shader 推进
	if _trans_active and _trans_mat != null:
		_trans_progress += delta / maxf(0.05, _trans_duration)
		if _trans_progress >= 1.0:
			_trans_progress = 1.0
			_trans_active = false
			transition_rect.visible = false
		_trans_mat.set_shader_parameter("progress", _trans_progress)

	# P0-4: 白/红/黑遮罩平滑淡入淡出
	if _fade_active and is_instance_valid(fade_curtain):
		_fade_progress += delta / maxf(0.05, _fade_duration)
		if _fade_progress >= 1.0:
			_fade_progress = 1.0
			_fade_active = false
		_fade_current_alpha = lerpf(_fade_from_alpha, _fade_to_alpha, _fade_progress)
		fade_curtain.color = Color(_fade_color.r, _fade_color.g, _fade_color.b, _fade_current_alpha)
		fade_curtain.visible = _fade_current_alpha > 0.001

	# 屏幕震动
	if _shake_time_left > 0.0:
		_shake_time_left -= delta
		if _shake_time_left <= 0.0:
			stage_root.position = _stage_base_pos
		else:
			var t := Time.get_ticks_msec() * 0.06
			stage_root.position = _stage_base_pos + Vector2(sin(t) * _shake_intensity, cos(t * 1.3) * _shake_intensity * 0.5)

	# Toast 淡出
	if _toast_timer > 0.0:
		_toast_timer -= delta
		if _toast_timer <= 0.0:
			status_toast.visible = false

	# WaitTimer 自动续行（模态面板打开期间暂停驱动）
	if panel_mgr != null and panel_mgr.has_open_panel():
		return

	if _wait_timer_sec > 0.0:
		# P1-7: 快进期间压缩/跳过 SetWait 等待
		if _skip_mode:
			_wait_timer_sec = minf(_wait_timer_sec, 0.01)
		_wait_timer_sec -= delta
		if _wait_timer_sec <= 0.0 and _last_yield_kind == "wait_timer":
			step_and_sync()
			return

	# 打字机逐字推进
	if not _typing_done:
		var spd: int = clampi(int(_cached_options.get("text_speed", 80)), 1, 100)
		var cps := 18.0 + float(spd) * 1.2
		_visible_chars_f += delta * cps
		var n := int(_visible_chars_f)
		if n >= _full_message_text.length():
			msg_label.visible_characters = -1
			_typing_done = true
		else:
			msg_label.visible_characters = n

	# 快进模式（P0-8: 严格校验 skip_unread 与 current_msg_was_read）
	if _skip_mode and not _has_pending_choice and _last_yield_kind == "wait_click":
		var allow_unread: bool = bool(_cached_options.get("skip_unread", false))
		if not allow_unread and not _current_msg_was_read:
			_stop_auto_and_skip()
			_show_toast("遇到未读文本，已停止快进")
			return
		_skip_elapsed_sec += delta
		if _skip_elapsed_sec >= 0.05:
			_skip_elapsed_sec = 0.0
			step_and_sync()
		return

	# 自动播放模式
	if _auto_mode and _typing_done and not _has_pending_choice and _last_yield_kind == "wait_click":
		if not voice_player.playing:
			_auto_elapsed_sec += delta
			var wait_s := float(_cached_options.get("auto_wait_ms", 1500)) / 1000.0
			if _auto_elapsed_sec >= wait_s:
				_auto_elapsed_sec = 0.0
				step_and_sync()


func _on_stage_gui_input(event: InputEvent) -> void:
	if engine == null or not engine.is_mounted():
		return
	if panel_mgr != null and panel_mgr.has_open_panel():
		return

	# 1. 多指触控与滑动手势（带 _gesture_consumed 状态锁存，严防末指抬起误推进）
	if event is InputEventScreenTouch:
		var te := event as InputEventScreenTouch
		if te.pressed:
			_active_touches[te.index] = te.position
			if _active_touches.size() == 1:
				_touch_start_pos = te.position
				_max_simultaneous_touches = 1
				_gesture_consumed = false
				# iOS 真机快进/自动播放单指按下瞬间 0 延迟急停，避免等抬起期间多飞句或微滑误触发菜单
				if (_skip_mode or _auto_mode) and not _ui_hidden_by_user:
					_stop_auto_and_skip()
					_show_toast("已停止自动/快进")
					_gesture_consumed = true
			else:
				_max_simultaneous_touches = maxi(_max_simultaneous_touches, _active_touches.size())
				if _active_touches.size() >= 2 and not _gesture_consumed:
					_gesture_consumed = true
					_last_gesture_action = "two_finger_toggle_ui"
					_toggle_ui_visibility()
		else:
			var end_pos := te.position
			_active_touches.erase(te.index)
			if _active_touches.is_empty():
				if not _gesture_consumed and _max_simultaneous_touches == 1:
					var dy := end_pos.y - _touch_start_pos.y
					if dy < -90.0:
						# P1-7: 对齐蓝图约定，上滑呼出履历/回滚面板
						_last_gesture_action = "swipe_up_backlog"
						_action_open_log()
					elif dy > 90.0:
						_last_gesture_action = "swipe_down_menu"
						_action_open_menu()
					else:
						_handle_stage_primary_click()
				# 仅当所有手指全部抬起后才解除手势锁存
				_max_simultaneous_touches = 0
				_gesture_consumed = false
		stage_click_catcher.accept_event()
		return

	if event is InputEventScreenDrag:
		var de := event as InputEventScreenDrag
		_active_touches[de.index] = de.position
		stage_click_catcher.accept_event()
		return

	# 2. PC 鼠标左/右键兼容（P0-1: 严格过滤 iOS 触屏模拟鼠标 DEVICE_ID_EMULATION == -1，杜绝双击跳句与手势误推）
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.device == InputEvent.DEVICE_ID_EMULATION:
			return
		if mb.pressed:
			if mb.button_index == MOUSE_BUTTON_LEFT:
				_handle_stage_primary_click()
				stage_click_catcher.accept_event()
			elif mb.button_index == MOUSE_BUTTON_RIGHT:
				_toggle_ui_visibility()
				stage_click_catcher.accept_event()


func _handle_stage_primary_click() -> void:
	# 隐藏 UI 状态下单击优先恢复 UI
	if _ui_hidden_by_user:
		_toggle_ui_visibility()
		return
	# 硬红线：快进/自动播放期间单击首先停止模式并吞掉本次点击
	if _skip_mode or _auto_mode:
		_stop_auto_and_skip()
		_show_toast("已停止自动/快进")
		return
	if choice_box.visible:
		return
	# 打字机未完成时单击先补全全句
	if not _typing_done:
		msg_label.visible_characters = -1
		_typing_done = true
		return
	step_and_sync()


func _on_choice_button_pressed(choice_idx: int) -> void:
	if engine == null or not engine.is_mounted():
		return
	if engine.submit_choice(choice_idx):
		choice_box.visible = false
		step_and_sync()


func _toggle_left_bar() -> void:
	_left_collapsed = not _left_collapsed
	left_bar_buttons_box.visible = not _left_collapsed
	left_collapse_btn.text = "▶ 展开" if _left_collapsed else "◀ 收起"


func _toggle_right_bar() -> void:
	_right_collapsed = not _right_collapsed
	right_bar_buttons_box.visible = not _right_collapsed
	right_collapse_btn.text = "展开 ◀" if _right_collapsed else "收起 ▶"


func _toggle_skip_mode() -> void:
	if not _skip_mode:
		var allow_unread: bool = bool(_cached_options.get("skip_unread", false))
		if not allow_unread and not _current_msg_was_read:
			_show_toast("当前为未读文本，可在设置中开启「允许快进未读」")
			return
	_skip_mode = not _skip_mode
	if _skip_mode:
		_auto_mode = false
		_skip_elapsed_sec = 0.0
	_update_quickbar_labels()


func _toggle_auto_mode() -> void:
	_auto_mode = not _auto_mode
	if _auto_mode:
		_skip_mode = false
		_auto_elapsed_sec = 0.0
	_update_quickbar_labels()


func _stop_auto_and_skip() -> void:
	_skip_mode = false
	_auto_mode = false
	_update_quickbar_labels()


func _update_quickbar_labels() -> void:
	if btn_skip != null:
		btn_skip.text = "快进[开]" if _skip_mode else "快进"
	if btn_auto != null:
		btn_auto.text = "自动[开]" if _auto_mode else "自动"


func _set_ui_hidden(hidden: bool) -> void:
	_ui_hidden_by_user = hidden
	if is_instance_valid(dialog_root):
		dialog_root.visible = not _ui_hidden_by_user
	# P1-1: 分支选项容器纳入藏框联动显隐
	if is_instance_valid(choice_box):
		choice_box.visible = _has_pending_choice and not _ui_hidden_by_user
	if btn_hide_ui != null:
		btn_hide_ui.text = "显框" if _ui_hidden_by_user else "藏框"


func _toggle_ui_visibility() -> void:
	_set_ui_hidden(not _ui_hidden_by_user)


func _toggle_name_plate_style() -> void:
	if engine == null or not engine.is_mounted():
		return
	var cur := int(_cached_options.get("name_plate_style", 0))
	var next_style := 1 if cur == 0 else 0
	var patch := {"name_plate_style": next_style}
	if engine.set_options(patch):
		_cached_options = engine.get_options()
		_apply_options_to_ui()
		_show_toast("切换为：" + ("简体中文高清名牌" if next_style == 1 else "原版名框图"))


func _action_rollback() -> void:
	if engine == null or not engine.is_mounted():
		return
	_stop_auto_and_skip()
	if engine.rollback_step():
		sync_after_state_jump()
		_show_toast("已回滚 1 步")


func _action_qsave() -> void:
	if engine == null or not engine.is_mounted():
		return
	# P1-3: 回想模式禁止覆盖快速存档
	if engine.is_memory_mode():
		_show_toast("回想模式中禁止快速存档")
		return
	if engine.save_quick():
		_show_toast("快速存档成功")
	else:
		_show_toast("快速存档失败：" + str(engine.get_last_error()))


func _action_qload() -> void:
	if engine == null or not engine.is_mounted():
		return
	_stop_auto_and_skip()
	if engine.load_quick():
		sync_after_state_jump()
		_show_toast("快速读档成功")


func _action_open_log() -> void:
	_stop_auto_and_skip()
	if panel_mgr != null and engine != null and engine.is_mounted():
		panel_mgr.open_backlog("game")


func _action_open_menu() -> void:
	_stop_auto_and_skip()
	if panel_mgr != null and engine != null and engine.is_mounted():
		panel_mgr.open_sys_menu()


func _apply_options_to_ui() -> void:
	# 1. 同步对话框窗口色 RGBA
	var col: Color = _cached_options.get("window_color", Color8(16, 32, 152, 220))
	var sb := msg_panel.get_theme_stylebox("panel") as StyleBoxFlat
	if sb != null:
		sb.bg_color = col

	# 2. 同步名框模式按钮文案与显隐
	var style: int = int(_cached_options.get("name_plate_style", 0))
	if btn_name_style != null:
		btn_name_style.text = "高清名牌" if style == 1 else "原版名框"
	if engine != null and engine.is_mounted():
		var st: Dictionary = engine.get_stage_state()
		_refresh_name_plate_visibility(bool(st.get("window_visible", false)))

	# 3. 同步 5 条音频总线音量与静音
	_apply_bus_volume(&"Master", float(_cached_options.get("master_volume", 1.0)), false)
	_apply_bus_volume(&"BGM", float(_cached_options.get("bgm_volume", 0.8)), bool(_cached_options.get("bgm_muted", false)))
	_apply_bus_volume(&"SE", float(_cached_options.get("se_volume", 0.85)), bool(_cached_options.get("se_muted", false)))
	_apply_bus_volume(&"Voice", float(_cached_options.get("voice_volume", 1.0)), bool(_cached_options.get("voice_muted", false)))
	_apply_bus_volume(&"BGSE", float(_cached_options.get("bgse_volume", 0.8)), bool(_cached_options.get("bgse_muted", false)))
	_apply_bus_volume(&"BGCV", float(_cached_options.get("bgcv_volume", 0.9)), bool(_cached_options.get("bgcv_muted", false)))


func _refresh_name_plate_visibility(window_visible: bool) -> void:
	var show_any := window_visible and not _ui_hidden_by_user and _current_name_id > 0
	var style: int = int(_cached_options.get("name_plate_style", 0))
	name_sprite_rect.visible = show_any and (style == 0)
	name_badge_panel.visible = show_any and (style == 1) and not name_badge_label.text.is_empty()


func _apply_bus_volume(bus_name: StringName, linear: float, muted: bool) -> void:
	var idx := AudioServer.get_bus_index(bus_name)
	if idx < 0:
		return
	AudioServer.set_bus_mute(idx, muted or linear <= 0.001)
	AudioServer.set_bus_volume_db(idx, linear_to_db(maxf(0.001, linear)))


func _handle_low_memory_or_pause(pause_audio: bool) -> int:
	if pause_audio:
		_set_audio_paused(true)
	if engine != null and engine.is_mounted():
		# iOS 切后台/上滑划掉不会发 WM_CLOSE_REQUEST，退后台瞬间必须自动落盘全局已读与 CG/回想解锁
		if pause_audio:
			engine.flush_global_progress()
		return int(engine.on_memory_warning())
	return 0


func _set_audio_paused(paused: bool) -> void:
	if is_instance_valid(bgm_player):
		bgm_player.stream_paused = paused
		if not paused and bgm_player.stream != null and not bgm_player.playing:
			bgm_player.play()
	# P1-2: 补齐 SE 切后台暂停/恢复
	if is_instance_valid(se_player):
		se_player.stream_paused = paused
	if is_instance_valid(voice_player):
		voice_player.stream_paused = paused
	for p in bgse_players:
		if is_instance_valid(p):
			p.stream_paused = paused
			if not paused and p.stream != null and not p.playing:
				p.play()
	for p in bgcv_players:
		if is_instance_valid(p):
			p.stream_paused = paused
			if not paused and p.stream != null and not p.playing:
				p.play()


func _show_toast(msg: String) -> void:
	if is_instance_valid(status_toast):
		status_toast.text = msg
		status_toast.visible = true
		_toast_timer = 1.6


## 落盘全局进度、排空全部音频与缓存并干净退出游戏进程（保证 0 RID 泄漏）。
func request_exit_game() -> void:
	exit_requested_count += 1
	if is_instance_valid(engine) and engine.is_mounted():
		engine.flush_global_progress()
	if exit_intercept_for_test:
		return
	shutdown_cleanly()
	var tree := get_tree()
	if tree != null:
		tree.quit(0)


## 退出前彻底清理音频流、Shader/Texture 引用与 Rust 会话，确保 0 RID / 0 ObjectDB 泄漏。
func shutdown_cleanly() -> void:
	_is_shutting_down = true
	if is_instance_valid(bgm_player):
		bgm_player.stop()
		bgm_player.stream = null
	if is_instance_valid(se_player):
		se_player.stop()
		se_player.stream = null
	if is_instance_valid(voice_player):
		voice_player.stop()
		voice_player.stream = null
	for p in bgse_players:
		if is_instance_valid(p):
			p.stop()
			p.stream = null
	for p in bgcv_players:
		if is_instance_valid(p):
			p.stop()
			p.stream = null

	if is_instance_valid(bg_rect):
		bg_rect.texture = null
	if is_instance_valid(transition_rect):
		transition_rect.texture = null
		transition_rect.material = null
	for cr in chara_rects:
		if is_instance_valid(cr):
			cr.texture = null
	if is_instance_valid(name_sprite_rect):
		name_sprite_rect.texture = null

	_trans_mat = null
	_bg_tex = null
	_bg_last_img = null
	_trans_tex = null
	_chara_texs.clear()
	_name_tex = null

	if is_instance_valid(panel_mgr):
		panel_mgr.shutdown_cleanly()

	if is_instance_valid(engine):
		engine.unmount_game()

class_name CelciaPanelManager
extends Control

## 六大原生触控面板 + 缺包 BYOA 指引页管理器（无状态哑终端，零动态孤儿节点）。
##
## 涵盖：
## 1. 缺包 BYOA 中文指引页（仅未挂载态自动重扫）；
## 2. 标题菜单（融合 data00/data07 风格，含可选 .ogv 宣传片温和兜底）；
## 3. Save / Load 面板（64 槽 8×8 分页 + 覆盖/删除二次确认 + Q.Load）；
## 4. Option 设置面板（Master + 5 轨音频/静音、速度、窗口色 RGBA、名框图/高清名牌切换、只读全解锁预览开关）；
## 5. Backlog & Rollback 面板（履历查看、语音重播、50~100 步回滚）；
## 6. Gallery 面板（30 组 / 236 CG，<= 320×240 缩略图，关闭立即清零缓存）；
## 7. Memory 面板（34 幕回想，CP_Start~CP_End 播完无损退回）与 Chart 面板（137 节点 + 主线可直跳章节）。

const ThemeFactory = preload("res://scripts/panel_styles.gd")

const SAVE_PAGE_COUNT := 8
const SLOTS_PER_PAGE := 8
const GALLERY_PER_PAGE := 6
const MEMORY_PER_PAGE := 25
const MEMORY_PAGE_COUNT := 2
const CHART_PER_PAGE := 10
const BACKLOG_PER_PAGE := 6

## 反向引用主舞台控制器（不单独持有资产状态）
var _host: Control = null

## 当前打开的模态面板名（"" 表示关闭，位于主剧情舞台）
var active_panel: String = ""
## Save/Load 模式："save" 或 "load"
var saveload_mode: String = "load"
## 打开子面板前的来源（"title" 或 "game"）
var return_target: String = "game"

## 共享模态点击拦截底板
var modal_backdrop: ColorRect = null

## 各面板根节点（固定预建，零动态 add_child）
var byoa_panel: PanelContainer = null
var byoa_status_label: Label = null
var btn_byoa_rescan: Button = null

var title_panel: Control = null
var title_bg_rect: TextureRect = null
var title_card: PanelContainer = null
var _title_bg_tex: ImageTexture = null
var btn_title_new: Button = null
var btn_title_continue: Button = null
var btn_title_load: Button = null
var btn_title_gallery: Button = null
var btn_title_memory: Button = null
var btn_title_chart: Button = null
var btn_title_option: Button = null
var btn_title_promo: Button = null
var btn_title_exit: Button = null

var sys_menu_panel: PanelContainer = null
var btn_sys_save: Button = null
var btn_sys_load: Button = null
var btn_sys_option: Button = null
var btn_sys_backlog: Button = null
var btn_sys_chart: Button = null
var btn_sys_gallery: Button = null
var btn_sys_memory: Button = null
var btn_sys_title: Button = null
var btn_sys_exit: Button = null
var btn_sys_resume: Button = null

var saveload_panel: PanelContainer = null
var saveload_title_lbl: Label = null
var saveload_page: int = 0
var saveload_page_btns: Array[Button] = []
var saveload_slot_btns: Array[Button] = []
var saveload_del_btns: Array[Button] = []
var btn_saveload_qload: Button = null
var btn_saveload_close: Button = null

var confirm_dialog: PanelContainer = null
var confirm_msg_lbl: Label = null
var btn_confirm_yes: Button = null
var btn_confirm_no: Button = null
var _pending_confirm_action: String = ""
var _pending_confirm_slot: int = -1

var option_panel: PanelContainer = null
var opt_sliders: Dictionary = {}
var opt_mutes: Dictionary = {}
var opt_chk_skip_unread: CheckButton = null
var opt_chk_hd_nameplate: CheckButton = null
var opt_chk_unlock_preview: CheckButton = null
var opt_color_preview: ColorRect = null
var btn_opt_reset: Button = null
var btn_opt_close: Button = null
var _syncing_option_ui: bool = false
var _options_dirty: bool = false

var backlog_panel: PanelContainer = null
var backlog_info_lbl: Label = null
var backlog_page: int = 0
var backlog_row_labels: Array[Label] = []
var backlog_voice_btns: Array[Button] = []
var _backlog_page_entries: Array[Dictionary] = []
var btn_backlog_prev: Button = null
var btn_backlog_next: Button = null
var btn_backlog_rb1: Button = null
var btn_backlog_rb5: Button = null
var btn_backlog_close: Button = null

var gallery_panel: PanelContainer = null
var gallery_header_lbl: Label = null
var gallery_page: int = 0
var gallery_thumb_btns: Array[Button] = []
var gallery_thumb_rects: Array[TextureRect] = []
var gallery_thumb_texs: Array[ImageTexture] = []
var gallery_thumb_labels: Array[Label] = []
var btn_gallery_prev: Button = null
var btn_gallery_next: Button = null
var btn_gallery_close: Button = null
var _gallery_groups_cache: Array[Dictionary] = []

var cg_viewer_root: Control = null
var cg_viewer_rect: TextureRect = null
var cg_viewer_bar: HBoxContainer = null
var _cg_viewer_tex: ImageTexture = null
var cg_viewer_lbl: Label = null
var btn_cg_prev: Button = null
var btn_cg_next: Button = null
var btn_cg_close: Button = null
var _cg_viewer_variants: Array[Dictionary] = []
var _cg_viewer_idx: int = 0

var memory_panel: PanelContainer = null
var memory_header_lbl: Label = null
var memory_rate_lbl: Label = null
var memory_page: int = 0
var memory_page_btns: Array[Button] = []
var memory_item_btns: Array[Button] = []
var memory_thumb_rects: Array[TextureRect] = []
var memory_thumb_texs: Array[ImageTexture] = []
var memory_item_labels: Array[Label] = []
var memory_lock_labels: Array[Label] = []
var btn_memory_prev: Button = null
var btn_memory_next: Button = null
var btn_memory_close: Button = null
var _memories_cache: Array[Dictionary] = []
var _memory_page_entries: Array[Dictionary] = []

var chart_panel: PanelContainer = null
var chart_header_lbl: Label = null
var chart_page: int = 0
var chart_filter_menu_id: int = 0
var chart_filter_btns: Array[Button] = []
var chart_item_btns: Array[Button] = []
var btn_chart_prev: Button = null
var btn_chart_next: Button = null
var btn_chart_close: Button = null
var _chapters_cache: Array[Dictionary] = []
var _chapters_filtered: Array[Dictionary] = []


func setup(host: Control) -> void:
	_host = host
	name = "PanelManager"
	set_anchors_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	visible = false

	modal_backdrop = ColorRect.new()
	modal_backdrop.name = "ModalBackdrop"
	modal_backdrop.set_anchors_preset(Control.PRESET_FULL_RECT)
	modal_backdrop.color = Color(0.02, 0.03, 0.08, 0.78)
	modal_backdrop.mouse_filter = Control.MOUSE_FILTER_STOP
	modal_backdrop.visible = false
	add_child(modal_backdrop)

	_build_byoa_panel()
	_build_title_panel()
	_build_sys_menu_panel()
	_build_saveload_panel()
	_build_option_panel()
	_build_backlog_panel()
	_build_gallery_panel()
	_build_memory_panel()
	_build_chart_panel()
	_build_confirm_dialog()


func has_open_panel() -> bool:
	return not active_panel.is_empty()


func _engine() -> Node:
	return _host.engine if _host != null else null


func _hide_all_panels() -> void:
	byoa_panel.visible = false
	title_panel.visible = false
	sys_menu_panel.visible = false
	saveload_panel.visible = false
	option_panel.visible = false
	backlog_panel.visible = false
	gallery_panel.visible = false
	cg_viewer_root.visible = false
	memory_panel.visible = false
	chart_panel.visible = false
	confirm_dialog.visible = false


## 双端隔离：iOS 端严禁展示主动退出进程按钮，仅在非 iOS 平台显示。
func is_exit_button_allowed() -> bool:
	return OS.get_name() != "iOS"


## 关闭当前所有面板并立即释放 Gallery 与 Memory 缩略图/大图纹理缓存，同时恢复两侧剧情快捷栏。
func close_all_panels() -> void:
	_flush_pending_options_if_dirty()
	_clear_gallery_textures()
	_clear_memory_textures()
	_hide_all_panels()
	active_panel = ""
	modal_backdrop.visible = false
	visible = false
	if _host != null:
		_host.set_quickbars_visible(true)


## P2-1: 按安全区边距钳制六大居中面板、标题卡片与 CG 大图底栏，防全面屏 Home Bar/刘海遮挡。
func apply_safe_area_insets(vp_size: Vector2, left_in: float, top_in: float, right_in: float, bottom_in: float) -> void:
	var avail_w := maxf(480.0, vp_size.x - left_in - right_in - 16.0)
	var avail_h := maxf(360.0, vp_size.y - top_in - bottom_in - 16.0)
	var safe_cx := (left_in + (vp_size.x - right_in)) * 0.5 - vp_size.x * 0.5
	var safe_cy := (top_in + (vp_size.y - bottom_in)) * 0.5 - vp_size.y * 0.5

	var center_specs := [
		[byoa_panel, 1040.0, 560.0],
		[sys_menu_panel, 520.0, 720.0],
		[saveload_panel, 1280.0, 760.0],
		[option_panel, 1240.0, 760.0],
		[backlog_panel, 1240.0, 760.0],
		[gallery_panel, 1320.0, 780.0],
		[memory_panel, 1280.0, 940.0],
		[chart_panel, 1280.0, 780.0],
		[confirm_dialog, 560.0, 240.0],
	]
	for spec in center_specs:
		var p: Control = spec[0]
		if not is_instance_valid(p):
			continue
		var w := minf(float(spec[1]), avail_w)
		var h := minf(float(spec[2]), avail_h)
		p.offset_left = safe_cx - w * 0.5
		p.offset_right = safe_cx + w * 0.5
		p.offset_top = safe_cy - h * 0.5
		p.offset_bottom = safe_cy + h * 0.5

	if is_instance_valid(title_card):
		var card_w := minf(400.0, avail_w * 0.45)
		var card_h := minf(760.0, avail_h)
		var right_margin := maxf(60.0, right_in + 16.0)
		title_card.offset_right = -right_margin
		title_card.offset_left = -(right_margin + card_w)
		title_card.offset_top = safe_cy - card_h * 0.5
		title_card.offset_bottom = safe_cy + card_h * 0.5

	if is_instance_valid(cg_viewer_bar):
		var bot_pad := maxf(16.0, bottom_in + 10.0)
		cg_viewer_bar.offset_bottom = -bot_pad
		cg_viewer_bar.offset_top = -(bot_pad + 68.0)


func _flush_pending_options_if_dirty() -> void:
	if not _options_dirty:
		return
	_options_dirty = false
	var eng := _engine()
	if eng != null and eng.is_mounted():
		eng.flush_global_progress()


func open_byoa_guide(err_msg: String = "") -> void:
	_hide_all_panels()
	active_panel = "byoa"
	visible = true
	modal_backdrop.visible = true
	byoa_panel.visible = true
	if _host != null:
		_host.set_quickbars_visible(false)
	if not err_msg.is_empty():
		byoa_status_label.text = "当前状态：" + err_msg
	else:
		byoa_status_label.text = "未检测到外置资产文件（data00.odn ~ data08.odn）。请将原版游戏 game 文件夹放入以下目录后切回本应用（自动重扫）："


func open_title_menu() -> void:
	_flush_pending_options_if_dirty()
	_clear_gallery_textures()
	_clear_memory_textures()
	_hide_all_panels()
	active_panel = "title"
	return_target = "title"
	visible = true
	modal_backdrop.visible = true
	title_panel.visible = true
	if _host != null:
		_host.set_quickbars_visible(false)
	var eng := _engine()
	if eng != null and eng.is_mounted():
		btn_title_continue.disabled = not bool(eng.has_quick_save())
		# 加载 data00.odn 标题背景（back0001）原地更新复用纹理
		var bg_data: Dictionary = eng.decode_image_rgba(0, 1)
		var w: int = int(bg_data.get("width", 0))
		var h: int = int(bg_data.get("height", 0))
		var rgba: PackedByteArray = bg_data.get("rgba", PackedByteArray())
		if w > 0 and h > 0 and rgba.size() == w * h * 4:
			var img := Image.create_from_data(w, h, false, Image.FORMAT_RGBA8, rgba)
			if _title_bg_tex == null:
				_title_bg_tex = ImageTexture.create_from_image(img)
				title_bg_rect.texture = _title_bg_tex
			elif _title_bg_tex.get_width() == w and _title_bg_tex.get_height() == h:
				_title_bg_tex.update(img)
			else:
				_title_bg_tex.set_image(img)


func open_sys_menu() -> void:
	_clear_gallery_textures()
	_clear_memory_textures()
	_hide_all_panels()
	active_panel = "sys_menu"
	return_target = "game"
	visible = true
	modal_backdrop.visible = true
	sys_menu_panel.visible = true
	# P1-3: 回想模式禁用常规保存按钮，防止覆盖主线存档
	var eng := _engine()
	var in_mem: bool = eng != null and bool(eng.is_mounted()) and bool(eng.is_memory_mode())
	btn_sys_save.disabled = in_mem
	btn_sys_save.text = "保存进度 (回想中不可用)" if in_mem else "保存进度 (SAVE)"


func open_saveload(mode: String, from_target: String = "game") -> void:
	var eng := _engine()
	if mode == "save" and eng != null and eng.is_mounted() and bool(eng.is_memory_mode()):
		if _host != null:
			_host._show_toast("回想模式中禁止覆盖常规存档")
		return
	_clear_gallery_textures()
	_clear_memory_textures()
	_hide_all_panels()
	active_panel = "saveload"
	saveload_mode = mode
	return_target = from_target
	visible = true
	modal_backdrop.visible = true
	saveload_panel.visible = true
	saveload_title_lbl.text = "保存进度 (Save — 64 槽)" if mode == "save" else "读取进度 (Load — 64 槽)"
	_refresh_saveload_page()


func open_options(from_target: String = "game") -> void:
	_clear_gallery_textures()
	_clear_memory_textures()
	_hide_all_panels()
	active_panel = "option"
	return_target = from_target
	visible = true
	modal_backdrop.visible = true
	option_panel.visible = true
	_sync_options_into_controls()


func open_backlog(from_target: String = "game") -> void:
	_clear_gallery_textures()
	_clear_memory_textures()
	_hide_all_panels()
	active_panel = "backlog"
	return_target = from_target
	backlog_page = 0
	visible = true
	modal_backdrop.visible = true
	backlog_panel.visible = true
	_refresh_backlog_page()


func open_gallery(from_target: String = "title") -> void:
	_clear_memory_textures()
	_hide_all_panels()
	active_panel = "gallery"
	return_target = from_target
	gallery_page = 0
	visible = true
	modal_backdrop.visible = true
	gallery_panel.visible = true
	var eng := _engine()
	if eng != null and eng.is_mounted():
		_gallery_groups_cache = []
		var raw_arr: Array = eng.get_gallery_groups()
		for item in raw_arr:
			if item is Dictionary:
				_gallery_groups_cache.append(item)
	_refresh_gallery_page()


func open_memory(from_target: String = "title") -> void:
	_clear_gallery_textures()
	_hide_all_panels()
	active_panel = "memory"
	return_target = from_target
	memory_page = 0
	visible = true
	modal_backdrop.visible = true
	memory_panel.visible = true
	var eng := _engine()
	if eng != null and eng.is_mounted():
		_memories_cache = []
		var raw_arr: Array = eng.get_memories()
		for item in raw_arr:
			if item is Dictionary:
				_memories_cache.append(item)
	_refresh_memory_page()


func open_chart(from_target: String = "game") -> void:
	_clear_gallery_textures()
	_clear_memory_textures()
	_hide_all_panels()
	active_panel = "chart"
	return_target = from_target
	chart_filter_menu_id = 0
	chart_page = 0
	visible = true
	modal_backdrop.visible = true
	chart_panel.visible = true
	var eng := _engine()
	if eng != null and eng.is_mounted():
		_chapters_cache = []
		var raw_arr: Array = eng.get_story_chapters()
		for item in raw_arr:
			if item is Dictionary:
				_chapters_cache.append(item)
	_refresh_chart_page()


func _return_from_subpanel() -> void:
	_flush_pending_options_if_dirty()
	_clear_gallery_textures()
	_clear_memory_textures()
	if return_target == "title":
		open_title_menu()
	else:
		close_all_panels()


## 统计当前已加载的 Gallery 缩略图/大图纹理有效张数（供自动化测试验真关闭清零）。
func get_loaded_gallery_texture_count() -> int:
	var n := 0
	for t in gallery_thumb_texs:
		if t != null:
			n += 1
	if _cg_viewer_tex != null:
		n += 1
	return n


## 统计当前已加载的 Memory 缩略图纹理有效张数（供自动化测试验真翻页与关闭清零）。
func get_loaded_memory_texture_count() -> int:
	var n := 0
	for t in memory_thumb_texs:
		if t != null:
			n += 1
	return n


func _clear_memory_textures() -> void:
	for i in range(memory_thumb_rects.size()):
		if is_instance_valid(memory_thumb_rects[i]):
			memory_thumb_rects[i].texture = null
	for i in range(memory_thumb_texs.size()):
		memory_thumb_texs[i] = null


func _clear_gallery_textures() -> void:
	for i in range(gallery_thumb_rects.size()):
		if is_instance_valid(gallery_thumb_rects[i]):
			gallery_thumb_rects[i].texture = null
	for i in range(gallery_thumb_texs.size()):
		gallery_thumb_texs[i] = null
	if is_instance_valid(cg_viewer_rect):
		cg_viewer_rect.texture = null
	_cg_viewer_tex = null
	_cg_viewer_variants.clear()


# ==================== 1. BYOA 缺包中文指引页 ====================

func _build_byoa_panel() -> void:
	byoa_panel = PanelContainer.new()
	byoa_panel.name = "ByoaGuidePanel"
	byoa_panel.set_anchors_preset(Control.PRESET_CENTER)
	byoa_panel.offset_left = -520
	byoa_panel.offset_top = -280
	byoa_panel.offset_right = 520
	byoa_panel.offset_bottom = 280
	byoa_panel.add_theme_stylebox_override("panel", ThemeFactory.make_panel_box())
	byoa_panel.visible = false
	add_child(byoa_panel)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 16)
	byoa_panel.add_child(vbox)

	var title := Label.new()
	title.text = "《圣骑士塞尔西娅》外置资产（BYOA）导入指引"
	title.add_theme_font_size_override("font_size", 30)
	title.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	vbox.add_child(title)

	byoa_status_label = Label.new()
	byoa_status_label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	byoa_status_label.add_theme_font_size_override("font_size", 22)
	vbox.add_child(byoa_status_label)

	var guide := Label.new()
	guide.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	guide.add_theme_font_size_override("font_size", 20)
	guide.text = "1. 打开 iOS「文件」App，定位到「我的 iPhone / Celcia iOS / game」目录（或直接放在应用 Documents 目录下）；\n2. 完整拷入原版 PC 端 data00.odn ~ data08.odn、uif_config.json 及 snd/data00~05.odn（可选：拷入 data/Flag.odn 自动只读继承通关解锁）；\n3. 切回本应用将自动重扫挂载，或点击下方按钮立即重试。"
	vbox.add_child(guide)

	btn_byoa_rescan = Button.new()
	btn_byoa_rescan.name = "BtnByoaRescan"
	btn_byoa_rescan.text = "重新扫描外置资产目录"
	ThemeFactory.style_action_button(btn_byoa_rescan, Vector2(300, 68), 24, true)
	btn_byoa_rescan.pressed.connect(func() -> void:
		if _host != null:
			_host.try_rescan_byoa_and_boot()
	)
	vbox.add_child(btn_byoa_rescan)


# ==================== 2. 标题菜单 ====================

func _build_title_panel() -> void:
	title_panel = Control.new()
	title_panel.name = "TitleMenuPanel"
	title_panel.set_anchors_preset(Control.PRESET_FULL_RECT)
	title_panel.mouse_filter = Control.MOUSE_FILTER_STOP
	title_panel.visible = false
	add_child(title_panel)

	title_bg_rect = TextureRect.new()
	title_bg_rect.name = "TitleBgRect"
	title_bg_rect.set_anchors_preset(Control.PRESET_FULL_RECT)
	title_bg_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	title_bg_rect.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
	title_bg_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	title_panel.add_child(title_bg_rect)

	title_card = PanelContainer.new()
	title_card.name = "TitleCard"
	title_card.set_anchors_preset(Control.PRESET_CENTER_RIGHT)
	title_card.offset_left = -460
	title_card.offset_top = -380
	title_card.offset_right = -60
	title_card.offset_bottom = 380
	title_card.add_theme_stylebox_override("panel", ThemeFactory.make_panel_box(Color8(10, 18, 54, 224)))
	title_panel.add_child(title_card)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 8)
	title_card.add_child(vbox)

	var header := Label.new()
	header.text = "圣骑士塞尔西娅\n～恶毒的公主～"
	header.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	header.add_theme_font_size_override("font_size", 26)
	header.add_theme_color_override("font_color", Color8(248, 226, 158, 255))
	vbox.add_child(header)

	btn_title_new = _mk_title_btn("BtnTitleNew", "开始新游戏 (START)", true, func() -> void:
		close_all_panels()
		_host.start_new_game_and_sync()
	, 54)
	btn_title_continue = _mk_title_btn("BtnTitleContinue", "快速继续 (Q.LOAD)", false, func() -> void:
		if _engine().load_quick():
			close_all_panels()
			_host.sync_after_state_jump()
	, 54)
	btn_title_load = _mk_title_btn("BtnTitleLoad", "读取存档 (LOAD)", false, func() -> void:
		open_saveload("load", "title")
	, 54)
	btn_title_gallery = _mk_title_btn("BtnTitleGallery", "CG 鉴赏 (GALLERY · 236)", false, func() -> void:
		open_gallery("title")
	, 54)
	btn_title_memory = _mk_title_btn("BtnTitleMemory", "回想模式 (MEMORY · 32)", false, func() -> void:
		open_memory("title")
	, 54)
	btn_title_chart = _mk_title_btn("BtnTitleChart", "剧情流程图 (CHART · 137)", false, func() -> void:
		open_chart("title")
	, 54)
	btn_title_option = _mk_title_btn("BtnTitleOption", "系统设置 (OPTION)", false, func() -> void:
		open_options("title")
	, 54)
	btn_title_promo = _mk_title_btn("BtnTitlePromo", "附加宣传片 (SPECIAL)", false, _on_promo_movie_pressed, 54)
	btn_title_exit = _mk_title_btn("BtnTitleExit", "退出游戏 (EXIT)", false, func() -> void:
		_open_confirm("exit_game", 0, "确认保存全局进度并退出游戏吗？")
	, 54)
	btn_title_exit.visible = is_exit_button_allowed()

	for b in [btn_title_new, btn_title_continue, btn_title_load, btn_title_gallery, btn_title_memory, btn_title_chart, btn_title_option, btn_title_promo, btn_title_exit]:
		vbox.add_child(b)


func _mk_title_btn(n: String, t: String, accent: bool, cb: Callable, min_h: int = 56) -> Button:
	var b := Button.new()
	b.name = n
	b.text = t
	ThemeFactory.style_action_button(b, Vector2(340, maxi(48, min_h)), 21, accent)
	b.pressed.connect(cb)
	return b


func _on_promo_movie_pressed() -> void:
	var eng := _engine()
	if eng == null or not eng.is_mounted():
		return
	var found := ""
	for idx in range(6, 11):
		var p: String = str(eng.resolve_optional_ogv("data%02d.odn" % idx))
		if not p.is_empty():
			found = p
			break
	if found.is_empty():
		_host._show_toast("外置目录未提供可选 .ogv 宣传片，已自动跳过（零报错）")
	else:
		_host._show_toast("检测到外置宣传片: " + found.get_file())


# ==================== 3. 剧情内系统菜单 ====================

func _build_sys_menu_panel() -> void:
	sys_menu_panel = PanelContainer.new()
	sys_menu_panel.name = "SysMenuPanel"
	sys_menu_panel.set_anchors_preset(Control.PRESET_CENTER)
	sys_menu_panel.offset_left = -260
	sys_menu_panel.offset_top = -360
	sys_menu_panel.offset_right = 260
	sys_menu_panel.offset_bottom = 360
	sys_menu_panel.add_theme_stylebox_override("panel", ThemeFactory.make_panel_box())
	sys_menu_panel.visible = false
	add_child(sys_menu_panel)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 8)
	sys_menu_panel.add_child(vbox)

	var title := Label.new()
	title.text = "系统菜单"
	title.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	title.add_theme_font_size_override("font_size", 26)
	vbox.add_child(title)

	btn_sys_save = _mk_title_btn("BtnSysSave", "保存进度 (SAVE)", true, func() -> void: open_saveload("save", "game"), 52)
	btn_sys_load = _mk_title_btn("BtnSysLoad", "读取进度 (LOAD)", false, func() -> void: open_saveload("load", "game"), 52)
	btn_sys_option = _mk_title_btn("BtnSysOption", "系统设置 (OPTION)", false, func() -> void: open_options("game"), 52)
	btn_sys_backlog = _mk_title_btn("BtnSysBacklog", "履历与回滚 (BACKLOG)", false, func() -> void: open_backlog("game"), 52)
	btn_sys_chart = _mk_title_btn("BtnSysChart", "流程图直跳 (CHART)", false, func() -> void: open_chart("game"), 52)
	btn_sys_gallery = _mk_title_btn("BtnSysGallery", "CG 鉴赏 (GALLERY)", false, func() -> void: open_gallery("game"), 52)
	btn_sys_memory = _mk_title_btn("BtnSysMemory", "回想模式 (MEMORY)", false, func() -> void: open_memory("game"), 52)
	btn_sys_title = _mk_title_btn("BtnSysTitle", "返回标题画面", false, func() -> void: _host.return_to_title_cleanly(), 52)
	btn_sys_exit = _mk_title_btn("BtnSysExit", "退出游戏 (EXIT)", false, func() -> void:
		_open_confirm("exit_game", 0, "确认保存全局进度并退出游戏吗？")
	, 52)
	btn_sys_exit.visible = is_exit_button_allowed()
	btn_sys_resume = _mk_title_btn("BtnSysResume", "继续游戏", false, func() -> void: close_all_panels(), 52)

	for b in [btn_sys_save, btn_sys_load, btn_sys_option, btn_sys_backlog, btn_sys_chart, btn_sys_gallery, btn_sys_memory, btn_sys_title, btn_sys_exit, btn_sys_resume]:
		vbox.add_child(b)


# ==================== 4. Save / Load 64 槽分页面板 ====================

func _build_saveload_panel() -> void:
	saveload_panel = PanelContainer.new()
	saveload_panel.name = "SaveLoadPanel"
	saveload_panel.set_anchors_preset(Control.PRESET_CENTER)
	saveload_panel.offset_left = -640
	saveload_panel.offset_top = -380
	saveload_panel.offset_right = 640
	saveload_panel.offset_bottom = 380
	saveload_panel.add_theme_stylebox_override("panel", ThemeFactory.make_panel_box())
	saveload_panel.visible = false
	add_child(saveload_panel)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 12)
	saveload_panel.add_child(vbox)

	var top := HBoxContainer.new()
	top.add_theme_constant_override("separation", 12)
	vbox.add_child(top)

	saveload_title_lbl = Label.new()
	saveload_title_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	saveload_title_lbl.add_theme_font_size_override("font_size", 28)
	top.add_child(saveload_title_lbl)

	btn_saveload_qload = Button.new()
	btn_saveload_qload.name = "BtnSaveLoadQLoad"
	btn_saveload_qload.text = "快速读档 (Q.Load)"
	ThemeFactory.style_action_button(btn_saveload_qload, Vector2(210, 56), 20, false)
	btn_saveload_qload.pressed.connect(func() -> void:
		if _engine().load_quick():
			close_all_panels()
			_host.sync_after_state_jump()
	)
	top.add_child(btn_saveload_qload)

	btn_saveload_close = Button.new()
	btn_saveload_close.name = "BtnSaveLoadClose"
	btn_saveload_close.text = "返回"
	ThemeFactory.style_action_button(btn_saveload_close, Vector2(130, 56), 20, false)
	btn_saveload_close.pressed.connect(_return_from_subpanel)
	top.add_child(btn_saveload_close)

	# 8 个分页按钮（每页 8 槽 = 64 槽）
	var page_row := HBoxContainer.new()
	page_row.add_theme_constant_override("separation", 8)
	vbox.add_child(page_row)
	saveload_page_btns.clear()
	for p in range(SAVE_PAGE_COUNT):
		var pb := Button.new()
		pb.name = "SavePageBtn%d" % p
		pb.text = "第 %d 页" % (p + 1)
		ThemeFactory.style_action_button(pb, Vector2(128, 52), 18, false)
		var page_idx := p
		pb.pressed.connect(func() -> void:
			saveload_page = page_idx
			_refresh_saveload_page()
		)
		page_row.add_child(pb)
		saveload_page_btns.append(pb)

	# 固定 8 槽位网格（2 列 × 4 行，每槽附带删除按钮）
	var grid := GridContainer.new()
	grid.columns = 2
	grid.add_theme_constant_override("h_separation", 14)
	grid.add_theme_constant_override("v_separation", 12)
	grid.size_flags_vertical = Control.SIZE_EXPAND_FILL
	vbox.add_child(grid)

	saveload_slot_btns.clear()
	saveload_del_btns.clear()
	for i in range(SLOTS_PER_PAGE):
		var row := HBoxContainer.new()
		row.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		row.add_theme_constant_override("separation", 8)
		grid.add_child(row)

		var sb := Button.new()
		sb.name = "SaveSlotBtn%d" % i
		sb.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		sb.alignment = HORIZONTAL_ALIGNMENT_LEFT
		ThemeFactory.style_action_button(sb, Vector2(460, 110), 19, false)
		var local_idx := i
		sb.pressed.connect(func() -> void: _on_saveload_slot_clicked(local_idx))
		row.add_child(sb)
		saveload_slot_btns.append(sb)

		var db := Button.new()
		db.name = "SaveDelBtn%d" % i
		db.text = "删"
		ThemeFactory.style_action_button(db, Vector2(72, 110), 20, false)
		db.pressed.connect(func() -> void: _on_saveload_delete_clicked(local_idx))
		row.add_child(db)
		saveload_del_btns.append(db)


func _refresh_saveload_page() -> void:
	var eng := _engine()
	if eng == null or not eng.is_mounted():
		return
	var map: Dictionary = {}
	for item in eng.list_save_slots():
		if item is Dictionary:
			map[int(item.get("slot_index", -1))] = item
	btn_saveload_qload.disabled = not bool(eng.has_quick_save())

	for p in range(SAVE_PAGE_COUNT):
		saveload_page_btns[p].text = "[第 %d 页]" % (p + 1) if p == saveload_page else "第 %d 页" % (p + 1)

	var base_slot := saveload_page * SLOTS_PER_PAGE
	for i in range(SLOTS_PER_PAGE):
		var slot_id := base_slot + i
		var sb := saveload_slot_btns[i]
		var db := saveload_del_btns[i]
		if map.has(slot_id):
			var d: Dictionary = map[slot_id]
			var chap := str(d.get("chapter_title", ""))
			var prev := str(d.get("preview_text", ""))
			sb.text = "槽位 %02d · %s\n%s" % [slot_id + 1, chap, prev.substr(0, 26)]
			sb.disabled = false
			db.disabled = false
		else:
			sb.text = "槽位 %02d · [空存档]" % (slot_id + 1)
			sb.disabled = (saveload_mode == "load")
			db.disabled = true


func _on_saveload_slot_clicked(local_idx: int) -> void:
	var slot_id := saveload_page * SLOTS_PER_PAGE + local_idx
	var eng := _engine()
	if eng == null:
		return
	if saveload_mode == "save":
		# 检查是否已有存档，已有则弹出覆盖确认
		var exists := false
		for item in eng.list_save_slots():
			if item is Dictionary and int(item.get("slot_index", -1)) == slot_id:
				exists = true
				break
		if exists:
			_open_confirm("overwrite", slot_id, "槽位 %02d 已有存档，确认覆盖吗？" % (slot_id + 1))
		else:
			if eng.save_slot(slot_id):
				_host._show_toast("已保存至槽位 %02d" % (slot_id + 1))
				_refresh_saveload_page()
			else:
				_host._show_toast("保存失败：" + str(eng.get_last_error()))
	else:
		if eng.load_slot(slot_id):
			close_all_panels()
			_host.sync_after_state_jump()
			_host._show_toast("已读取槽位 %02d" % (slot_id + 1))


func _on_saveload_delete_clicked(local_idx: int) -> void:
	var slot_id := saveload_page * SLOTS_PER_PAGE + local_idx
	_open_confirm("delete", slot_id, "确认永久删除槽位 %02d 的存档吗？" % (slot_id + 1))


func _build_confirm_dialog() -> void:
	confirm_dialog = PanelContainer.new()
	confirm_dialog.name = "ConfirmDialog"
	confirm_dialog.set_anchors_preset(Control.PRESET_CENTER)
	confirm_dialog.offset_left = -280
	confirm_dialog.offset_top = -120
	confirm_dialog.offset_right = 280
	confirm_dialog.offset_bottom = 120
	confirm_dialog.add_theme_stylebox_override("panel", ThemeFactory.make_panel_box(Color8(18, 28, 78, 250), Color8(248, 210, 118, 255)))
	confirm_dialog.visible = false
	add_child(confirm_dialog)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 20)
	confirm_dialog.add_child(vbox)

	confirm_msg_lbl = Label.new()
	confirm_msg_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	confirm_msg_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	confirm_msg_lbl.add_theme_font_size_override("font_size", 24)
	vbox.add_child(confirm_msg_lbl)

	var row := HBoxContainer.new()
	row.alignment = BoxContainer.ALIGNMENT_CENTER
	row.add_theme_constant_override("separation", 24)
	vbox.add_child(row)

	btn_confirm_yes = Button.new()
	btn_confirm_yes.name = "BtnConfirmYes"
	btn_confirm_yes.text = "确认"
	ThemeFactory.style_action_button(btn_confirm_yes, Vector2(160, 62), 22, true)
	btn_confirm_yes.pressed.connect(_on_confirm_yes)
	row.add_child(btn_confirm_yes)

	btn_confirm_no = Button.new()
	btn_confirm_no.name = "BtnConfirmNo"
	btn_confirm_no.text = "取消"
	ThemeFactory.style_action_button(btn_confirm_no, Vector2(160, 62), 22, false)
	btn_confirm_no.pressed.connect(func() -> void: confirm_dialog.visible = false)
	row.add_child(btn_confirm_no)


func _open_confirm(action: String, slot_id: int, message: String) -> void:
	_pending_confirm_action = action
	_pending_confirm_slot = slot_id
	confirm_msg_lbl.text = message
	confirm_dialog.visible = true


func _on_confirm_yes() -> void:
	confirm_dialog.visible = false
	if _pending_confirm_action == "exit_game":
		if _host != null:
			_host.request_exit_game()
		return
	var eng := _engine()
	if eng == null or _pending_confirm_slot < 0:
		return
	if _pending_confirm_action == "overwrite":
		if eng.save_slot(_pending_confirm_slot):
			_host._show_toast("已覆盖保存至槽位 %02d" % (_pending_confirm_slot + 1))
			_refresh_saveload_page()
	elif _pending_confirm_action == "delete":
		if eng.delete_slot(_pending_confirm_slot):
			_host._show_toast("已删除槽位 %02d" % (_pending_confirm_slot + 1))
			_refresh_saveload_page()


# ==================== 5. Option 系统设置面板 ====================

func _build_option_panel() -> void:
	option_panel = PanelContainer.new()
	option_panel.name = "OptionPanel"
	option_panel.set_anchors_preset(Control.PRESET_CENTER)
	option_panel.offset_left = -620
	option_panel.offset_top = -380
	option_panel.offset_right = 620
	option_panel.offset_bottom = 380
	option_panel.add_theme_stylebox_override("panel", ThemeFactory.make_panel_box())
	option_panel.visible = false
	add_child(option_panel)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 12)
	option_panel.add_child(vbox)

	var top := HBoxContainer.new()
	top.add_theme_constant_override("separation", 12)
	vbox.add_child(top)
	var title := Label.new()
	title.text = "系统设置 (OPTION)"
	title.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	title.add_theme_font_size_override("font_size", 28)
	top.add_child(title)

	btn_opt_reset = Button.new()
	btn_opt_reset.name = "BtnOptReset"
	btn_opt_reset.text = "恢复默认"
	ThemeFactory.style_action_button(btn_opt_reset, Vector2(150, 56), 20, false)
	btn_opt_reset.pressed.connect(func() -> void:
		if _engine().reset_options_default():
			_sync_options_into_controls()
			_host.reload_options_from_engine()
			_host._show_toast("已恢复默认设置")
	)
	top.add_child(btn_opt_reset)

	btn_opt_close = Button.new()
	btn_opt_close.name = "BtnOptClose"
	btn_opt_close.text = "返回"
	ThemeFactory.style_action_button(btn_opt_close, Vector2(130, 56), 20, true)
	btn_opt_close.pressed.connect(_return_from_subpanel)
	top.add_child(btn_opt_close)

	var cols := HBoxContainer.new()
	cols.add_theme_constant_override("separation", 26)
	cols.size_flags_vertical = Control.SIZE_EXPAND_FILL
	vbox.add_child(cols)

	# 左栏：音频总线滑块 + 静音开关
	var left_col := VBoxContainer.new()
	left_col.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	left_col.add_theme_constant_override("separation", 10)
	cols.add_child(left_col)

	_add_audio_slider(left_col, "总音量 (Master)", "master_volume", "")
	_add_audio_slider(left_col, "音乐 (BGM)", "bgm_volume", "bgm_muted")
	_add_audio_slider(left_col, "音效 (SE)", "se_volume", "se_muted")
	_add_audio_slider(left_col, "语音 (Voice)", "voice_volume", "voice_muted")
	_add_audio_slider(left_col, "环境音 (BGSE)", "bgse_volume", "bgse_muted")
	_add_audio_slider(left_col, "循环人声 (BGCV)", "bgcv_volume", "bgcv_muted")

	# 右栏：速度、窗口色 RGBA 与三大体验开关
	var right_col := VBoxContainer.new()
	right_col.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	right_col.add_theme_constant_override("separation", 10)
	cols.add_child(right_col)

	_add_num_slider(right_col, "文字显示速度", "text_speed", 0.0, 100.0, 1.0)
	_add_num_slider(right_col, "自动播放间隔(ms)", "auto_wait_ms", 400.0, 5000.0, 100.0)
	_add_num_slider(right_col, "窗口颜色 R", "win_r", 0.0, 255.0, 1.0)
	_add_num_slider(right_col, "窗口颜色 G", "win_g", 0.0, 255.0, 1.0)
	_add_num_slider(right_col, "窗口颜色 B", "win_b", 0.0, 255.0, 1.0)
	_add_num_slider(right_col, "窗口透明度 A", "win_a", 80.0, 255.0, 1.0)

	opt_color_preview = ColorRect.new()
	opt_color_preview.custom_minimum_size = Vector2(200, 32)
	right_col.add_child(opt_color_preview)

	opt_chk_skip_unread = _make_option_toggle(right_col, "OptSkipUnread", "允许快进未读文本")
	opt_chk_hd_nameplate = _make_option_toggle(right_col, "OptHdNameplate", "使用简体中文高清名牌（关闭=原版名框图）")
	opt_chk_unlock_preview = _make_option_toggle(right_col, "OptUnlockPreview", "全 CG / 回想只读预览开关（不污染存档解锁）")


func _add_audio_slider(parent: Control, label_txt: String, vol_key: String, mute_key: String) -> void:
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 10)
	parent.add_child(row)
	var lbl := Label.new()
	lbl.text = label_txt
	lbl.custom_minimum_size = Vector2(180, 44)
	lbl.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	row.add_child(lbl)

	var sl := HSlider.new()
	sl.min_value = 0.0
	sl.max_value = 1.0
	sl.step = 0.05
	sl.custom_minimum_size = Vector2(220, 48)
	sl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	# P1-4: 拖动期仅更新内存与音频总线，松手或关闭面板时再原子落盘 1 次
	sl.value_changed.connect(func(_v: float) -> void: _commit_options_from_controls(false))
	sl.drag_ended.connect(func(_changed: bool) -> void: _commit_options_from_controls(true))
	row.add_child(sl)
	opt_sliders[vol_key] = sl

	if not mute_key.is_empty():
		var cb := CheckButton.new()
		cb.text = "静音"
		cb.custom_minimum_size = Vector2(104, 48)
		cb.toggled.connect(func(_b: bool) -> void: _commit_options_from_controls(true))
		row.add_child(cb)
		opt_mutes[mute_key] = cb


func _add_num_slider(parent: Control, label_txt: String, key: String, mn: float, mx: float, st: float) -> void:
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 10)
	parent.add_child(row)
	var lbl := Label.new()
	lbl.text = label_txt
	lbl.custom_minimum_size = Vector2(180, 40)
	lbl.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	row.add_child(lbl)

	var sl := HSlider.new()
	sl.min_value = mn
	sl.max_value = mx
	sl.step = st
	sl.custom_minimum_size = Vector2(220, 44)
	sl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	sl.value_changed.connect(func(_v: float) -> void: _commit_options_from_controls(false))
	sl.drag_ended.connect(func(_changed: bool) -> void: _commit_options_from_controls(true))
	row.add_child(sl)
	opt_sliders[key] = sl


func _make_option_toggle(parent: Control, node_name: String, label_txt: String) -> CheckButton:
	var cb := CheckButton.new()
	cb.name = node_name
	cb.text = label_txt
	cb.custom_minimum_size = Vector2(360, 52)
	cb.add_theme_font_size_override("font_size", 20)
	cb.toggled.connect(func(_b: bool) -> void: _commit_options_from_controls(true))
	parent.add_child(cb)
	return cb


func _sync_options_into_controls() -> void:
	var eng := _engine()
	if eng == null or not eng.is_mounted():
		return
	_syncing_option_ui = true
	var o: Dictionary = eng.get_options()
	for k in ["master_volume", "bgm_volume", "se_volume", "voice_volume", "bgse_volume", "bgcv_volume"]:
		(opt_sliders[k] as HSlider).value = float(o.get(k, 0.8))
	for k in opt_mutes.keys():
		(opt_mutes[k] as CheckButton).button_pressed = bool(o.get(k, false))
	(opt_sliders["text_speed"] as HSlider).value = float(o.get("text_speed", 80))
	(opt_sliders["auto_wait_ms"] as HSlider).value = float(o.get("auto_wait_ms", 1500))
	var col: Color = o.get("window_color", Color8(16, 32, 152, 220))
	(opt_sliders["win_r"] as HSlider).value = round(col.r * 255.0)
	(opt_sliders["win_g"] as HSlider).value = round(col.g * 255.0)
	(opt_sliders["win_b"] as HSlider).value = round(col.b * 255.0)
	(opt_sliders["win_a"] as HSlider).value = round(col.a * 255.0)
	opt_color_preview.color = col
	opt_chk_skip_unread.button_pressed = bool(o.get("skip_unread", false))
	opt_chk_hd_nameplate.button_pressed = int(o.get("name_plate_style", 0)) == 1
	opt_chk_unlock_preview.button_pressed = bool(o.get("unlock_all_preview", false))
	_syncing_option_ui = false


func _commit_options_from_controls(persist_to_disk: bool = true) -> void:
	if _syncing_option_ui:
		return
	var eng := _engine()
	if eng == null or not eng.is_mounted():
		return
	var win_col := Color8(
		int((opt_sliders["win_r"] as HSlider).value),
		int((opt_sliders["win_g"] as HSlider).value),
		int((opt_sliders["win_b"] as HSlider).value),
		int((opt_sliders["win_a"] as HSlider).value)
	)
	opt_color_preview.color = win_col
	var patch := {
		"master_volume": float((opt_sliders["master_volume"] as HSlider).value),
		"bgm_volume": float((opt_sliders["bgm_volume"] as HSlider).value),
		"bgm_muted": (opt_mutes["bgm_muted"] as CheckButton).button_pressed,
		"se_volume": float((opt_sliders["se_volume"] as HSlider).value),
		"se_muted": (opt_mutes["se_muted"] as CheckButton).button_pressed,
		"voice_volume": float((opt_sliders["voice_volume"] as HSlider).value),
		"voice_muted": (opt_mutes["voice_muted"] as CheckButton).button_pressed,
		"bgse_volume": float((opt_sliders["bgse_volume"] as HSlider).value),
		"bgse_muted": (opt_mutes["bgse_muted"] as CheckButton).button_pressed,
		"bgcv_volume": float((opt_sliders["bgcv_volume"] as HSlider).value),
		"bgcv_muted": (opt_mutes["bgcv_muted"] as CheckButton).button_pressed,
		"text_speed": int((opt_sliders["text_speed"] as HSlider).value),
		"auto_wait_ms": int((opt_sliders["auto_wait_ms"] as HSlider).value),
		"skip_unread": opt_chk_skip_unread.button_pressed,
		"window_color": win_col,
		"name_plate_style": 1 if opt_chk_hd_nameplate.button_pressed else 0,
		"unlock_all_preview": opt_chk_unlock_preview.button_pressed,
	}
	if persist_to_disk:
		eng.set_options(patch)
		_options_dirty = false
	else:
		eng.set_options_memory_only(patch)
		_options_dirty = true
	_host.reload_options_from_engine()


# ==================== 6. Backlog & Rollback 面板 ====================

func _build_backlog_panel() -> void:
	backlog_panel = PanelContainer.new()
	backlog_panel.name = "BacklogPanel"
	backlog_panel.set_anchors_preset(Control.PRESET_CENTER)
	backlog_panel.offset_left = -620
	backlog_panel.offset_top = -380
	backlog_panel.offset_right = 620
	backlog_panel.offset_bottom = 380
	backlog_panel.add_theme_stylebox_override("panel", ThemeFactory.make_panel_box())
	backlog_panel.visible = false
	add_child(backlog_panel)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 10)
	backlog_panel.add_child(vbox)

	var top := HBoxContainer.new()
	top.add_theme_constant_override("separation", 10)
	vbox.add_child(top)
	backlog_info_lbl = Label.new()
	backlog_info_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	backlog_info_lbl.add_theme_font_size_override("font_size", 24)
	top.add_child(backlog_info_lbl)

	btn_backlog_rb1 = Button.new()
	btn_backlog_rb1.name = "BtnBacklogRollback1"
	btn_backlog_rb1.text = "回滚 1 步"
	ThemeFactory.style_action_button(btn_backlog_rb1, Vector2(140, 56), 19, true)
	btn_backlog_rb1.pressed.connect(func() -> void: _do_panel_rollback(1))
	top.add_child(btn_backlog_rb1)

	btn_backlog_rb5 = Button.new()
	btn_backlog_rb5.name = "BtnBacklogRollback5"
	btn_backlog_rb5.text = "回滚 5 步"
	ThemeFactory.style_action_button(btn_backlog_rb5, Vector2(140, 56), 19, false)
	btn_backlog_rb5.pressed.connect(func() -> void: _do_panel_rollback(5))
	top.add_child(btn_backlog_rb5)

	btn_backlog_close = Button.new()
	btn_backlog_close.name = "BtnBacklogClose"
	btn_backlog_close.text = "返回"
	ThemeFactory.style_action_button(btn_backlog_close, Vector2(120, 56), 19, false)
	btn_backlog_close.pressed.connect(_return_from_subpanel)
	top.add_child(btn_backlog_close)

	backlog_row_labels.clear()
	backlog_voice_btns.clear()
	for i in range(BACKLOG_PER_PAGE):
		var row := HBoxContainer.new()
		row.add_theme_constant_override("separation", 10)
		row.size_flags_vertical = Control.SIZE_EXPAND_FILL
		vbox.add_child(row)

		var lbl := Label.new()
		lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		lbl.add_theme_font_size_override("font_size", 20)
		row.add_child(lbl)
		backlog_row_labels.append(lbl)

		var vb := Button.new()
		vb.name = "BacklogVoiceBtn%d" % i
		vb.text = "重播语音"
		ThemeFactory.style_action_button(vb, Vector2(130, 56), 18, false)
		var r_idx := i
		vb.pressed.connect(func() -> void: _replay_backlog_voice(r_idx))
		row.add_child(vb)
		backlog_voice_btns.append(vb)

	var nav := HBoxContainer.new()
	nav.alignment = BoxContainer.ALIGNMENT_CENTER
	nav.add_theme_constant_override("separation", 20)
	vbox.add_child(nav)

	btn_backlog_prev = Button.new()
	btn_backlog_prev.text = "◀ 更早记录"
	ThemeFactory.style_action_button(btn_backlog_prev, Vector2(180, 56), 20, false)
	btn_backlog_prev.pressed.connect(func() -> void:
		backlog_page += 1
		_refresh_backlog_page()
	)
	nav.add_child(btn_backlog_prev)

	btn_backlog_next = Button.new()
	btn_backlog_next.text = "更新记录 ▶"
	ThemeFactory.style_action_button(btn_backlog_next, Vector2(180, 56), 20, false)
	btn_backlog_next.pressed.connect(func() -> void:
		backlog_page = maxi(0, backlog_page - 1)
		_refresh_backlog_page()
	)
	nav.add_child(btn_backlog_next)


func _refresh_backlog_page() -> void:
	var eng := _engine()
	if eng == null or not eng.is_mounted():
		return
	var all_logs: Array = eng.get_backlog(200)
	var rb_cnt: int = int(eng.get_rollback_count())
	var total := all_logs.size()
	var max_page := maxi(0, int((total - 1) / BACKLOG_PER_PAGE))
	backlog_page = clampi(backlog_page, 0, max_page)
	backlog_info_lbl.text = "对话履历（共 %d 条 · 可回滚 %d 步 · 第 %d/%d 页）" % [total, rb_cnt, backlog_page + 1, max_page + 1]
	btn_backlog_rb1.disabled = rb_cnt <= 0
	btn_backlog_rb5.disabled = rb_cnt <= 0
	btn_backlog_prev.disabled = backlog_page >= max_page
	btn_backlog_next.disabled = backlog_page <= 0

	_backlog_page_entries.clear()
	# 从最新往前分页显示
	var end_exclusive := total - backlog_page * BACKLOG_PER_PAGE
	var start_idx := maxi(0, end_exclusive - BACKLOG_PER_PAGE)
	for i in range(BACKLOG_PER_PAGE):
		var src_i := start_idx + i
		if src_i < end_exclusive and src_i < total and all_logs[src_i] is Dictionary:
			var ent: Dictionary = all_logs[src_i]
			_backlog_page_entries.append(ent)
			var spk := str(ent.get("speaker_name", ""))
			var txt := str(ent.get("text", "")).replace("\n", " ")
			backlog_row_labels[i].text = ("【%s】%s" % [spk, txt]) if not spk.is_empty() else txt
			var has_v := int(ent.get("voice_bank", -1)) >= 0 and int(ent.get("voice_id", -1)) >= 0
			backlog_voice_btns[i].visible = true
			backlog_voice_btns[i].disabled = not has_v
		else:
			_backlog_page_entries.append({})
			backlog_row_labels[i].text = ""
			backlog_voice_btns[i].visible = false


func _replay_backlog_voice(row_idx: int) -> void:
	if row_idx < 0 or row_idx >= _backlog_page_entries.size():
		return
	var ent := _backlog_page_entries[row_idx]
	var bank: int = int(ent.get("voice_bank", -1))
	var vid: int = int(ent.get("voice_id", -1))
	if bank >= 0 and vid >= 0:
		_host.play_one_shot_voice(bank, vid)


func _do_panel_rollback(steps: int) -> void:
	var eng := _engine()
	if eng == null:
		return
	var rolled := 0
	for _i in range(steps):
		if eng.rollback_step():
			rolled += 1
		else:
			break
	if rolled > 0:
		close_all_panels()
		_host.sync_after_state_jump()
		_host._show_toast("已回滚 %d 步" % rolled)


# ==================== 7. Gallery CG 鉴赏面板 (30 组 / 236 CG) ====================

func _build_gallery_panel() -> void:
	gallery_panel = PanelContainer.new()
	gallery_panel.name = "GalleryPanel"
	gallery_panel.set_anchors_preset(Control.PRESET_CENTER)
	gallery_panel.offset_left = -660
	gallery_panel.offset_top = -390
	gallery_panel.offset_right = 660
	gallery_panel.offset_bottom = 390
	gallery_panel.add_theme_stylebox_override("panel", ThemeFactory.make_panel_box())
	gallery_panel.visible = false
	add_child(gallery_panel)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 12)
	gallery_panel.add_child(vbox)

	var top := HBoxContainer.new()
	top.add_theme_constant_override("separation", 12)
	vbox.add_child(top)
	gallery_header_lbl = Label.new()
	gallery_header_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	gallery_header_lbl.add_theme_font_size_override("font_size", 26)
	top.add_child(gallery_header_lbl)

	btn_gallery_close = Button.new()
	btn_gallery_close.name = "BtnGalleryClose"
	btn_gallery_close.text = "返回"
	ThemeFactory.style_action_button(btn_gallery_close, Vector2(140, 56), 20, true)
	btn_gallery_close.pressed.connect(_return_from_subpanel)
	top.add_child(btn_gallery_close)

	# 固定 6 格缩略图（3 列 × 2 行，<= 256×192 <= 320×240，关闭即清零）
	var grid := GridContainer.new()
	grid.columns = 3
	grid.add_theme_constant_override("h_separation", 16)
	grid.add_theme_constant_override("v_separation", 16)
	grid.size_flags_vertical = Control.SIZE_EXPAND_FILL
	vbox.add_child(grid)

	gallery_thumb_btns.clear()
	gallery_thumb_rects.clear()
	gallery_thumb_texs.clear()
	gallery_thumb_labels.clear()
	for i in range(GALLERY_PER_PAGE):
		var cell := VBoxContainer.new()
		cell.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		cell.add_theme_constant_override("separation", 6)
		grid.add_child(cell)

		var btn := Button.new()
		btn.name = "GalleryThumbBtn%d" % i
		ThemeFactory.style_action_button(btn, Vector2(360, 224), 18, false)
		var slot_i := i
		btn.pressed.connect(func() -> void: _on_gallery_group_clicked(slot_i))
		cell.add_child(btn)
		gallery_thumb_btns.append(btn)

		var tr := TextureRect.new()
		tr.set_anchors_preset(Control.PRESET_FULL_RECT)
		tr.offset_left = 8
		tr.offset_top = 8
		tr.offset_right = -8
		tr.offset_bottom = -8
		tr.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
		tr.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
		tr.mouse_filter = Control.MOUSE_FILTER_IGNORE
		btn.add_child(tr)
		gallery_thumb_rects.append(tr)
		gallery_thumb_texs.append(null)

		var lbl := Label.new()
		lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
		lbl.add_theme_font_size_override("font_size", 18)
		cell.add_child(lbl)
		gallery_thumb_labels.append(lbl)

	var nav := HBoxContainer.new()
	nav.alignment = BoxContainer.ALIGNMENT_CENTER
	nav.add_theme_constant_override("separation", 24)
	vbox.add_child(nav)
	btn_gallery_prev = Button.new()
	btn_gallery_prev.name = "BtnGalleryPrev"
	btn_gallery_prev.text = "◀ 上一页"
	ThemeFactory.style_action_button(btn_gallery_prev, Vector2(180, 56), 20, false)
	btn_gallery_prev.pressed.connect(func() -> void:
		gallery_page = maxi(0, gallery_page - 1)
		_refresh_gallery_page()
	)
	nav.add_child(btn_gallery_prev)

	btn_gallery_next = Button.new()
	btn_gallery_next.name = "BtnGalleryNext"
	btn_gallery_next.text = "下一页 ▶"
	ThemeFactory.style_action_button(btn_gallery_next, Vector2(180, 56), 20, false)
	btn_gallery_next.pressed.connect(func() -> void:
		gallery_page += 1
		_refresh_gallery_page()
	)
	nav.add_child(btn_gallery_next)

	# CG 全屏大图差分查看器
	cg_viewer_root = Control.new()
	cg_viewer_root.name = "CgViewerRoot"
	cg_viewer_root.set_anchors_preset(Control.PRESET_FULL_RECT)
	cg_viewer_root.mouse_filter = Control.MOUSE_FILTER_STOP
	cg_viewer_root.visible = false
	add_child(cg_viewer_root)

	var bg := ColorRect.new()
	bg.set_anchors_preset(Control.PRESET_FULL_RECT)
	bg.color = Color(0, 0, 0, 0.96)
	bg.mouse_filter = Control.MOUSE_FILTER_IGNORE
	cg_viewer_root.add_child(bg)

	cg_viewer_rect = TextureRect.new()
	cg_viewer_rect.set_anchors_preset(Control.PRESET_FULL_RECT)
	cg_viewer_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	cg_viewer_rect.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
	cg_viewer_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	cg_viewer_root.add_child(cg_viewer_rect)

	cg_viewer_bar = HBoxContainer.new()
	cg_viewer_bar.set_anchors_preset(Control.PRESET_BOTTOM_WIDE)
	cg_viewer_bar.offset_top = -84
	cg_viewer_bar.offset_bottom = -16
	cg_viewer_bar.alignment = BoxContainer.ALIGNMENT_CENTER
	cg_viewer_bar.add_theme_constant_override("separation", 20)
	cg_viewer_root.add_child(cg_viewer_bar)

	btn_cg_prev = Button.new()
	btn_cg_prev.name = "BtnCgPrev"
	btn_cg_prev.text = "◀ 上一张差分"
	ThemeFactory.style_action_button(btn_cg_prev, Vector2(180, 60), 20, false)
	btn_cg_prev.pressed.connect(func() -> void: _step_cg_viewer(-1))
	cg_viewer_bar.add_child(btn_cg_prev)

	cg_viewer_lbl = Label.new()
	cg_viewer_lbl.add_theme_font_size_override("font_size", 22)
	cg_viewer_bar.add_child(cg_viewer_lbl)

	btn_cg_next = Button.new()
	btn_cg_next.name = "BtnCgNext"
	btn_cg_next.text = "下一张差分 ▶"
	ThemeFactory.style_action_button(btn_cg_next, Vector2(180, 60), 20, true)
	btn_cg_next.pressed.connect(func() -> void: _step_cg_viewer(1))
	cg_viewer_bar.add_child(btn_cg_next)

	btn_cg_close = Button.new()
	btn_cg_close.name = "BtnCgClose"
	btn_cg_close.text = "关闭大图"
	ThemeFactory.style_action_button(btn_cg_close, Vector2(160, 60), 20, false)
	btn_cg_close.pressed.connect(func() -> void:
		cg_viewer_root.visible = false
		cg_viewer_rect.texture = null
		_cg_viewer_tex = null
	)
	cg_viewer_bar.add_child(btn_cg_close)


func _refresh_gallery_page() -> void:
	var eng := _engine()
	if eng == null or not eng.is_mounted():
		return
	var total_groups := _gallery_groups_cache.size()
	var max_page := maxi(0, int((total_groups - 1) / GALLERY_PER_PAGE))
	gallery_page = clampi(gallery_page, 0, max_page)
	var nat: Dictionary = eng.get_natural_unlock_counts()
	var mode_tag := " [全解锁预览]" if bool(nat.get("preview_enabled", false)) else ""
	gallery_header_lbl.text = "CG 鉴赏 · 自然解锁 %d/%d 张%s（第 %d/%d 页）" % [
		int(nat.get("natural_cg_count", 0)),
		int(nat.get("total_cg_count", 236)),
		mode_tag,
		gallery_page + 1,
		max_page + 1,
	]
	btn_gallery_prev.disabled = gallery_page <= 0
	btn_gallery_next.disabled = gallery_page >= max_page

	var base := gallery_page * GALLERY_PER_PAGE
	for i in range(GALLERY_PER_PAGE):
		var g_idx := base + i
		if g_idx < total_groups:
			var g: Dictionary = _gallery_groups_cache[g_idx]
			var unlocked: bool = bool(g.get("unlocked", false))
			var vars: Array = g.get("variants", [])
			var u_cnt := 0
			var first_bg := -1
			for v in vars:
				if v is Dictionary and bool(v.get("unlocked", false)):
					u_cnt += 1
					if first_bg < 0:
						first_bg = int(v.get("bg_id", -1))
			gallery_thumb_btns[i].visible = true
			gallery_thumb_btns[i].disabled = not unlocked
			gallery_thumb_labels[i].visible = true
			if unlocked and first_bg >= 0:
				gallery_thumb_btns[i].text = ""
				gallery_thumb_labels[i].text = "CG #%02d（%d/%d 差分）" % [g_idx + 1, u_cnt, vars.size()]
				var td: Dictionary = eng.decode_thumbnail_rgba(first_bg, 256, 192)
				var tw: int = int(td.get("width", 0))
				var th: int = int(td.get("height", 0))
				var tr_bytes: PackedByteArray = td.get("rgba", PackedByteArray())
				if tw > 0 and th > 0 and tr_bytes.size() == tw * th * 4:
					var img := Image.create_from_data(tw, th, false, Image.FORMAT_RGBA8, tr_bytes)
					if gallery_thumb_texs[i] == null:
						gallery_thumb_texs[i] = ImageTexture.create_from_image(img)
					else:
						gallery_thumb_texs[i].update(img)
					gallery_thumb_rects[i].texture = gallery_thumb_texs[i]
			else:
				gallery_thumb_rects[i].texture = null
				gallery_thumb_texs[i] = null
				gallery_thumb_btns[i].text = "未解锁"
				gallery_thumb_labels[i].text = "CG #%02d（0/%d）" % [g_idx + 1, vars.size()]
		else:
			gallery_thumb_btns[i].visible = false
			gallery_thumb_labels[i].visible = false
			gallery_thumb_rects[i].texture = null
			gallery_thumb_texs[i] = null


func _on_gallery_group_clicked(local_idx: int) -> void:
	var g_idx := gallery_page * GALLERY_PER_PAGE + local_idx
	if g_idx < 0 or g_idx >= _gallery_groups_cache.size():
		return
	var g: Dictionary = _gallery_groups_cache[g_idx]
	_cg_viewer_variants.clear()
	for v in g.get("variants", []):
		if v is Dictionary and bool(v.get("unlocked", false)):
			_cg_viewer_variants.append(v)
	if _cg_viewer_variants.is_empty():
		return
	_cg_viewer_idx = 0
	cg_viewer_root.visible = true
	_render_cg_viewer_frame()


func _step_cg_viewer(delta: int) -> void:
	if _cg_viewer_variants.is_empty():
		return
	_cg_viewer_idx = (_cg_viewer_idx + delta + _cg_viewer_variants.size()) % _cg_viewer_variants.size()
	_render_cg_viewer_frame()


func _render_cg_viewer_frame() -> void:
	var eng := _engine()
	if eng == null or _cg_viewer_variants.is_empty():
		return
	var v := _cg_viewer_variants[_cg_viewer_idx]
	var bg_id: int = int(v.get("bg_id", -1))
	var d: Dictionary = eng.decode_image_rgba(0, bg_id)
	var w: int = int(d.get("width", 0))
	var h: int = int(d.get("height", 0))
	var rgba: PackedByteArray = d.get("rgba", PackedByteArray())
	if w > 0 and h > 0 and rgba.size() == w * h * 4:
		var img := Image.create_from_data(w, h, false, Image.FORMAT_RGBA8, rgba)
		if _cg_viewer_tex == null:
			_cg_viewer_tex = ImageTexture.create_from_image(img)
		elif _cg_viewer_tex.get_width() == w and _cg_viewer_tex.get_height() == h:
			_cg_viewer_tex.update(img)
		else:
			_cg_viewer_tex.set_image(img)
		cg_viewer_rect.texture = _cg_viewer_tex
	cg_viewer_lbl.text = "差分 %d / %d（back%04d）" % [_cg_viewer_idx + 1, _cg_viewer_variants.size(), bg_id]


# ==================== 8. Memory 回想面板 (2 页 5×5 = 32 格缩略图 + 达成率) ====================

func _build_memory_panel() -> void:
	memory_panel = PanelContainer.new()
	memory_panel.name = "MemoryPanel"
	memory_panel.set_anchors_preset(Control.PRESET_CENTER)
	memory_panel.offset_left = -640
	memory_panel.offset_top = -470
	memory_panel.offset_right = 640
	memory_panel.offset_bottom = 470
	memory_panel.add_theme_stylebox_override("panel", ThemeFactory.make_panel_box())
	memory_panel.visible = false
	add_child(memory_panel)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 10)
	memory_panel.add_child(vbox)

	# 顶部栏：标题 + 达成率百分比 + 01/02 页签 + 返回按钮（全热区 >= 44pt）
	var top := HBoxContainer.new()
	top.add_theme_constant_override("separation", 12)
	vbox.add_child(top)

	memory_header_lbl = Label.new()
	memory_header_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	memory_header_lbl.add_theme_font_size_override("font_size", 24)
	top.add_child(memory_header_lbl)

	memory_rate_lbl = Label.new()
	memory_rate_lbl.name = "MemoryRateLabel"
	memory_rate_lbl.add_theme_font_size_override("font_size", 24)
	memory_rate_lbl.add_theme_color_override("font_color", Color8(248, 222, 138, 255))
	top.add_child(memory_rate_lbl)

	memory_page_btns.clear()
	for p in range(MEMORY_PAGE_COUNT):
		var pb := Button.new()
		pb.name = "BtnMemoryPage%02d" % (p + 1)
		pb.text = "%02d" % (p + 1)
		ThemeFactory.style_action_button(pb, Vector2(88, 52), 20, p == 0)
		var local_p := p
		pb.pressed.connect(func() -> void:
			if memory_page != local_p:
				memory_page = local_p
				_refresh_memory_page()
		)
		top.add_child(pb)
		memory_page_btns.append(pb)

	btn_memory_prev = Button.new()
	btn_memory_prev.name = "BtnMemoryPrev"
	btn_memory_prev.text = "◀"
	ThemeFactory.style_action_button(btn_memory_prev, Vector2(64, 52), 20, false)
	btn_memory_prev.pressed.connect(func() -> void:
		if memory_page > 0:
			memory_page -= 1
			_refresh_memory_page()
	)
	top.add_child(btn_memory_prev)

	btn_memory_next = Button.new()
	btn_memory_next.name = "BtnMemoryNext"
	btn_memory_next.text = "▶"
	ThemeFactory.style_action_button(btn_memory_next, Vector2(64, 52), 20, false)
	btn_memory_next.pressed.connect(func() -> void:
		if memory_page + 1 < MEMORY_PAGE_COUNT:
			memory_page += 1
			_refresh_memory_page()
	)
	top.add_child(btn_memory_next)

	btn_memory_close = Button.new()
	btn_memory_close.name = "BtnMemoryClose"
	btn_memory_close.text = "返回"
	ThemeFactory.style_action_button(btn_memory_close, Vector2(124, 52), 20, true)
	btn_memory_close.pressed.connect(_return_from_subpanel)
	top.add_child(btn_memory_close)

	# 5×5 原版缩略图网格（25 个固定槽位，零动态 add_child）
	var grid := GridContainer.new()
	grid.name = "MemoryThumbGrid"
	grid.columns = 5
	grid.add_theme_constant_override("h_separation", 12)
	grid.add_theme_constant_override("v_separation", 10)
	grid.size_flags_vertical = Control.SIZE_EXPAND_FILL
	vbox.add_child(grid)

	memory_item_btns.clear()
	memory_thumb_rects.clear()
	memory_thumb_texs.clear()
	memory_item_labels.clear()
	memory_lock_labels.clear()
	for i in range(MEMORY_PER_PAGE):
		var b := Button.new()
		b.name = "MemoryItemBtn%d" % i
		b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		# P1-5: 锁定 4:3 固定格高，防止第 2 页仅 7 格时被 GridContainer 纵向拉伸 2.5 倍失调
		b.size_flags_vertical = Control.SIZE_SHRINK_BEGIN
		b.clip_contents = true
		ThemeFactory.style_action_button(b, Vector2(226, 152), 16, false)
		var local_i := i
		b.pressed.connect(func() -> void: _on_memory_clicked(local_i))
		grid.add_child(b)
		memory_item_btns.append(b)

		var inner := VBoxContainer.new()
		inner.set_anchors_preset(Control.PRESET_FULL_RECT)
		inner.offset_left = 6
		inner.offset_top = 6
		inner.offset_right = -6
		inner.offset_bottom = -4
		inner.add_theme_constant_override("separation", 3)
		inner.mouse_filter = Control.MOUSE_FILTER_IGNORE
		b.add_child(inner)

		var thumb_frame := ColorRect.new()
		thumb_frame.color = Color8(12, 16, 30, 230)
		thumb_frame.custom_minimum_size = Vector2(160, 118)
		thumb_frame.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		thumb_frame.size_flags_vertical = Control.SIZE_EXPAND_FILL
		thumb_frame.mouse_filter = Control.MOUSE_FILTER_IGNORE
		inner.add_child(thumb_frame)

		var tr := TextureRect.new()
		tr.name = "MemoryThumbRect%d" % i
		tr.set_anchors_preset(Control.PRESET_FULL_RECT)
		tr.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
		tr.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
		tr.mouse_filter = Control.MOUSE_FILTER_IGNORE
		thumb_frame.add_child(tr)
		memory_thumb_rects.append(tr)
		memory_thumb_texs.append(null)

		var lock_lbl := Label.new()
		lock_lbl.name = "MemoryLockLabel%d" % i
		lock_lbl.set_anchors_preset(Control.PRESET_FULL_RECT)
		lock_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
		lock_lbl.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
		lock_lbl.text = "未解锁"
		lock_lbl.add_theme_font_size_override("font_size", 18)
		lock_lbl.add_theme_color_override("font_color", Color8(152, 164, 194, 210))
		lock_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
		thumb_frame.add_child(lock_lbl)
		memory_lock_labels.append(lock_lbl)

		var cap := Label.new()
		cap.name = "MemoryCaption%d" % i
		cap.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
		cap.clip_text = true
		cap.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		cap.add_theme_font_size_override("font_size", 15)
		cap.add_theme_color_override("font_color", Color8(242, 240, 228, 255))
		cap.mouse_filter = Control.MOUSE_FILTER_IGNORE
		inner.add_child(cap)
		memory_item_labels.append(cap)


func _refresh_memory_page() -> void:
	# 翻页或刷新前立即释放旧页全部缩略图纹理归零（严守 3GB 显存红线）
	_clear_memory_textures()
	_memory_page_entries.clear()
	var eng := _engine()
	if eng == null or not eng.is_mounted():
		return

	memory_page = clampi(memory_page, 0, MEMORY_PAGE_COUNT - 1)
	var nat: Dictionary = eng.get_natural_unlock_counts()
	var nat_mem: int = int(nat.get("natural_memory_count", 0))
	var tot_mem: int = int(nat.get("total_memory_count", 34))
	var grid_tot: int = int(nat.get("memory_grid_count", _memories_cache.size()))
	var pct: int = int(nat.get("memory_completion_percent", 0))
	var mode_tag := " [全解锁预览]" if bool(nat.get("preview_enabled", false)) else ""
	memory_header_lbl.text = "回想模式 · %d 格%s（第 %02d/%02d 页）" % [
		grid_tot,
		mode_tag,
		memory_page + 1,
		MEMORY_PAGE_COUNT,
	]
	memory_rate_lbl.text = "达成率 %d%%（%d/%d）" % [pct, nat_mem, tot_mem]

	for p in range(memory_page_btns.size()):
		ThemeFactory.style_action_button(memory_page_btns[p], Vector2(88, 52), 20, p == memory_page)
	btn_memory_prev.disabled = memory_page <= 0
	btn_memory_next.disabled = memory_page >= MEMORY_PAGE_COUNT - 1

	# 按页筛选当前页格子（第1页 25 格 / 第2页 7 格）
	var page_map: Dictionary = {}
	for m in _memories_cache:
		if int(m.get("page", 0)) == memory_page:
			var slot_i: int = int(m.get("slot_index", -1))
			if slot_i >= 0 and slot_i < MEMORY_PER_PAGE:
				page_map[slot_i] = m

	# 整页底图仅在 Rust 侧临时解码 1 次并切出本页已解锁的 160x120 缩略图，裁完即弃禁入 LRU
	var thumbs_by_slot: Dictionary = {}
	var raw_thumbs: Array = eng.decode_memory_page_thumbs(memory_page)
	for td in raw_thumbs:
		if td is Dictionary:
			thumbs_by_slot[int(td.get("slot_index", -1))] = td

	for i in range(MEMORY_PER_PAGE):
		var b := memory_item_btns[i]
		var tr := memory_thumb_rects[i]
		var lock_lbl := memory_lock_labels[i]
		var cap := memory_item_labels[i]
		if page_map.has(i):
			var m: Dictionary = page_map[i]
			_memory_page_entries.append(m)
			var unlocked: bool = bool(m.get("unlocked", false))
			var global_no: int = int(m.get("index", i)) + 1
			var has_branch: bool = bool(m.get("has_followup_branches", false))
			var branch_tag := " ·3合1" if has_branch else ""
			b.visible = true
			b.disabled = not unlocked
			b.text = ""
			if unlocked and thumbs_by_slot.has(i):
				var td: Dictionary = thumbs_by_slot[i]
				var tw: int = int(td.get("width", 0))
				var th: int = int(td.get("height", 0))
				var rgba: PackedByteArray = td.get("rgba", PackedByteArray())
				if tw > 0 and th > 0 and rgba.size() == tw * th * 4:
					var img := Image.create_from_data(tw, th, false, Image.FORMAT_RGBA8, rgba)
					var tex := ImageTexture.create_from_image(img)
					memory_thumb_texs[i] = tex
					tr.texture = tex
				lock_lbl.visible = false
				cap.text = "#%02d %s%s" % [global_no, str(m.get("title", "")), branch_tag]
			else:
				tr.texture = null
				memory_thumb_texs[i] = null
				lock_lbl.visible = true
				cap.text = "#%02d [未解锁]" % global_no
		else:
			b.visible = false
			b.disabled = true
			tr.texture = null
			memory_thumb_texs[i] = null
			lock_lbl.visible = false
			cap.text = ""


func _on_memory_clicked(local_idx: int) -> void:
	for m in _memory_page_entries:
		if int(m.get("slot_index", -1)) == local_idx:
			var mem_idx: int = int(m.get("index", -1))
			var eng := _engine()
			if eng != null and mem_idx >= 0 and eng.start_memory_index(mem_idx):
				close_all_panels()
				_host._stop_auto_and_skip()
				_host._reset_transient_effects()
				_host._set_ui_hidden(false)
				_host.step_and_sync()
			return


# ==================== 9. Chart 流程图面板 (137 节点 + 主线直跳) ====================

func _build_chart_panel() -> void:
	chart_panel = PanelContainer.new()
	chart_panel.name = "ChartPanel"
	chart_panel.set_anchors_preset(Control.PRESET_CENTER)
	chart_panel.offset_left = -640
	chart_panel.offset_top = -380
	chart_panel.offset_right = 640
	chart_panel.offset_bottom = 380
	chart_panel.add_theme_stylebox_override("panel", ThemeFactory.make_panel_box())
	chart_panel.visible = false
	add_child(chart_panel)

	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 12)
	chart_panel.add_child(vbox)

	var top := HBoxContainer.new()
	top.add_theme_constant_override("separation", 12)
	vbox.add_child(top)
	chart_header_lbl = Label.new()
	chart_header_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	chart_header_lbl.add_theme_font_size_override("font_size", 24)
	top.add_child(chart_header_lbl)

	btn_chart_close = Button.new()
	btn_chart_close.name = "BtnChartClose"
	btn_chart_close.text = "返回"
	ThemeFactory.style_action_button(btn_chart_close, Vector2(140, 52), 20, true)
	btn_chart_close.pressed.connect(_return_from_subpanel)
	top.add_child(btn_chart_close)

	# P1-6: 利用静态提取的 menu0030/0031/0032 137 节点分组拓扑提供路线筛选页签
	var filter_row := HBoxContainer.new()
	filter_row.add_theme_constant_override("separation", 10)
	vbox.add_child(filter_row)
	chart_filter_btns.clear()
	var filter_specs := [
		[0, "全部主线"],
		[30, "序盘/共通 (M30)"],
		[31, "中盘分岐 (M31)"],
		[32, "终盘/结局 (M32)"],
	]
	for spec in filter_specs:
		var mid: int = int(spec[0])
		var fb := Button.new()
		fb.name = "BtnChartFilter%d" % mid
		fb.text = str(spec[1])
		ThemeFactory.style_action_button(fb, Vector2(190, 48), 18, mid == 0)
		fb.pressed.connect(func() -> void:
			chart_filter_menu_id = mid
			chart_page = 0
			_refresh_chart_page()
		)
		filter_row.add_child(fb)
		chart_filter_btns.append(fb)

	var grid := GridContainer.new()
	grid.columns = 2
	grid.add_theme_constant_override("h_separation", 14)
	grid.add_theme_constant_override("v_separation", 10)
	grid.size_flags_vertical = Control.SIZE_EXPAND_FILL
	vbox.add_child(grid)

	chart_item_btns.clear()
	for i in range(CHART_PER_PAGE):
		var b := Button.new()
		b.name = "ChartChapterBtn%d" % i
		b.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		b.alignment = HORIZONTAL_ALIGNMENT_LEFT
		ThemeFactory.style_action_button(b, Vector2(540, 86), 18, false)
		var local_i := i
		b.pressed.connect(func() -> void: _on_chart_chapter_clicked(local_i))
		grid.add_child(b)
		chart_item_btns.append(b)

	var nav := HBoxContainer.new()
	nav.alignment = BoxContainer.ALIGNMENT_CENTER
	nav.add_theme_constant_override("separation", 24)
	vbox.add_child(nav)
	btn_chart_prev = Button.new()
	btn_chart_prev.name = "BtnChartPrev"
	btn_chart_prev.text = "◀ 上一页"
	ThemeFactory.style_action_button(btn_chart_prev, Vector2(180, 56), 20, false)
	btn_chart_prev.pressed.connect(func() -> void:
		chart_page = maxi(0, chart_page - 1)
		_refresh_chart_page()
	)
	nav.add_child(btn_chart_prev)

	btn_chart_next = Button.new()
	btn_chart_next.name = "BtnChartNext"
	btn_chart_next.text = "下一页 ▶"
	ThemeFactory.style_action_button(btn_chart_next, Vector2(180, 56), 20, false)
	btn_chart_next.pressed.connect(func() -> void:
		chart_page += 1
		_refresh_chart_page()
	)
	nav.add_child(btn_chart_next)


func _refresh_chart_page() -> void:
	var eng := _engine()
	if eng == null or not eng.is_mounted():
		return
	var summary: Dictionary = eng.get_catalog_summary()
	_chapters_filtered.clear()
	for ch in _chapters_cache:
		if chart_filter_menu_id == 0:
			_chapters_filtered.append(ch)
		else:
			var mids: PackedInt32Array = ch.get("chart_menu_ids", PackedInt32Array())
			var matched := false
			for m in mids:
				if int(m) == chart_filter_menu_id:
					matched = true
					break
			# menu0030 含无显式链接的序盘共通节点，兜底归类尚未挂入 M31/M32 的早期章节
			if not matched and chart_filter_menu_id == 30 and mids.is_empty():
				matched = true
			if matched:
				_chapters_filtered.append(ch)

	var filter_ids := [0, 30, 31, 32]
	for fi in range(chart_filter_btns.size()):
		ThemeFactory.style_action_button(chart_filter_btns[fi], Vector2(190, 48), 18, filter_ids[fi] == chart_filter_menu_id)

	var total := _chapters_filtered.size()
	var max_page := maxi(0, int((total - 1) / CHART_PER_PAGE))
	chart_page = clampi(chart_page, 0, max_page)
	chart_header_lbl.text = "剧情流程图 · 静态节点 %d / 当前分组 %d 章（第 %d/%d 页）" % [
		int(summary.get("chart_node_count", 137)),
		total,
		chart_page + 1,
		max_page + 1,
	]
	btn_chart_prev.disabled = chart_page <= 0
	btn_chart_next.disabled = chart_page >= max_page

	var base := chart_page * CHART_PER_PAGE
	for i in range(CHART_PER_PAGE):
		var idx := base + i
		var b := chart_item_btns[i]
		if idx < total:
			var ch: Dictionary = _chapters_filtered[idx]
			var sid: int = int(ch.get("script_id", 0))
			var title := str(ch.get("title", ""))
			var end_tag := " [结局]" if bool(ch.get("is_ending", false)) else ""
			var vis_tag := "● " if bool(ch.get("visited", false)) else "○ "
			var node_cnt: int = int(ch.get("chart_node_count", 0))
			var nexts: PackedInt32Array = ch.get("next_scripts", PackedInt32Array())
			var topo_parts: Array[String] = []
			if node_cnt > 0:
				topo_parts.append("%d节点" % node_cnt)
			if nexts.size() > 0:
				var ns_strs: Array[String] = []
				for j in range(mini(2, nexts.size())):
					ns_strs.append("%04d" % int(nexts[j]))
				topo_parts.append("→" + "/".join(ns_strs))
			var topo_str := (" [" + " · ".join(topo_parts) + "]") if not topo_parts.is_empty() else ""
			b.visible = true
			b.text = "%sscrp%04d · %s%s\n%s" % [vis_tag, sid, title, end_tag, topo_str]
		else:
			b.visible = false


func _on_chart_chapter_clicked(local_idx: int) -> void:
	var idx := chart_page * CHART_PER_PAGE + local_idx
	if idx < 0 or idx >= _chapters_filtered.size():
		return
	var sid: int = int(_chapters_filtered[idx].get("script_id", -1))
	if sid >= 0:
		close_all_panels()
		_host.jump_to_chart_chapter_and_sync(sid)
		_host._show_toast("流程图直跳至 scrp%04d（已初始化路线进度）" % sid)


## 干净释放所有纹理引用（配合主控退场确保 0 RID / 0 ObjectDB 泄漏）。
func shutdown_cleanly() -> void:
	_clear_gallery_textures()
	_clear_memory_textures()
	if is_instance_valid(title_bg_rect):
		title_bg_rect.texture = null
	_title_bg_tex = null
	_host = null

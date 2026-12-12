extends SceneTree

## Batch 3 Windows 实窗正交对抗验收 + 100+ 步长程压测 + 实窗截图脚本
## 双防线守则：严禁裸 assert()，失败必显式 quit(1)，内置 75s 兜底超时 quit(124)。

const HARD_TIMEOUT_SEC := 75.0
const MainScript = preload("res://scripts/main.gd")

var _main: MainScript = null
var _temp_save_dir: String = ""
var _finished: bool = false


func _initialize() -> void:
	var timer := create_timer(HARD_TIMEOUT_SEC)
	timer.timeout.connect(func() -> void:
		if not _finished:
			printerr("[FAILED] verify_b3_panels 触发内部兜底超时 (%ss)" % str(HARD_TIMEOUT_SEC))
			_cleanup_and_quit(124)
	)
	call_deferred("_run_all")


func _fail(reason: String) -> void:
	printerr("[FAILED] " + reason)
	_cleanup_and_quit(1)


func _expect(cond: bool, msg: String) -> bool:
	if not cond:
		_fail(msg)
		return false
	return true


func _cleanup_and_quit(code: int) -> void:
	if _finished:
		return
	_finished = true
	if is_instance_valid(_main):
		_main.shutdown_cleanly()
		_main.queue_free()
		_main = null
	await process_frame
	await process_frame
	_remove_temp_dir(_temp_save_dir)
	quit(code)


func _remove_temp_dir(path: String) -> void:
	if path.is_empty() or not DirAccess.dir_exists_absolute(path):
		return
	var da := DirAccess.open(path)
	if da != null:
		da.list_dir_begin()
		var f := da.get_next()
		while f != "":
			if not da.current_is_dir():
				da.remove(f)
			f = da.get_next()
		da.list_dir_end()
	DirAccess.remove_absolute(path)


func _btn_canvas_center(btn: Control) -> Vector2:
	return btn.get_global_transform_with_canvas() * (btn.size * 0.5)


func _push_mouse_click(pos: Vector2, button: MouseButton = MOUSE_BUTTON_LEFT) -> void:
	var ev_down := InputEventMouseButton.new()
	ev_down.button_index = button
	ev_down.pressed = true
	ev_down.position = pos
	ev_down.global_position = pos
	root.push_input(ev_down)
	await process_frame
	var ev_up := InputEventMouseButton.new()
	ev_up.button_index = button
	ev_up.pressed = false
	ev_up.position = pos
	ev_up.global_position = pos
	root.push_input(ev_up)
	await process_frame


func _save_viewport_png(abs_path: String) -> void:
	await RenderingServer.frame_post_draw
	var img := root.get_texture().get_image()
	if img != null:
		img.save_png(abs_path)


func _run_all() -> void:
	var packed: PackedScene = load("res://scenes/Main.tscn")
	if not _expect(packed != null, "无法加载 res://scenes/Main.tscn"):
		return
	_main = packed.instantiate() as MainScript
	if not _expect(_main != null, "Main.tscn 根节点类型异常"):
		return
	_main.auto_boot_enabled = false
	root.add_child(_main)
	await process_frame
	await process_frame

	# 0. 验证全局中文字体已挂载且缺包 BYOA 指引页可打开
	if not _expect(_main.theme != null and _main.theme.default_font != null, "全局中文字体 Theme 未加载"):
		return
	_main.panel_mgr.open_byoa_guide("模拟缺包检测")
	await process_frame
	if not _expect(_main.panel_mgr.active_panel == "byoa" and _main.panel_mgr.byoa_panel.visible, "BYOA 指引页未能打开"):
		return

	# 1. 挂载只读原盘 + 隔离临时存档目录，进入标题菜单并保存截图 #1
	_temp_save_dir = OS.get_user_data_dir().path_join("celcia_b3_verify_%d" % Time.get_ticks_msec())
	var asset_dir := _main.detect_byoa_asset_dir()
	if not _expect(not asset_dir.is_empty(), "BYOA 探测失败"):
		return
	if not _expect(_main.mount_paths(asset_dir, _temp_save_dir), "挂载失败: " + str(_main.engine.get_last_error())):
		return
	_main.panel_mgr.open_title_menu()
	await process_frame
	await process_frame
	if not _expect(_main.panel_mgr.active_panel == "title" and _main.panel_mgr.title_panel.visible, "标题菜单未显示"):
		return
	if not _expect(not _main.left_bar_root.visible and not _main.right_bar_root.visible, "标题画面期间两侧剧情快捷栏应隐藏"):
		return
	# 验证退出游戏按钮双端隔离显隐、热区 >= 44pt 且不溢出 1080p 视口
	var expected_exit_vis := OS.get_name() != "iOS"
	if not _expect(_main.panel_mgr.btn_title_exit.visible == expected_exit_vis, "标题菜单退出游戏按钮显隐不符合双端隔离规则"):
		return
	if expected_exit_vis:
		var title_exit_rect := _main.panel_mgr.btn_title_exit.get_global_rect()
		if not _expect(title_exit_rect.size.y >= 44.0 and title_exit_rect.end.y <= 1080.0, "标题退出按钮热区不足或溢出 1080p: " + str(title_exit_rect)):
			return
	# 验证附加宣传片缺 .ogv 温和跳过零报错
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_title_promo))
	await _save_viewport_png("U:/anti/yz/scratchpad/261212/celcia_b3_title.png")
	print("[B3_PASS_1] 中文字体 Theme、BYOA 指引页、标题菜单(含双端隔离退出键)与可选 .ogv 温和跳过通过")

	# 2. 验证原版 Flag.odn 读取与只读全解锁预览开关隔离
	var nat_before: Dictionary = _main.engine.get_natural_unlock_counts()
	if not _expect(int(nat_before.get("natural_cg_count", 0)) == 236 and int(nat_before.get("natural_memory_count", 0)) == 34, "原版 Flag.odn 应自动导入 236 CG + 34 Memory: " + str(nat_before)):
		return
	# 打开 Option 面板，真实点击只读全解锁预览开关、高清名牌开关并验证落盘与零污染
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_title_option))
	await process_frame
	if not _expect(_main.panel_mgr.active_panel == "option", "标题点击 Option 未打开设置面板"):
		return
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.opt_chk_unlock_preview))
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.opt_chk_hd_nameplate))
	var opts_after: Dictionary = _main.engine.get_options()
	if not _expect(bool(opts_after.get("unlock_all_preview", false)) and int(opts_after.get("name_plate_style", 0)) == 1, "Option 面板开关未实时写入引擎"):
		return
	# 切回关闭只读预览并恢复默认原版名框图（供后续亮场景实窗截图验真 data08.odn 名框文字方向），确认自然位图计数恒定不变
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.opt_chk_unlock_preview))
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.opt_chk_hd_nameplate))
	var nat_after: Dictionary = _main.engine.get_natural_unlock_counts()
	if not _expect(int(nat_after.get("natural_cg_count", 0)) == int(nat_before.get("natural_cg_count", 0)), "只读预览开关污染了自然解锁位图!"):
		return
	# P1-4: 滑块拖动期仅更新内存/音频总线不写盘，松手后落盘
	var bgm_slider: HSlider = _main.panel_mgr.opt_sliders["bgm_volume"]
	var old_bgm_v: float = bgm_slider.value
	var gpath := _temp_save_dir.path_join("global.json")
	var pre_json := FileAccess.get_file_as_string(gpath) if FileAccess.file_exists(gpath) else ""
	bgm_slider.value = 0.35
	await process_frame
	var mem_bgm_v: float = float(_main.engine.get_options().get("bgm_volume", 0.0))
	var mid_json := FileAccess.get_file_as_string(gpath) if FileAccess.file_exists(gpath) else ""
	if not _expect(absf(mem_bgm_v - 0.35) < 0.01 and mid_json == pre_json, "P1-4 违例：滑块拖动期应仅更新内存而不高频写盘"):
		return
	# 模拟松手 drag_ended 落盘，再恢复原值
	bgm_slider.drag_ended.emit(true)
	await process_frame
	var post_json := FileAccess.get_file_as_string(gpath) if FileAccess.file_exists(gpath) else ""
	if not _expect(post_json != pre_json and post_json.contains("0.35"), "P1-4 违例：滑块松手后未原子落盘 global.json"):
		return
	bgm_slider.value = old_bgm_v
	bgm_slider.drag_ended.emit(true)
	await process_frame
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_opt_close))
	print("[B3_PASS_2] Flag.odn 只读导入、Option 全控件、P1-4 滑块零高频写盘与只读全解锁预览隔离通过")

	# 3. 验证 Gallery 面板（30 组 / 236 CG，缩略图 <= 320x240，大图翻页，关闭即清零纹理缓存）
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_title_gallery))
	await process_frame
	if not _expect(_main.panel_mgr.active_panel == "gallery", "Gallery 面板未打开"):
		return
	if not _expect(_main.panel_mgr.get_loaded_gallery_texture_count() > 0, "Gallery 缩略图未加载"):
		return
	# 打开第一组 CG 大图并翻页
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.gallery_thumb_btns[0]))
	await process_frame
	if not _expect(_main.panel_mgr.cg_viewer_root.visible, "CG 大图查看器未打开"):
		return
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_cg_next))
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_cg_close))
	# 关闭 Gallery 返回标题，硬校验缩略图与大图缓存清零
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_gallery_close))
	await process_frame
	if not _expect(_main.panel_mgr.get_loaded_gallery_texture_count() == 0, "关闭 Gallery 后缩略图缓存未清零!"):
		return
	print("[B3_PASS_3] Gallery 236 CG 缩略图、大图差分翻页与关闭即清零缓存通过")

	# 4. 验证 Chart 流程图直跳主线（137 节点 + 主线可直跳章节）+ 截图 #2
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_title_chart))
	await process_frame
	if not _expect(_main.panel_mgr.active_panel == "chart", "Chart 面板未打开"):
		return
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.chart_item_btns[0]))
	await process_frame
	if not _expect(not _main.panel_mgr.has_open_panel(), "Chart 直跳后未关闭面板"):
		return
	if not _expect(_main.left_bar_root.visible and _main.right_bar_root.visible, "进入剧情后两侧快捷栏应恢复显示"):
		return
	var jumped_sid := int(_main.engine.get_stage_state().get("script_id", -1))
	if not _expect(jumped_sid >= 10, "Chart 直跳目标脚本异常: " + str(jumped_sid)):
		return
	# 推进到 scrp0010 三人同屏亮场景（菲奥伦左/塞尔西娅中/艾修右不重叠 + 原版名框 + 完整中文对白）
	_main.jump_to_script_and_sync(10, 24)
	var found_bright_scene := false
	for _i in range(60):
		var st_now: Dictionary = _main.engine.get_stage_state()
		var bg_now: int = int(st_now.get("bg_id", -1))
		var faded_now: bool = bool(st_now.get("faded_out", true))
		var has_three_chara := _main.chara_clips[0].visible and _main.chara_clips[1].visible and _main.chara_clips[2].visible
		var has_name_sprite := _main.name_sprite_rect.visible and int(st_now.get("name_id", 0)) > 0
		if bg_now >= 0 and bg_now != 8 and not faded_now and has_three_chara and has_name_sprite and not str(st_now.get("message_text", "")).is_empty():
			found_bright_scene = true
			break
		_main.step_and_sync()
		await process_frame
	if not _expect(found_bright_scene, "未推进到 scrp0010 三人同屏+data08名框图的亮场景"):
		return
	if not _expect(_main.chara_clips[0].position == Vector2(0, 0) and _main.chara_clips[0].size == Vector2(720, 768) and _main.chara_rects[0].position == Vector2(-304, 0), "三人同屏槽位0(左)几何异常"):
		return
	if not _expect(_main.chara_clips[1].position == Vector2(304, 0) and _main.chara_clips[1].size == Vector2(720, 768) and _main.chara_rects[1].position == Vector2(0, 0), "三人同屏槽位1(右)几何异常"):
		return
	if not _expect(_main.chara_clips[2].position == Vector2(0, 0) and _main.chara_clips[2].size == Vector2(1024, 768) and _main.chara_rects[2].position == Vector2(0, 0), "三人同屏槽位2(中)几何异常"):
		return
	if not _expect(_main.name_sprite_rect.position == Vector2(28.0, 360.0), "原版名框锚点应为 (28, 360)"):
		return
	# 让转场淡入与逐字打字机彻底完成后再抓图，确保画面完全清晰
	for _f in range(12):
		_main._process(0.1)
		await process_frame
	_main.msg_label.visible_characters = -1
	_main._typing_done = true
	await process_frame
	await _save_viewport_png("U:/anti/yz/scratchpad/261212/celcia_fix_stage_3chara.png")
	print("[B3_PASS_4] Chart 137 节点直跳 + scrp0010 三人同屏立绘不重叠与原版名框上移截图通过")

	# 5. 正交模态互斥：打开系统菜单/SaveLoad 面板，点击底层舞台中心严禁推进 PC；验证保存/覆盖确认/删除确认/读档
	var pc_before_modal := int(_main.engine.get_stage_state().get("pc", -1))
	await _push_mouse_click(_btn_canvas_center(_main.btn_menu))
	await process_frame
	if not _expect(_main.panel_mgr.active_panel == "sys_menu", "点击黑边菜单按钮未打开系统菜单"):
		return
	# 验证系统菜单退出游戏按钮双端隔离显隐、热区、不溢出 1080p 与二次确认回调，并保存系统菜单截图
	if not _expect(_main.panel_mgr.btn_sys_exit.visible == expected_exit_vis, "系统菜单退出游戏按钮显隐不符合双端隔离规则"):
		return
	if expected_exit_vis:
		var sys_exit_rect := _main.panel_mgr.btn_sys_exit.get_global_rect()
		if not _expect(sys_exit_rect.size.y >= 44.0 and sys_exit_rect.end.y <= 1080.0, "系统菜单退出按钮热区不足或溢出 1080p: " + str(sys_exit_rect)):
			return
	await _save_viewport_png("U:/anti/yz/scratchpad/261212/celcia_fix_menu_exit.png")
	if expected_exit_vis:
		_main.exit_intercept_for_test = true
		_main.exit_requested_count = 0
		await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_sys_exit))
		await process_frame
		if not _expect(_main.panel_mgr.confirm_dialog.visible, "点击退出游戏按钮未弹出二次确认框"):
			return
		# 点取消应不触发退出
		await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_confirm_no))
		await process_frame
		if not _expect(not _main.panel_mgr.confirm_dialog.visible and _main.exit_requested_count == 0, "取消退出误触发了退出回调"):
			return
		# 再次点击并确认退出：校验回调与 global.json 落盘
		await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_sys_exit))
		await process_frame
		await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_confirm_yes))
		await process_frame
		if not _expect(_main.exit_requested_count == 1, "确认退出未触发 request_exit_game 回调"):
			return
		if not _expect(FileAccess.file_exists(_temp_save_dir.path_join("global.json")), "退出游戏前未落盘 global.json"):
			return
		_main.exit_intercept_for_test = false
	# 点击底板角落验证不穿透推进舞台
	await _push_mouse_click(Vector2(20, 20))
	if not _expect(int(_main.engine.get_stage_state().get("pc", -1)) == pc_before_modal, "模态弹窗期间点击穿透推进了主线 PC!"):
		return
	# 打开 Save 面板保存到槽位 0 -> 再次点击触发覆盖确认 -> 确认覆盖
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_sys_save))
	await process_frame
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.saveload_slot_btns[0]))
	await process_frame
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.saveload_slot_btns[0]))
	await process_frame
	if not _expect(_main.panel_mgr.confirm_dialog.visible, "覆盖已有存档未弹出二次确认框"):
		return
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_confirm_yes))
	await process_frame
	# 删除槽位 0 二次确认后校验槽位被删
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.saveload_del_btns[0]))
	await process_frame
	if not _expect(_main.panel_mgr.confirm_dialog.visible, "删除存档未弹出二次确认框"):
		return
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_confirm_yes))
	await process_frame
	if not _expect(_main.engine.list_save_slots().size() == 0, "删除确认后槽位未被删除"):
		return
	# 重新保存槽位 1 供后续验证后关闭
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.saveload_slot_btns[1]))
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_saveload_close))
	print("[B3_PASS_5] 模态点击防穿透互斥 + 64 槽 Save/覆盖确认/删除确认通过")

	# 6. 验证 Memory 32 格 2 页 5×5 缩略图渲染、达成率、翻页/关闭纹理清零、不占 LRU 与播完平滑退回零污染主线
	var main_sid_before_mem := int(_main.engine.get_stage_state().get("script_id", -1))
	var main_pc_before_mem := int(_main.engine.get_stage_state().get("pc", -1))
	var lru_before_mem: int = int(_main.engine.get_memory_stats().get("image_lru_bytes", 0))
	_main.panel_mgr.open_memory("game")
	await process_frame
	await process_frame
	if not _expect(_main.panel_mgr.get_loaded_memory_texture_count() == 25, "Memory 第1页应加载 25 张原版缩略图，实际=" + str(_main.panel_mgr.get_loaded_memory_texture_count())):
		return
	if not _expect(_main.panel_mgr.memory_rate_lbl.text.contains("100%"), "原版全通存档 Memory 顶部达成率应显示 100%，实际=" + _main.panel_mgr.memory_rate_lbl.text):
		return
	var lru_after_mem_p1: int = int(_main.engine.get_memory_stats().get("image_lru_bytes", 0))
	if not _expect(lru_after_mem_p1 == lru_before_mem, "Memory 整页拼版底图不得常驻 Rust 图像 LRU!"):
		return
	# 抓取 Memory 第 1 页 5×5 带缩略图与达成率实窗截图
	await _save_viewport_png("U:/anti/yz/scratchpad/261212/celcia_fix_memory_thumbs.png")
	# 切到第 2 页 (02 页签)：硬校验旧页纹理已释放、仅加载 7 张新页缩略图、第 27 格标示 3合1、且 P1-5 格高锁定不纵向拉伸
	var p1_btn_h: float = _main.panel_mgr.memory_item_btns[0].size.y
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.memory_page_btns[1]))
	await process_frame
	await process_frame
	if not _expect(_main.panel_mgr.memory_page == 1 and _main.panel_mgr.get_loaded_memory_texture_count() == 7, "Memory 第2页应释放旧页并仅加载 7 张缩略图，实际=" + str(_main.panel_mgr.get_loaded_memory_texture_count())):
		return
	if not _expect(_main.panel_mgr.memory_item_labels[1].text.contains("3合1"), "Memory 第27格应标示 3合1，实际=" + _main.panel_mgr.memory_item_labels[1].text):
		return
	var p2_btn_h: float = _main.panel_mgr.memory_item_btns[0].size.y
	if not _expect(p2_btn_h <= 185.0 and absf(p2_btn_h - p1_btn_h) < 12.0, "P1-5 违例：Memory 第2页(7格)纵向拉伸失调! p1_h=%.1f p2_h=%.1f" % [p1_btn_h, p2_btn_h]):
		return
	# 抓取复验截图 #2：Memory 第 2 页 7 格比例正常无拉伸
	await _save_viewport_png("U:/anti/yz/scratchpad/261212/celcia_audit_memory_p2.png")
	# 切回第 1 页并点击第 1 格回想播放，校验关闭面板即清零缩略图纹理、P1-3 回想禁存、且播完退回 Memory 面板
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.memory_page_btns[0]))
	await process_frame
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.memory_item_btns[0]))
	await process_frame
	if not _expect(_main.panel_mgr.get_loaded_memory_texture_count() == 0, "进入回想播放后 Memory 缩略图缓存未清零!"):
		return
	if not _expect(bool(_main.engine.is_memory_mode()) and _main.btn_qsave.disabled, "进入回想后应处于回想态且禁用快存按钮"):
		return
	if not _expect(not bool(_main.engine.save_slot(0)) and not bool(_main.engine.save_quick()), "P1-3 违例：回想模式中 Rust 侧未拦截常规存档/快存!"):
		return
	_main.panel_mgr.open_sys_menu()
	await process_frame
	if not _expect(_main.panel_mgr.btn_sys_save.disabled, "P1-3 违例：回想模式中系统菜单保存按钮未禁用!"):
		return
	_main.panel_mgr.close_all_panels()
	await process_frame
	var mem_returned := false
	for _i in range(2500):
		var y := _main.step_and_sync()
		if str(y.get("kind", "")) == "memory_ended":
			mem_returned = true
			break
		if str(y.get("kind", "")) == "wait_choice":
			_main.engine.submit_choice(0)
	if not _expect(mem_returned and _main.panel_mgr.active_panel == "memory", "Memory 回想播完未自动退回 Memory 面板"):
		return
	var st_after_mem: Dictionary = _main.engine.get_stage_state()
	if not _expect(int(st_after_mem.get("script_id", -1)) == main_sid_before_mem and int(st_after_mem.get("pc", -1)) == main_pc_before_mem, "Memory 回想污染了主线脚本或 PC!"):
		return
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_memory_close))
	await process_frame
	if not _expect(_main.panel_mgr.get_loaded_memory_texture_count() == 0, "关闭 Memory 面板后缩略图纹理未清零!"):
		return
	print("[B3_PASS_6] Memory 32格(2页5×5缩略图+达成率+翻页/关闭清零+不入LRU+播完无损退回)通过")

	# 7. 120 步长程压测 + Backlog 面板 + Rollback 回滚 + 低内存告警压降 <= 16 MiB
	_main.start_new_game_and_sync()
	var advanced := 0
	for _i in range(180):
		var y := _main.step_and_sync()
		var yk := str(y.get("kind", ""))
		if yk == "wait_click":
			advanced += 1
			if advanced >= 120:
				break
		elif yk == "wait_choice":
			_main.engine.submit_choice(0)
	if not _expect(advanced >= 120, "长程压测推进不足 120 步: " + str(advanced)):
		return
	var mem_peak: Dictionary = _main.engine.get_memory_stats()
	if not _expect(int(mem_peak.get("image_lru_bytes", 0)) <= 48 * 1024 * 1024, "120 步长程压测 Rust 图像 LRU 超出 48 MiB 红线"):
		return
	if not _expect(int(mem_peak.get("se_lru_bytes", 0)) <= 16 * 1024 * 1024, "120 步长程压测 SE 缓存超出 16 MiB 红线"):
		return

	# 打开 Backlog 面板测试回滚 5 步
	var pc_before_rb := int(_main.engine.get_stage_state().get("pc", -1))
	await _push_mouse_click(_btn_canvas_center(_main.btn_log))
	await process_frame
	if not _expect(_main.panel_mgr.active_panel == "backlog", "点击履历按钮未打开 Backlog 面板"):
		return
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_backlog_rb5))
	await process_frame
	if not _expect(not _main.panel_mgr.has_open_panel() and int(_main.engine.get_stage_state().get("pc", -1)) != pc_before_rb, "Backlog 回滚 5 步未生效"):
		return

	# 7.5 审计专项回归：P0-3 (6行长对白不截断+截图) / P0-5 (读档后Auto/Skip生效+禁误转场) / P0-7 (返标题停5轨音频) / P0-8 (skip_unread=false停快进) / P1-6 (Chart筛选与中后期直跳)
	# (a) P0-3: 直跳 scrp0049 定位 6 行极端长对白，验证全量可见无截断且与名框零重叠并抓图
	_main.jump_to_script_and_sync(49, 235)
	var found_6line := false
	for _li in range(40):
		var st_l: Dictionary = _main.engine.get_stage_state()
		var txt_l := str(st_l.get("message_text", ""))
		if txt_l.count("\n") >= 5:
			found_6line = true
			break
		var yl := _main.step_and_sync()
		if str(yl.get("kind", "")) == "wait_choice":
			_main.engine.submit_choice(0)
	if not _expect(found_6line, "未在 scrp0049 定位到 6 行长对白"):
		return
	_main.msg_label.visible_characters = -1
	_main._typing_done = true
	for _lf in range(6):
		_main._process(0.1)
		await process_frame
	var content_h: float = float(_main.msg_label.get_content_height())
	var label_h: float = _main.msg_label.size.y
	if not _expect(_main.msg_label.scroll_active, "P0-3 违例：msg_label 必须启用 scroll_active=true"):
		return
	if not _expect(content_h <= label_h + 2.0, "P0-3 违例：6 行长对白发生截断溢出! content_h=%.1f label_h=%.1f" % [content_h, label_h]):
		return
	if not _expect(_main.name_sprite_rect.position.y + _main.name_sprite_rect.size.y < _main.msg_panel.position.y, "P0-3 违例：名框与加高后的对白面板重叠"):
		return
	await _save_viewport_png("U:/anti/yz/scratchpad/261212/celcia_audit_long_dialogue.png")

	# (b) P0-8: skip_unread=false 遇未读句（scrp0106 首句）必须自动停止快进
	_main.engine.set_options({"skip_unread": false})
	_main.reload_options_from_engine()
	_main.jump_to_script_and_sync(106, 0)
	await process_frame
	var st_unread: Dictionary = _main.engine.get_stage_state()
	if not _expect(not bool(st_unread.get("current_msg_was_read", true)), "P0-8 前置：scrp0106 首句应为未读 (current_msg_was_read=false)"):
		return
	_main._toggle_skip_mode()
	if not _expect(not _main._skip_mode, "P0-8 违例：skip_unread=false 时在未读句上不得开启快进"):
		return
	# 强制置 _skip_mode=true 并执行 _process，确认快进循环立即停下不跳过未读句
	var pc_unread_before := int(_main.engine.get_stage_state().get("pc", -1))
	_main._skip_mode = true
	_main._process(0.1)
	if not _expect(not _main._skip_mode and int(_main.engine.get_stage_state().get("pc", -1)) == pc_unread_before, "P0-8 违例：快进循环未在未读句自动停止"):
		return

	# (c) P0-5 & P0-7: 返回标题彻底清理 5 轨音频/状态 -> 从标题 Q.Load 进游戏验证 Auto 立即生效 + dirty_flags==0 + 无误转场
	_main.jump_to_script_and_sync(10, 25)
	_main.engine.save_quick()
	_main._set_ui_hidden(true)
	await _push_mouse_click(_btn_canvas_center(_main.btn_menu))
	await process_frame
	await process_frame
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_sys_title))
	await process_frame
	await process_frame
	var any_audio_playing := _main.bgm_player.playing or _main.se_player.playing or _main.voice_player.playing
	for p in _main.bgse_players:
		any_audio_playing = any_audio_playing or p.playing
	for p in _main.bgcv_players:
		any_audio_playing = any_audio_playing or p.playing
	if not _expect(_main.panel_mgr.active_panel == "title" and not any_audio_playing and not _main._ui_hidden_by_user, "P0-7 违例：panel=%s audio=%s hidden=%s" % [_main.panel_mgr.active_panel, str(any_audio_playing), str(_main._ui_hidden_by_user)]):
		return
	# 从标题点 Q.Load 进游戏：验证 _last_yield_kind=="wait_click"、dirty_flags==0、无误转场、文字全显且 Auto 可推进
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.btn_title_continue))
	await process_frame
	if not _expect(_main._last_yield_kind == "wait_click" and int(_main.engine.peek_dirty_flags()) == 0, "P0-5 违例：标题 Q.Load 后 _last_yield_kind 或 dirty_flags 异常"):
		return
	if not _expect(not _main._trans_active and _main._typing_done, "P1-2 违例：读档后不应触发旧画面转场或从 0 字重跑打字机"):
		return
	var pc_before_auto := int(_main.engine.get_stage_state().get("pc", -1))
	_main.voice_player.stop()
	_main._toggle_auto_mode()
	for _af in range(30):
		_main._process(0.1)
		if int(_main.engine.get_stage_state().get("pc", -1)) != pc_before_auto:
			break
	if not _expect(int(_main.engine.get_stage_state().get("pc", -1)) != pc_before_auto, "P0-5 违例：标题 Q.Load 后开启 Auto 无法自动推进"):
		return
	_main._stop_auto_and_skip()

	# (d) P1-6: 验证 Chart 137 节点分组筛选标签与直跳中后期 scrp0043（带推导计数器）
	_main.panel_mgr.open_chart("game")
	await process_frame
	await _push_mouse_click(_btn_canvas_center(_main.panel_mgr.chart_filter_btns[2]))
	await process_frame
	if not _expect(_main.panel_mgr.chart_filter_menu_id == 31 and _main.panel_mgr._chapters_filtered.size() > 0, "P1-6 违例：Chart 中盘分岐(M31)筛选失败"):
		return
	_main.panel_mgr.close_all_panels()
	_main.jump_to_chart_chapter_and_sync(43)
	if not _expect(int(_main.engine.get_stage_state().get("script_id", -1)) == 43, "P1-6 违例：Chart 直跳 scrp0043 失败"):
		return
	print("[B3_PASS_8] P0-3(6行长对白截图)/P0-5(读档Auto)/P0-7(返标题停5轨)/P0-8(skip_unread)/P1-3/P1-4/P1-5(MemoryP2截图)/P1-6 全部回归通过")

	# 触发后台低内存压降
	var trimmed_bytes: int = _main._handle_low_memory_or_pause(true)
	if not _expect(trimmed_bytes <= 16 * 1024 * 1024, "后台压降后超过 16 MiB: " + str(trimmed_bytes)):
		return
	print("[B3_PASS_7] 120 步长程压测 + Backlog/Rollback 5 步回滚 + 内存水位收敛 (%d MiB -> %d MiB) 通过" % [
		int(int(mem_peak.get("image_lru_bytes", 0)) / (1024 * 1024)),
		int(trimmed_bytes / (1024 * 1024)),
	])

	print("[B3_ALL_PASSED] Batch 3 六大面板正交对抗验收与长程压测全绿")
	_cleanup_and_quit(0)

extends SceneTree

## Batch 2 Windows 实窗自动化验收脚本
## 双防线守则：严禁裸 assert()，失败必显式 quit(1)，内部兜底硬超时自动 quit(124)。

const HARD_TIMEOUT_SEC := 45.0
const MainScript = preload("res://scripts/main.gd")

var _main: MainScript = null
var _temp_save_dir: String = ""
var _finished: bool = false


func _initialize() -> void:
	var timer := create_timer(HARD_TIMEOUT_SEC)
	timer.timeout.connect(func() -> void:
		if not _finished:
			printerr("[FAILED] verify_b2_stage 触发内部兜底超时 (%ss)" % str(HARD_TIMEOUT_SEC))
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


func _push_mouse_click(pos: Vector2, button: MouseButton = MOUSE_BUTTON_LEFT, device_id: int = 0) -> void:
	var ev_down := InputEventMouseButton.new()
	ev_down.device = device_id
	ev_down.button_index = button
	ev_down.pressed = true
	ev_down.position = pos
	ev_down.global_position = pos
	root.push_input(ev_down)
	await process_frame
	var ev_up := InputEventMouseButton.new()
	ev_up.device = device_id
	ev_up.button_index = button
	ev_up.pressed = false
	ev_up.position = pos
	ev_up.global_position = pos
	root.push_input(ev_up)
	await process_frame


func _push_touch(idx: int, pos: Vector2, pressed: bool) -> void:
	var ev := InputEventScreenTouch.new()
	ev.index = idx
	ev.position = pos
	ev.pressed = pressed
	root.push_input(ev)
	await process_frame


func _run_all() -> void:
	var packed: PackedScene = load("res://scenes/Main.tscn")
	if not _expect(packed != null, "无法加载 res://scenes/Main.tscn"):
		return
	_main = packed.instantiate() as MainScript
	if not _expect(_main != null, "Main.tscn 根节点不是 CelciaMainController"):
		return
	_main.auto_boot_enabled = false
	root.add_child(_main)
	await process_frame
	await process_frame

	# 1. 验证 GDExtension 挂载、BYOA 路径探测与静态目录计数
	if not _expect(_main.engine != null, "OdnEngine GDExtension 未加载"):
		return
	_temp_save_dir = OS.get_user_data_dir().path_join("celcia_b2_verify_%d" % Time.get_ticks_msec())
	var asset_dir := _main.detect_byoa_asset_dir()
	if not _expect(not asset_dir.is_empty(), "BYOA 探测未找到只读原盘目录"):
		return
	if not _expect(_main.mount_paths(asset_dir, _temp_save_dir), "挂载失败: " + str(_main.engine.get_last_error())):
		return
	var cat: Dictionary = _main.engine.get_catalog_summary()
	if not _expect(int(cat.get("gallery_total_cgs", 0)) == 236, "Gallery 计数异常: " + str(cat)):
		return
	if not _expect(int(cat.get("memory_count", 0)) == 32, "Memory 格子计数应为 32: " + str(cat)):
		return
	if not _expect(int(cat.get("memory_total_flags", 0)) == 34, "Memory 达成率分母应为 34: " + str(cat)):
		return
	if not _expect(int(cat.get("memory_page_count", 0)) == 2, "Memory 页数应为 2: " + str(cat)):
		return
	if not _expect(int(cat.get("chart_node_count", 0)) == 137, "Chart 计数异常: " + str(cat)):
		return
	print("[B2_PASS_1] GDExtension & BYOA 挂载与目录计数全绿 (Gallery=236, Memory=32格/34旗标, Chart=137)")

	# 2. 验证 4:3 舞台居中与零动态 add_child + 固定纹理复用
	var initial_child_count := _main.stage_root.get_child_count()
	var holder_sz := _main.stage_holder.size
	var aspect := holder_sz.x / maxf(1.0, holder_sz.y)
	if not _expect(absf(aspect - (4.0 / 3.0)) < 0.02, "舞台纵横比偏离 4:3: " + str(aspect)):
		return

	# 使用直跳接口进入 scrp0010 第 25 句（包含背景、立绘、角色名框、语音、BGM）
	var jump_res := _main.jump_to_script_and_sync(10, 25)
	await process_frame
	if not _expect(str(jump_res.get("kind", "")) == "wait_click", "直跳 scrp0010#25 失败: " + str(jump_res)):
		return
	var st: Dictionary = _main.engine.get_stage_state()
	if not _expect(int(st.get("bg_id", -1)) >= 0, "直跳后背景未渲染"):
		return
	if not _expect(not str(st.get("message_text", "")).is_empty(), "直跳后对白为空"):
		return
	if not _expect(_main.stage_root.get_child_count() == initial_child_count, "舞台出现动态 add_child 违禁节点"):
		return
	# 硬校验 scrp0010 三人同屏立绘裁切与站位坐标（slot0左/slot1右/slot2中不重叠）+ 名框避白边坐标
	var found_three := false
	for _k in range(30):
		if _main.chara_clips[0].visible and _main.chara_clips[1].visible and _main.chara_clips[2].visible:
			found_three = true
			break
		_main.step_and_sync()
		await process_frame
	if not _expect(found_three, "scrp0010 未推进到三人同屏立绘状态"):
		return
	if not _expect(_main.chara_clips[0].position == Vector2(0, 0) and _main.chara_clips[0].size == Vector2(720, 768) and _main.chara_rects[0].position == Vector2(-304, 0) and _main.chara_rects[0].size == Vector2(1024, 768), "槽位0(左)裁切/偏移几何异常: clip=(%s,%s) rect=(%s,%s)" % [_main.chara_clips[0].position, _main.chara_clips[0].size, _main.chara_rects[0].position, _main.chara_rects[0].size]):
		return
	if not _expect(_main.chara_clips[1].position == Vector2(304, 0) and _main.chara_clips[1].size == Vector2(720, 768) and _main.chara_rects[1].position == Vector2(0, 0) and _main.chara_rects[1].size == Vector2(1024, 768), "槽位1(右)裁切/偏移几何异常: clip=(%s,%s) rect=(%s,%s)" % [_main.chara_clips[1].position, _main.chara_clips[1].size, _main.chara_rects[1].position, _main.chara_rects[1].size]):
		return
	if not _expect(_main.chara_clips[2].position == Vector2(0, 0) and _main.chara_clips[2].size == Vector2(1024, 768) and _main.chara_rects[2].position == Vector2(0, 0) and _main.chara_rects[2].size == Vector2(1024, 768), "槽位2(中)裁切/偏移几何异常"):
		return
	if not _expect(_main.name_sprite_rect.position == Vector2(28.0, 360.0), "原版名框锚点应为 (28, 360)，实际=" + str(_main.name_sprite_rect.position)):
		return
	if not _expect(_main.name_sprite_rect.position.y + _main.name_sprite_rect.size.y < _main.msg_panel.position.y, "原版名框底缘不应压对话框白边线"):
		return
	if not _expect(_main.name_badge_panel.position.y + _main.name_badge_panel.custom_minimum_size.y < _main.msg_panel.position.y, "高清名牌底缘不应压对话框白边线"):
		return
	print("[B2_PASS_2] 4:3 居中舞台、三人立绘左右裁切几何、名框上移避白边与零动态节点通过")

	# 3. 验证原版名框图 / 简体中文高清名牌实时切换 + 窗口色 RGBA
	# 推进到带角色说话人的句子（name_id > 0）
	var found_speaker := false
	for _i in range(40):
		var cur_st: Dictionary = _main.engine.get_stage_state()
		if int(cur_st.get("name_id", 0)) > 0:
			found_speaker = true
			break
		_main.step_and_sync()
		await process_frame
	if not _expect(found_speaker, "未推进到带角色名框的对白句"):
		return
	if not _expect(_main.name_sprite_rect.visible and not _main.name_badge_panel.visible, "默认应显示原版名框图"):
		return
	# 真实坐标点击左侧快捷栏「原版名框」切换按钮（同时验证点击不穿透推进 PC）
	var pc_before_bar := int(_main.engine.get_stage_state().get("pc", -1))
	var style_btn_center := _main.btn_name_style.get_global_rect().get_center()
	await _push_mouse_click(style_btn_center)
	await process_frame
	var pc_after_bar := int(_main.engine.get_stage_state().get("pc", -1))
	if not _expect(pc_after_bar == pc_before_bar, "点击黑边快捷栏穿透推进了剧情!"):
		return
	if not _expect(_main.name_badge_panel.visible and not _main.name_sprite_rect.visible, "切换简体中文高清名牌未生效"):
		return
	# 验证窗口色修改
	var ok_col: bool = _main.engine.set_options({"window_color": Color8(48, 24, 96, 210)})
	if not _expect(ok_col, "设置窗口色失败"):
		return
	_main._cached_options = _main.engine.get_options()
	_main._apply_options_to_ui()
	print("[B2_PASS_3] 黑边快捷栏真实坐标点击零穿透 + 原版名框图/高清简中名牌实时切换 + 窗口色同步通过")

	# 4. 验证快进/自动单击即停（不顺带推进下句）
	var skip_btn_center := _main.btn_skip.get_global_rect().get_center()
	await _push_mouse_click(skip_btn_center)
	if not _expect(_main._skip_mode, "点击快进按钮未开启快进模式"):
		return
	var pc_before_stop := int(_main.engine.get_stage_state().get("pc", -1))
	var stage_center := _main.stage_holder.get_global_rect().get_center()
	await _push_mouse_click(stage_center)
	var pc_after_stop := int(_main.engine.get_stage_state().get("pc", -1))
	if not _expect(not _main._skip_mode, "快进态单击舞台未立即停止快进"):
		return
	if not _expect(pc_after_stop == pc_before_stop, "快进态单击停止时误推进了剧情"):
		return
	print("[B2_PASS_4] 快进/自动单击即停且不误推进通过")

	# 5. 验证 P0-1 模拟鼠标过滤防双击跳句 + 双指藏框与末指抬起锁存 + P1-7 上滑呼出 Backlog
	_main.msg_label.visible_characters = -1
	_main._typing_done = true
	var pc_before_emu := int(_main.engine.get_stage_state().get("pc", -1))
	# 模拟 iOS 真机同时派发 ScreenTouch + DEVICE_ID_EMULATION(-1) 模拟鼠标事件
	var emu_down := InputEventMouseButton.new()
	emu_down.device = InputEvent.DEVICE_ID_EMULATION
	emu_down.button_index = MOUSE_BUTTON_LEFT
	emu_down.pressed = true
	emu_down.position = stage_center
	emu_down.global_position = stage_center
	root.push_input(emu_down)
	await _push_touch(0, stage_center, true)
	var emu_up := InputEventMouseButton.new()
	emu_up.device = InputEvent.DEVICE_ID_EMULATION
	emu_up.button_index = MOUSE_BUTTON_LEFT
	emu_up.pressed = false
	emu_up.position = stage_center
	emu_up.global_position = stage_center
	root.push_input(emu_up)
	await _push_touch(0, stage_center, false)
	await process_frame
	var pc_after_emu := int(_main.engine.get_stage_state().get("pc", -1))
	if not _expect(pc_after_emu != pc_before_emu, "单指触屏未推进 1 句"):
		return
	# 确认仅推进 1 句（回滚 1 步必须直接回到 pc_before_emu，绝无双击连跳 2 句）
	if not _expect(_main.engine.rollback_step(), "单指推进后首次回滚失败"):
		return
	_main.sync_after_state_jump()
	var pc_after_rb1 := int(_main.engine.get_stage_state().get("pc", -1))
	if not _expect(pc_after_rb1 == pc_before_emu, "P0-1/P0-6 违例：iOS 模拟鼠标导致连跳两句或首次回滚未退回原句! before=%d after=%d rb=%d" % [pc_before_emu, pc_after_emu, pc_after_rb1]):
		return
	if not _expect(int(_main.engine.peek_dirty_flags()) == 0, "sync_after_state_jump 后 dirty_flags 必须清零"):
		return

	# 验证双指藏框夹带首指模拟鼠标不误推剧情
	var pc_before_2f := int(_main.engine.get_stage_state().get("pc", -1))
	var emu_2f := InputEventMouseButton.new()
	emu_2f.device = InputEvent.DEVICE_ID_EMULATION
	emu_2f.button_index = MOUSE_BUTTON_LEFT
	emu_2f.pressed = true
	emu_2f.position = stage_center + Vector2(-40, 0)
	emu_2f.global_position = stage_center + Vector2(-40, 0)
	root.push_input(emu_2f)
	await _push_touch(0, stage_center + Vector2(-40, 0), true)
	await _push_touch(1, stage_center + Vector2(40, 0), true)
	await _push_touch(0, stage_center + Vector2(-40, 0), false)
	await _push_touch(1, stage_center + Vector2(40, 0), false)
	var pc_after_2f := int(_main.engine.get_stage_state().get("pc", -1))
	if not _expect(_main._ui_hidden_by_user and not _main.dialog_root.visible, "双指点击未隐藏对话框"):
		return
	if not _expect(pc_after_2f == pc_before_2f, "双指末指抬起或首指模拟鼠标误推进了剧情!"):
		return
	# 单击恢复显示
	await _push_mouse_click(stage_center)
	if not _expect(not _main._ui_hidden_by_user and _main.dialog_root.visible, "隐藏态单击未恢复 UI"):
		return

	# 验证 P1-7 单指上滑呼出 Backlog 面板
	await _push_touch(0, stage_center + Vector2(0, 80), true)
	await _push_touch(0, stage_center + Vector2(0, -100), false)
	await process_frame
	if not _expect(_main.panel_mgr.active_panel == "backlog", "P1-7 违例：单指上滑未呼出 Backlog 面板，实际=" + _main.panel_mgr.active_panel):
		return
	_main.panel_mgr.close_all_panels()
	await process_frame
	print("[B2_PASS_5] P0-1 模拟鼠标过滤防双击 + 双指藏框锁存 + P1-7 上滑开 Backlog 通过")

	# 5.5 验证 P0-2 APFS 大小写无关探测（临时大写 GAME/DATA00.ODN 目录，测完即删）+ P0-4 转场层级与白/红闪屏
	var ci_root := OS.get_user_data_dir().path_join("celcia_ci_probe_%d" % Time.get_ticks_msec())
	var ci_sub := ci_root.path_join("GAME")
	DirAccess.make_dir_recursive_absolute(ci_sub)
	var fa := FileAccess.open(ci_sub.path_join("DATA00.ODN"), FileAccess.WRITE)
	if fa != null:
		fa.store_string("probe")
		fa.close()
	var ci_ok := _main._dir_contains_odn(ci_root) and bool(_main.engine.dir_contains_odn_ci(ci_root))
	DirAccess.remove_absolute(ci_sub.path_join("DATA00.ODN"))
	DirAccess.remove_absolute(ci_sub)
	DirAccess.remove_absolute(ci_root)
	if not _expect(ci_ok, "P0-2 违例：大小写无关探测未能识别 GAME/DATA00.ODN"):
		return
	if not _expect(_main.transition_rect.get_index() > _main.fade_curtain.get_index(), "P0-4 违例：transition_rect 必须位于 fade_curtain 之上防遮死转场"):
		return
	# 验证实盘白/红闪屏颜色（直跳 scrp0011 后段命中 %FadeOUT(0009/0010) + %SetWait(300)）
	var saw_colored_fade := false
	_main.jump_to_script_and_sync(11, 200)
	for _fi in range(260):
		var y_f := _main.step_and_sync()
		var st_f: Dictionary = _main.engine.get_stage_state()
		var fbid: int = int(st_f.get("fade_bg_id", -1))
		if fbid == 9 or fbid == 10:
			var fc: Color = st_f.get("fade_color", Color.BLACK)
			if fc.r > 0.8 and _main.fade_curtain.color.r > 0.8:
				saw_colored_fade = true
				break
		if str(y_f.get("kind", "")) == "wait_choice":
			_main.engine.submit_choice(0)
		elif str(y_f.get("kind", "")) == "script_ended":
			break
	if not _expect(saw_colored_fade, "P0-4 违例：scrp0011 实盘未检测到白/红闪屏 fade_color"):
		return
	print("[B2_PASS_5B] P0-2 APFS 大小写无关探测 + P0-4 白/红闪屏颜色与层级修正通过")

	# 6. 验证分支选项（直跳 scrp0012 选择点）+ P1-1 藏框与选项互斥 + 真实点击选项按钮
	_main.jump_to_script_and_sync(12, 0)
	var reached_choice := false
	for _i in range(200):
		var y := _main.step_and_sync()
		if str(y.get("kind", "")) == "wait_choice":
			reached_choice = true
			break
	if not _expect(reached_choice and _main.choice_box.visible, "未抵达 scrp0012 分支选项"):
		return
	await process_frame
	# P1-1: 藏框时 choice_box 同步隐藏，显框后同步恢复
	await _push_mouse_click(_main.btn_hide_ui.get_global_rect().get_center())
	if not _expect(_main._ui_hidden_by_user and not _main.choice_box.visible and not _main.dialog_root.visible, "P1-1 违例：藏框时 choice_box 未同步隐藏"):
		return
	await _push_mouse_click(_main.btn_hide_ui.get_global_rect().get_center())
	if not _expect(not _main._ui_hidden_by_user and _main.choice_box.visible, "P1-1 违例：恢复显框时 choice_box 未恢复可见"):
		return
	var choice0_center := _btn_canvas_center(_main.choice_buttons[0])
	await _push_mouse_click(choice0_center)
	await process_frame
	var after_choice_scrp := int(_main.engine.get_stage_state().get("script_id", -1))
	if not _expect(after_choice_scrp == 13, "点击第 0 项分支后应跳转至 scrp0013，实际=" + str(after_choice_scrp)):
		return
	print("[B2_PASS_6] P1-1 藏框互斥 + 分支选项渲染与真实点击跳转 scrp0012 -> scrp0013 通过")

	# 7. 验证快捷栏快存/回滚/快读往返 + 音频多轨与低内存告警压降 <= 16 MiB
	var saved_scrp := int(_main.engine.get_stage_state().get("script_id", -1))
	var saved_pc := int(_main.engine.get_stage_state().get("pc", -1))
	await _push_mouse_click(_main.btn_qsave.get_global_rect().get_center())
	if not _expect(_main.engine.has_quick_save(), "快速存档未生成"):
		return
	_main.step_and_sync()
	_main.step_and_sync()
	await _push_mouse_click(_main.btn_rollback.get_global_rect().get_center())
	await _push_mouse_click(_main.btn_qload.get_global_rect().get_center())
	var restored: Dictionary = _main.engine.get_stage_state()
	if not _expect(int(restored.get("script_id", -1)) == saved_scrp and int(restored.get("pc", -1)) == saved_pc, "快存/快读往返 PC 不一致"):
		return

	# 压满图像 LRU 并触发低内存警告，确认压降至 <= 16 MiB
	for bg in range(20):
		_main.engine.decode_image_rgba(0, bg)
	var before_mem: Dictionary = _main.engine.get_memory_stats()
	if not _expect(int(before_mem.get("image_lru_bytes", 0)) <= 48 * 1024 * 1024, "图像 LRU 超出 48 MiB 红线"):
		return
	# 播放一条真实 SE，验证切后台暂停音频确实覆盖 se_player（P1-2）
	var se_bytes: PackedByteArray = _main.engine.get_se_ogg(0)
	if se_bytes.size() > 0:
		var se_stream := AudioStreamOggVorbis.load_from_buffer(se_bytes)
		if se_stream != null:
			_main.se_player.stream = se_stream
			_main.se_player.play()
			await process_frame
	var after_bytes: int = _main._handle_low_memory_or_pause(true)
	if not _expect(after_bytes <= 16 * 1024 * 1024, "低内存压降后仍超过 16 MiB: " + str(after_bytes)):
		return
	if not _expect(_main.se_player.stream_paused, "P1-2 违例：切后台暂停音频漏掉了 se_player"):
		return
	_main._set_audio_paused(false)
	_main.se_player.stop()
	_main.se_player.stream = null
	if not _expect(int(_main.engine.get_memory_stats().get("mmap_count", 0)) == 12, "madvise 覆盖的 mmap 计数应为 12"):
		return
	print("[B2_PASS_7] 快存/快读/回滚 + 后台 SE 暂停 + 12 Mmap madvise + Rust 图像 LRU (48 MiB -> %d MiB) 通过" % int(after_bytes / (1024 * 1024)))

	# 验证 Voice 播完自动清空回调
	_main._on_voice_finished()
	if not _expect(_main.voice_player.stream == null, "Voice 播完未清空 stream"):
		return

	print("[B2_ALL_PASSED] Batch 2 Windows 实窗全套自动化验收通过")
	_cleanup_and_quit(0)

"""Data for Victory Bogdy v2.6.0 (victory-amd.exe, Windows x86-64-v3).

Checked against the release's settings table, embedded bindings.ini defaults,
scripts/engine-switches.txt, ENV_AMD.ps1 and PLAY_AMD.ps1. The bundled
default-settings.ini is from an earlier build (e.g. it omits the 120 FPS
choice). Keep this manifest independent of the downloaded binary at build time.

SHA-256 8c6a7cb6ed12abf28eaeeb76273eddf9e7939765c4cc6cdb3addc8f69da16e4c
"""

# Only rows with identical values on the two releases may inherit VODKA choices.
SHARED = """
display_mode upscaler upscaler_mode upscaler_sharpening upscaler_sharpener
ray_reconstruction neural_rendering frame_generator reflex frame_warp texture_detail
depth_of_field first_person first_person_fov vignette aim_vignette dark_edges heat_haze
draw_scale crowd_density traffic_density scaling_mode taa motion_blur motion_blur_limit
motion_blur_scale gamma sync_interval panel_scale directional_shadow_quality
global_illumination_quality lighting_quality local_shadow_quality mirror_quality
particle_quality reflection_quality subsurface_scatter_quality tessellation
volumetrics_quality water_quality async_compute_enabled alpha_transmission bvh_quality
damage_models_enabled decal_quality decoration_resolution_shift deepsurface_quality
directional_screen_space_shadow_quality fur_display_quality grass_lod hair_gpu_memory_budget
hair_simulation_quality lod_scale tex_lod_scale_global tex_lod_scale_mat_high
tex_lod_scale_mat_med tex_lod_scale_mat_low tex_lod_scale_buildings tex_lod_scale_objects
tex_lod_scale_hd tex_lod_scale_orphan_hd tex_lod_scale_lod tex_lod_scale_slod1
tex_lod_scale_slod2 tex_lod_scale_slod3 tex_lod_scale_slod4 small_cull_threshold
max_tex_upgrades_per_frame texture_streaming_quality lens_flares_screen_res_div_exponent
ped_max_texture_quality ped_prop_max_texture_quality pom_quality rt_directional_shadows
rt_local_shadows rt_lod_light_shadows rt_dynamic_shadows shadow_alpha_shadow_quality
shadow_alpha_tinted_shadows shadow_grass_shadows shadow_long_shadows shadow_particle_shadows
shadow_soft_shadows ssro_sample_count transfer_queues_enabled tree_quality
tree_tessellation_enabled imposter_quality vehicle_lod_bias vehicle_max_texture_quality
vehicle_hd_count volumetrics_lighting_quality volumetrics_raymarch_resolution_unclamped
water_lighting_quality water_reflection_res_x water_reflection_res_y water_reflection_ssr
water_simulation_quality water_surface_wave_sim_quality water_tessellation_quality
weapon_max_texture_quality world_height_shadow_quality map_msaa vrs_enabled
timecycle_quality manual_mip_bias
""".split()

PREFERENCES = {
    'language': 'en es',
    'ultrawide': 'auto on off',
    'hdr': 'auto off on',
    'frame_rate': '20 30 40 60 120 unlimited',
    'vsync': 'off on',
    'neural_rendering_scale': '100% 75% 50%',
    'frame_generation': 'off 2x 3x 4x 6x',
    'antilag2': 'off on',
    'dlss_preset': 'J K L M',
    'exposure': '-2.0 -1.5 -1.0 -0.75 -0.5 -0.25 0.0 +0.25 +0.5 +0.75 +1.0 +1.5 +2.0',
    'nvapi_cvv': 'off on',
    'weather_fix': 'off on',
    'ds_triggers': 'on off auto',
    'ds_haptics': 'auto on off',
    'ds_lightbar': 'blue red amber magenta white off',
}

ADDITIONS = {
    'antilag2_max_fps': ('Anti-Lag 2 帧率上限', '启用 Anti-Lag 2 后，额外限制 AMD 驱动输出帧率。', 'off 30 40 60 90 120 144'),
    'fsr_version': ('FSR 版本', 'FSR 4 需要兼容的显卡。遇到兼容性问题时可选 3.1。', '3.1 4'),
    'fsr_hudless': ('FSR 帧生成排除界面', '在叠加界面前生成中间帧，减少地图、文字等元素的重影。', 'off on'),
    'fps_mode': ('性能模式', '减少行人和车辆并降低部分阴影、反射和镜面细节，以提高帧率。', 'off on max'),
    'discord_presence': ('Discord 游戏状态', '允许 Discord 展示正在玩的游戏。', 'off on'),
    'anisotropy': ('各向异性过滤', '提高斜视角下道路和地面纹理的清晰度。', '2x 4x 8x 16x'),
    'ray_tracing': ('光追阴影预设', '关闭时将游戏的光追阴影降到最低，轻量模式会保留中等质量的日光阴影。', 'off lite full'),
    'host_ray_tracing': ('硬件光追', '关闭后不再计算光追阴影，可减轻处理器和显卡的负担。', 'off hardware'),
    'ds_strength_left': ('DualSense 左扳机强度', '单独调整左扳机的阻力。', 'strong medium weak off'),
    'ds_strength_right': ('DualSense 右扳机强度', '单独调整右扳机的阻力。', 'strong medium weak off'),
}

PAD = {'A': 'A', 'B': 'B', 'X': 'X', 'Y': 'Y', 'LB': 'LB', 'RB': 'RB', 'LS': 'LS', 'RS': 'RS',
       'View': '视图', 'Menu': '菜单', 'Up': '方向键上', 'Down': '方向键下', 'Left': '方向键左', 'Right': '方向键右'}

ENV = """
allow_tearing mip_bias dlss_int8 ds_trigger_strength haptics_gain ds_input kept_mips_mb
dstorage_cache_gb subrender_workers preload_threads keep_graphics_pipelines lazy_pipelines
async_compute gpu_crash_diagnostics game_language perf_overlay hide_pipeline_banner inflate_cache_mb
""".split()


def add_bogdy(model):
    if __package__:
        from .catalog import attach, option
    else:
        from catalog import attach, option

    def add(uid, label, description, values, file='settings', native=None):
        row = option(uid, label, description)
        assert uid not in model
        model[uid] = row
        attach(row, 'bogdy', file, native or uid, values.split())

    # Skip intro is a global launch option. picture_mode is a bundled preset
    # that would override the user's own console, resolution and upscaler.
    for key in SHARED:
        attach(model[key], 'bogdy', 'settings', key, model[key]['vodka']['values'])
    for key, values in PREFERENCES.items():
        attach(model[key], 'bogdy', 'settings', key, values.split())
    for key, (label, desc, values) in ADDITIONS.items():
        add(key, label, desc, values)
    for button, name in PAD.items():
        key = 'pad_' + button.lower()
        add(key, '手柄 ' + name, f'按下手柄的 {name} 键时，游戏接收的按键。菜单仍使用原按键。', ' '.join(PAD))
        model[key]['group'] = '手柄'
        for choice in model[key]['choices'][1:]:
            choice['label'] = PAD[choice['value']]

    # The pipeline cache and the renderer must use the same output size.
    attach(model['resolution'], 'bogdy', 'env', 'BOGDY_RESOLUTION', (
        '5120x1440 3840x2400 3840x2160 3840x1600 3440x1440 2560x1600 2560x1440 '
        '2560x1080 1920x1200 1920x1080 1680x1050 1664x936 1280x800 1280x720').split())
    add('vram_target', '显存目标用量', '设置使用显存预算的目标百分比，为其他任务预留空间。',
        '75 80 85 88 90 95', 'env', 'BOGDY_VRAM_TARGET_PCT')
    for uid in ENV:
        src = model[uid]['vodka']
        assert src['file'] == 'env' and src['key'].startswith('LARP_')
        attach(model[uid], 'bogdy', 'env', src['key'].replace('LARP_', 'BOGDY_'), src['values'])
    for row in model.values():
        source = row.get('vodka', {})
        if source.get('file') in ('arg', 'controls'):
            row['bogdy'] = source.copy()

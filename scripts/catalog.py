"""Build catalog.json from the source trees, using only data.

Run python3 scripts/catalog.py with rustc on PATH after scripts/cores.py
materializes the three pinned source trees. Only catalog.json ships.
VODKA, LarpCity and Kovak sources and translations are GPL-3.0.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
V = ROOT / 'build/vodka-source'
L = ROOT / 'build/larp-source'
TITLE = 'crates/larp-game/src/settings.rs'
K = ROOT / 'build/kovak-source'
GROUPS = ['显示', '画质', '超分与帧生成', '镜头与特效', '手柄', '键鼠设置', '键位', '性能与内存', '菜单', '实验设置']


def read(file):
    return file.read_text(encoding='utf-8')


def between(text, start, end):
    at = text.index(start)
    return text[at:text.index(end, at)]


def translations():
    raw = read(V / 'launcher/src/locales/zh-CN.ts')
    string = r'"(?:[^"\\]|\\.)*"'
    table = {json.loads(k): json.loads(v) for k, v in re.findall(
        rf'^\s*({string}):\s*({string})', raw, re.M)}
    en, zh = [json.loads(read(L / f'locales/{tag}.json'))['messages'] for tag in ('en', 'zh-CN')]
    return {**{v: zh[k] for k, v in en.items() if k in zh}, **table}, zh


# Evaluate the const tables, including computed choices, directly. No
# dependencies on the launchers or their UI code. Emit only key/label/value data.
def native():
    src = ['#![allow(dead_code)]']
    for tree, name in [(V, 'vodka'), (L, 'larp')]:
        src.append(f'#[path = r#"{tree / TITLE}"#] mod {name};')
    src.append(f'#[path = r#"{K / "engine/title/src/settings.rs"}"#] mod kovak;')
    extra = read(L / 'crates/larp-hle/src/settings/extra.rs')
    src.append('mod extra {' + between(extra, '#[derive(', 'pub(super) fn start(') + '}')
    src.append('fn main() {')
    for name in ('vodka', 'larp', 'kovak'):
        src.append('for s in ' + name + '''::SETTINGS {
            let words = s.choices.iter().map(|c| c.text).collect::<Vec<_>>();
            println!("''' + name + r'''\t{}\t{:?}\t{}\t{}\t{}", s.key, s.page, s.label, s.about, words.join("\t"));
        }''')
    src.append(r'''
    for s in extra::STARTS {
        let choices = s.values.iter().map(|v| v.0).filter(|v| !v.is_empty()).collect::<Vec<_>>();
        println!("extra\t{}\t{:?}\t\t\t{}", s.key, s.store, choices.join("\t"));
    }
    for (old, new) in larp::RENAMED_KEYS { println!("alias\t{}\t{}", old, new); }
}''')
    with tempfile.TemporaryDirectory() as d:
        exe = Path(d) / ('read.exe' if os.name == 'nt' else 'read')
        subprocess.run(['rustc', '--edition=2024', '-', '-o', exe], input='\n'.join(src).encode(), check=True)
        data = subprocess.check_output([exe]).decode().splitlines()
    result = {'vodka': {}, 'larp': {}, 'kovak': {}, 'extra': {}, 'alias': {}}
    for line in data:
        name, key, *values = line.split('\t')
        result[name][key] = values[0] if name == 'alias' else values
    return result


def input_data():
    vodka = read(V / 'launcher/src-tauri/src/bindings.rs')
    default = between(vodka, 'for &(action, list) in &[', 'keys.insert(')
    actions = {key: ', '.join(re.findall(r'"([^"]+)"', names))
               for key, names in re.findall(r'\("(\w+)", &\[([^\]]*)\]', default)}
    single = set(re.findall(r'"(\w+)"', between(vodka, 'pub const SINGLE_KEY_ACTIONS:', '];')))
    mouse = read(L / 'crates/larp-hle/src/modules/gameinput/mouse.rs')
    controls = between(mouse, 'pub(crate) const CONTROLS:', '\n];')
    keys = {k: (label, about, '' if val == 'none' else val)
            for k, label, about, val in re.findall(
                r'key: "(\w+)",\s*aliases: &\[[^\]]*\],\s*label: "(.*?)",\s*about: "(.*?)",\s*default_text: "(.*?)",', controls)}
    ini_only = re.findall(r'"(\w+)"', between(mouse, 'pub(crate) const INI_ONLY_BINDINGS:', '];'))
    expected = BINDINGS.keys() | VODKA_FLIGHT.keys()
    assert actions.keys() == expected, actions.keys() ^ expected
    assert single <= actions.keys() and len(single) == 12, single
    assert len(keys) == 45, len(keys)
    assert set(ini_only) == set(LARP_AUXILIARY) and keys.keys().isdisjoint(ini_only), ini_only
    return actions, single, keys, ini_only

WORDS = {
    'max': '最高', 'sdl': 'SDL', 'hardware': '硬件', 'lite': '轻量',
    'default': '默认', 'auto': '自动', 'off': '关闭', 'on': '开启', 'medium': '中', 'low': '低',
    'high': '高', 'ultra': '极高', 'always': '始终显示', 'balanced': '均衡', 'boost': '开启并增强',
    'borderless': '无边框全屏', 'windowed': '窗口化', '1 level down': '降低一级', '2 levels down': '降低两级',
    'full': '完整', 'native': '原生', 'quality': '质量', 'ultra quality': '超高质量',
    'performance': '性能', 'ultra performance': '极致性能', 'centered': '居中', 'screen edges': '屏幕边缘',
    'linear': '线性', 'quadratic': '二次曲线', 'keys': '键盘', 'xbox': 'Xbox', 'playstation': 'PlayStation',
    'nintendo': '任天堂', 'direct': '键鼠直连', 'mnk': '键鼠模拟手柄', 'pad': '仅手柄', 'series-x': 'Series X', 'series-s': 'Series S',
    'strong': '强', 'weak': '弱', 'dynamic': '跟随游戏', 'mini': '小型', 'ngx': '内置', 'streamline': 'Streamline',
    'top-left': '左上', 'top-right': '右上', 'bottom-left': '左下', 'bottom-right': '右下',
    'below-status-bars': '状态栏下方', 'blue': '蓝色', 'red': '红色', 'amber': '琥珀色', 'magenta': '品红色',
    'white': '白色', 'black': '黑色', 'plum': '梅紫色', 'graphite': '石墨色', 'navy': '藏蓝色',
    'petrol': '蓝绿色', 'forest': '森林绿', 'wine': '酒红色', 'violet': '紫色', 'brown': '棕色',
    'midnight': '午夜蓝', 'natural': '自然', 'standard': '标准', 'cinematic': '电影',
    'dlss': 'DLSS', 'fsr': 'FSR', 'xess': 'XeSS', 'mvfg': 'MVFG', 'dittosr': 'DittoSR', 'ditto': 'DittoSR',
    'rcas': 'RCAS', 'cas': 'CAS', 'nis': 'NIS', 'click': '单击左摇杆', 'hold': '按住左摇杆', 'tap': '连续轻按 A', 'holda': '按住 A',
    'en': '英语', 'de': '德语', 'fr': '法语', 'it': '意大利语', 'es': '西班牙语', 'pt-BR': '葡萄牙语（巴西）',
    'ru': '俄语', 'pl': '波兰语', 'tr': '土耳其语', 'zh-CN': '简体中文', 'zh-TW': '繁体中文',
    'es-MX': '西班牙语（拉丁美洲）', 'pt-PT': '葡萄牙语（葡萄牙）', 'ko-KR': '韩语',
    'auto-precision': '自动 · 精度优先', 'auto-performance': '自动 · 性能优先',
    'm-int8': 'M · 精度优先', 'm-perf': 'M · 性能优先', 'l-int8': 'L · 精度优先', 'l-perf': 'L · 性能优先',
    'green': '绿色', 'purple': '紫色', 'both': '同时输出', 'controller speaker': '手柄扬声器',
    'bluetooth': '蓝牙', 'usb': 'USB', 'map': '地图', 'swipes': '滑动手势', 'map and swipes': '地图与滑动手势',
    'cross': '叉键', 'circle': '圆圈键', 'square': '方块键', 'triangle': '三角键',
    'L1': 'L1', 'R1': 'R1', 'L2': 'L2', 'R2': 'R2', 'L3': 'L3', 'R3': 'R3',
    'd-pad up': '方向键上', 'd-pad down': '方向键下', 'd-pad left': '方向键左', 'd-pad right': '方向键右',
    'options': 'Options', 'touchpad click': '按下触摸板',
}
LABELS = {
    'raw_reflections': '原始反射', 'full_reflections': '全精度反射',
    'texture_sharpness': '纹理清晰度', 'anisotropic_filtering': '16 倍各向异性过滤',
    'upscaler_stabilise': 'DLSS 画面稳定', 'first_person_on_foot': '允许步行时切换第一人称',
    'first_person_vehicle': '允许驾驶时切换第一人称',
    'console': '主机模式', 'hdr': 'HDR 输出', 'frame_rate': '帧率上限', 'upscaler': '超分辨率技术',
    'hdr_peak_brightness': 'HDR 峰值亮度', 'rain_fix': '降雨修复', 'first_person_fov': '第一人称视野',
    'graphics_quality_preset': '画质预设', 'frame_generator': '帧生成技术', 'panel_scale': '性能面板大小',
    'language': '核心提示语言', 'vsync': '垂直同步', 'haptics_gain': '手柄触觉反馈增益',
    'reflex': 'NVIDIA Reflex 低延迟', 'antilag2': 'AMD Anti-Lag 2 低延迟', 'mfg_unlocker': '多帧生成解锁',
    'gamma': '伽马校正', 'stream_budget': '纹理与模型流送预算', 'card_budget': '显存上限',
    'dlss_preset': 'DLSS 模型预设',
}
ABOUT = {
    'first_person': '步行和驾驶时使用角色视角，也可按 F7 切换。仅支持游戏版本 1.0.2.1。',
    'raw_reflections': '由光线重建处理未滤波的反射。启动前需开启 DLSS 和光线重建，会增加显卡负载。',
    'full_reflections': '以最高细节计算光线追踪反射，会增加显卡负载。',
    'texture_sharpness': '超分辨率下保留纹理细节。栅栏或织物闪烁时可改为柔和。',
    'anisotropic_filtering': '让斜视的路面和墙面更清晰。更改后部分管线需要重新编译。',
    'upscaler_stabilise': '减轻 DLSS 画面中反射和阴影的闪烁。开启时同时过滤条纹并融合历史帧。光线重建、FSR 和 DittoSR 不使用此项。',
    'first_person_on_foot': '允许步行时用 F7 或游戏镜头键切换到第一人称。仅支持游戏版本 1.0.2.1。',
    'first_person_vehicle': '允许在载具中用 F7 或游戏镜头键切换到第一人称。仅支持游戏版本 1.0.2.1。',
    'resolution': '游戏画面输出尺寸，下次启动生效。', 'display_mode': '选择无边框全屏或窗口模式。',
    'console': 'Series S 占用显存较少，Series X 可显示更多细节。', 'frame_rate': '限制游戏本身的帧率，不包含生成的帧。',
    'upscaler': '选择放大画面的算法。关闭时使用游戏自带的缩放方式。',
    'upscaler_mode': '决定内部渲染分辨率。质量越高，显卡需要处理的像素越多。',
    'upscaler_sharpening': '调整超分辨率处理后的画面锐度。', 'frame_generation': '选择输出帧数的倍率，需要显卡和所选技术支持。',
    'frame_generator': '选择生成中间帧的技术。不同技术支持的倍率不同。',
    'hdr': '需要显示器支持 HDR，并在 Windows 中开启 HDR。',
    'hdr_peak_brightness': '根据显示器的峰值亮度设置，单位为尼特。', 'hdr_black_level': '调节 HDR 画面暗部的黑色深度。',
    'hdr_brightness': '调节 HDR 画面的整体亮度。', 'hdr_paper_white': '调节 HDR 模式下菜单和界面的亮度，单位为尼特。',
    'neural_rendering': '使用 DLSS 5 的神经渲染处理画面，需硬件与运行库支持。',
    'neural_rendering_scale': '调整神经渲染模型处理画面的分辨率比例。',
    'neural_rendering_passes': '每帧重复处理的次数。次数越多，显卡负担和显存占用越高。8 GB 显卡或可用显存不足时只处理一次。',
    'neural_rendering_style': '自然保留游戏原本的曝光和色彩。标准和电影会增强对比度、加深阴影。',
    'neural_rendering_strength': '调整神经渲染画面与原始画面的混合比例。数值越低，保留的原始光照越多。',
    'neural_rendering_detail': '调整表面细节和细微对比度。降低此项可减弱锐化，不影响分辨率。',
    'neural_rendering_local_tone': '调整局部对比度和色调映射强度，默认为 0%。',
    'neural_rendering_skin_detail': '调整人物皮肤的细节强度。自动使用模型默认值。',
    'neural_rendering_auto_mask': '让 DLSS 5 自动为人物和前景生成遮罩，默认开启。',
    'neural_rendering_preset': '自动由驱动选择。A 是主模型，B 更轻量、速度更快。',
    'taa': '0 为关闭，大于 0 为开启，默认值为 1。VODKA 使用外部超分辨率技术时会保持开启。',
    'texture_detail': '将游戏请求的流送纹理降低一或两级，可节省显存。可在 F9 性能面板查看显存占用。',
    'frame_warp': '启用实验性的 NVIDIA Reflex 2 帧变换，降低视角移动的延迟。',
    'frame_warp_reach': '限制帧变换对单帧画面的最大旋转角度。',
    'draw_scale': '统一调整物体和草地的显示距离。单独设置的细节距离优先。',
    'crowd_density': '调整街道上的行人数量。', 'traffic_density': '调整道路交通和停放车辆的数量。',
    'rain_fix': '尝试恢复自由探索时缺失的降雨。', 'panel_scale': '同时缩放性能面板和面板文字。',
    'left_stick_sensitivity': '调节左摇杆移动幅度。', 'right_stick_sensitivity': '调节右摇杆移动幅度。',
    'left_stick_curve': '调整左摇杆轻微移动时的响应。', 'right_stick_curve': '调整右摇杆轻微移动时的响应。',
    'weather_fix': '尝试修复天气长时间不变化的问题。', 'perf_overlay': '选择游戏启动时显示的性能面板。游戏中可按 F9 切换。',
    'controls': '自动模式下，键鼠和手柄都可以使用。', 'sensitivity': '按各核心的基础灵敏度等比例调节鼠标转向速度。',
    'prompts': '选择游戏内显示的按键图标。', 'language': '核心提示语言不影响游戏字幕。启动器和 F10 菜单始终使用简体中文。',
    'perf_alerts': '自动模式仅在显存、内存或着色器编译影响帧率时提醒。可在这里关闭提醒。',
    'hide_pipeline_banner': '只隐藏游戏顶部的管线进度，不影响编译或缓存。',
    'first_person_fov': '调节第一人称水平视野角度。部分核心可以单独设置载具视野。',
    'fov_first_vehicle': '调节驾驶时的第一人称水平视野，适用于游戏版本 1.0.2.1。',
    'fov_third_on_foot': '调节步行时的第三人称水平视野，适用于游戏版本 1.0.2.1。',
    'fov_third_vehicle': '调节驾驶时的第三人称水平视野，适用于游戏版本 1.0.2.1。',
    'nvapi_cvv': '在支持大容量 BAR 的 NVIDIA 显卡上，让处理器可以直接访问部分显存。下次启动生效。',
    'ds_trigger_strength': '调整 DualSense 自适应扳机阻力，也可关闭阻力。',
    'ds_lightbar': '设置 DualSense 灯条的颜色或关闭灯条。',
    'ds_haptics': '通过 USB 向 DualSense 发送触觉反馈。',
    'haptics_gain': '调节通过 USB 连接的 DualSense 触觉反馈强度。',
    'exposure': '调整画面的明暗，正值提亮，负值压暗。',
    'upscaler_sharpener': '在 VODKA 中，DLSS 和 FSR 都可使用 RCAS 或 NIS，CAS 仅适用于 DLSS。',
    'panel_corner': '选择小型和中型性能面板的位置。',
    'panel_opacity': '调整中型和大型性能面板的背景不透明度。',
    'panel_color': '选择性能面板的背景颜色。',
    'panel_small_detail': '在小型性能面板中显示帧时间和 1% 低帧率。',
    'fg_backend': '选择 DLSS 帧生成的显示节奏控制方式。Streamline 需要相应的运行库。',
    'stream_budget': '限制游戏流送纹理和模型的内存用量。设得太低可能导致纹理反复加载。',
    'card_budget': '限制核心可用的显存预算，不会增加显卡的实际容量。',
    'mfg_unlocker': '在支持的显卡上解锁额外帧生成倍率，部分型号需要另装组件。',
}
GROUP_KEYS = {
    '显示': 'console resolution display_mode frame_rate frame_pacing vsync sync_interval allow_tearing ultrawide stretch hdr hdr_peak_brightness hdr_brightness hdr_black_level hdr_paper_white gamma exposure color_filter',
    '画质': 'graphics_quality_preset texture_detail texture_sharpness anisotropic_filtering raw_reflections full_reflections draw_scale crowd_density traffic_density texture_quality directional_shadow_quality local_shadow_quality shadow_sharpness lamp_contact_shadows lighting_quality global_illumination_quality reflection_quality water_quality volumetrics_quality mirror_quality particle_quality tessellation subsurface_scatter_quality taa scaling_mode mip_bias',
    '超分与帧生成': 'upscaler upscaler_mode upscaler_stabilise upscaler_sharpening upscaler_sharpener ray_reconstruction frame_generation frame_generator fg_backend mfg_unlocker reflex antilag2 frame_warp frame_warp_reach dlss_preset dlss_int8 neural_rendering neural_rendering_scale neural_rendering_passes neural_rendering_style neural_rendering_strength neural_rendering_detail neural_rendering_local_tone neural_rendering_skin_detail neural_rendering_auto_mask neural_rendering_preset',
    '镜头与特效': 'first_person first_person_on_foot first_person_vehicle first_person_fov fov_first_vehicle fov_third_on_foot fov_third_vehicle motion_blur motion_blur_limit motion_blur_scale depth_of_field vignette aim_vignette dark_edges screen_gradient heat_haze film_grain lens_flares weather_fix rain_fix weather_rain_sky',
    '手柄': 'controls prompts ds_triggers ds_trigger_strength ds_lightbar ds_haptics haptics_gain left_stick_sensitivity left_stick_curve right_stick_sensitivity right_stick_curve ds_input controller_connection controller_vibration_strength controller_haptics_boost controller_trigger_strength controller_trigger_aim controller_trigger_shoot controller_trigger_brake controller_trigger_gas controller_trigger_stiffness controller_light_bar controller_light_bar_color controller_light_bar_jason controller_light_bar_lucia controller_wanted_stars controller_speaker controller_speaker_volume controller_mute_button controller_speaker_phone controller_cop_scanner controller_touchpad controller_touchpad_sensitivity controller_touchpad_invert controller_swipe_up controller_swipe_down controller_swipe_left controller_swipe_right controller_swipe_up_hold controller_swipe_down_hold controller_swipe_left_hold controller_swipe_right_hold controller_edge_left_paddle controller_edge_right_paddle controller_edge_left_fn controller_edge_right_fn',
    '键鼠设置': 'enabled native_kbm sensitivity native_aim aim_sensitivity invert_y wheel_invert menu_mouse keyboard_driving vehicle_auto_center native_actions aircraft_bumper_yaw aircraft_tenkeyless auto_pad_layout wheel_weapon_switch sprint_mode ads_sensitivity lmb_melee walk_scale soft_trigger_scale smooth_steering wheel_phone_back wheel_radial_panels flight_mouse stick_drag_range',
    '菜单': 'language game_language hud_placement hud_scale perf_overlay panel_scale panel_corner panel_opacity panel_color panel_small_detail perf_alerts advisor hide_pipeline_banner',
    '性能与内存': 'small_card stream_budget card_budget kept_mips_mb inflate_cache_mb dstorage_cache_gb subrender_workers preload_threads keep_graphics_pipelines lazy_pipelines async_compute gpu_crash_diagnostics nvapi_cvv',
}
INDEX = {k: (group, i) for group, keys in GROUP_KEYS.items() for i, k in enumerate(keys.split())}
BINARY = set('ds_triggers ds_haptics mfg_unlocker advisor panel_small_detail stretch vehicle_auto_center enabled keyboard_driving invert_y wheel_invert heat_haze lamp_contact_shadows native_kbm'.split())


def title(key, value):
    if value == 'default':
        return '默认'
    if key in {'stream_budget', 'card_budget', 'kept_mips_mb', 'inflate_cache_mb'}:
        return value + ' MB'
    if key == 'dstorage_cache_gb':
        return value + ' GB'
    if key == 'haptics_gain':
        return value + ' dB'
    if key == 'panel_opacity':
        return value + '%'
    if key == 'perf_overlay':
        return {'0': '关闭', 'mini': '小型', '1': '完整'}[value]
    if key == 'texture_sharpness':
        return {'sharp': '清晰', 'soft': '柔和', 'off': '关闭'}[value]
    if key == 'upscaler_stabilise':
        return {'off': '关闭', 'notch': '条纹过滤', 'temporal': '时域融合', 'on': '开启', 'strong': '加强'}[value]
    if key == 'resolution':
        return value.replace('x', ' × ')
    if key == 'ds_trigger_strength' and value == 'medium':
        return '中等'
    if key == 'game_language':
        return WORDS.get(value) or WORDS[value[:2]]
    if key in ('walk_scale', 'soft_trigger_scale'):
        return f'{float(value):.0%}'
    if key == 'smooth_steering' and value.isdigit():
        return value + ' ms'
    if key in ('sensitivity', 'ads_sensitivity'):
        return value + '×'
    if key == 'frame_rate' and value.isdigit():
        return value + ' FPS'
    return WORDS.get(value, value)


def option(key, label, about, untested=False):
    group = INDEX.get(key, ('实验设置',))[0]
    text = ABOUT.get(key, about)
    if untested and group != '实验设置':
        text += ' 此项为实验设置。'
    return dict(id=key, group=group, label=LABELS.get(key, label), description=text,
                choices=[dict(value='default', label='默认')], default='default', kind='choice')


def attach(row, core, file, key, choices):
    values = {'default': 'default'}
    if not isinstance(choices, dict):
        choices = {v: v for v in choices}
    values.update(choices)
    assert core not in row and len(values) > 1, (row, core)
    row[core] = dict(file=file, key=key, values=values)
    seen = {c['value'] for c in row['choices']}
    for value in values:
        if value not in seen:
            row['choices'].append(dict(value=value, label=title(row['id'], value)))


def graphics(data, tr, zh):
    model = {}
    aliases = {new: old for old, new in data['alias'].items()}
    aliases.update(hdr_peak_nits='hdr_peak_brightness', fov_first_on_foot='first_person_fov')
    for core in ['vodka', 'larp']:
        for key, (section, label, about, *values) in data[core].items():
            # The shared shortcuts and LARP_PERF_OVERLAY handle these in Dayline.
            # VODKA's per-context controller button remapper stays separate.
            if core == 'vodka' and (key in ('perf_overlay', 'menu_key', 'first_person_key', 'panel_key')
                                    or key.startswith('controller_remap_')):
                continue
            uid = aliases.get(key, key)
            row = model.setdefault(uid, option(uid, tr.get(label, label), tr.get(about, ''), section == 'Untested'))
            if core == 'vodka' and key == 'resolution':
                attach(row, core, 'env', 'LARP_RESOLUTION', values)
            else:
                attach(row, core, 'settings', key, values)

    for key, (store, _, _, *choices) in data['extra'].items():
        if key in ('panel_shown', 'graphics_preset', 'analog_triggers'):
            continue  # Non-persistent state or two-setting action.
        prefix = 'look.start.' + key
        row = model.setdefault(key, option(key, zh[prefix + '.label'], zh[prefix + '.about']))
        if key == 'panel_scale':
            choices = {v + '%': v for v in choices}
        elif key in BINARY:
            choices = {{'0': 'off', '1': 'on'}.get(v, v): v for v in choices}
        attach(row, 'larp', 'menu' if store == 'Menu' else 'controls', key, choices)

    # The unified menu replaces LarpCity's old style, font and opacity controls.
    model['console'] = option('console', '', '')
    attach(model['console'], 'larp', 'menu', 'console', ['series-s', 'series-x'])
    for key in ('console', 'stream_budget', 'card_budget'):
        row = model[key]
        attach(row, 'vodka', 'arg', '--' + key.replace('_', '-'), row['larp']['values'])
    return model

SWITCH = {'off': '0', 'on': '1'}


def engine(model):
    def add(uid, group, label, text, file, native_key, values, cores=('vodka',)):
        row = model.setdefault(uid, option(uid, label, text))
        row['group'] = group
        for core in cores:
            attach(row, core, file, native_key, values)

    both = ('vodka', 'larp')
    # LARP now separates the initial view from permission to switch in each context.
    attach(model['first_person'], 'larp', 'env', 'LARP_FIRST_PERSON', ['off', 'on'])
    for key in ('ds_trigger_strength', 'ds_lightbar', 'perf_overlay', 'haptics_gain', 'weather_fix'):
        row = model[key]
        env = 'LARP_' + key.upper() + ('_DB' if key == 'haptics_gain' else '')
        attach(row, 'vodka', 'env', env, SWITCH if key == 'weather_fix' else row['larp']['values'])
    for key in ('ds_triggers', 'ds_haptics'):
        attach(model[key], 'vodka', 'env', 'LARP_' + key.upper(), SWITCH)
    attach(model['language'], 'vodka', 'env', 'VODKA_OVERLAY_LANGUAGE', ['zh-CN', 'en'])
    attach(model['prompts'], 'vodka', 'controls', 'Prompts', ['auto', 'xbox', 'playstation', 'keys'])
    add('game_language', '菜单', '游戏语言', '选择游戏文本和字幕使用的语言。', 'env', 'LARP_GAME_LANGUAGE',
        'en-US fr-FR de-DE it-IT es-ES es-MX pt-BR pt-PT ru-RU pl-PL ko-KR zh-CN zh-TW'.split())
    add('vsync', '显示', '垂直同步', '减少画面撕裂，可能增加操作延迟。', 'env', 'LARP_VSYNC', SWITCH)
    add('allow_tearing', '显示', '允许画面撕裂', '可能降低输入延迟。出现水平断层时可以关闭。', 'env',
        'LARP_NO_TEARING', {'off': '1', 'on': '0'}, both)
    add('ultrawide', '显示', '超宽屏适配', '为超宽屏输出启用画幅适配。VODKA 仅在分辨率为默认时使用此开关，指定分辨率后按所选尺寸自动适配。', 'env', 'LARP_ULTRAWIDE', SWITCH)
    add('dlss_preset', '超分与帧生成', 'DLSS 模型预设', '选择 DLSS 超分辨率模型，支持情况取决于运行库。', 'env',
        'LARP_DLSS_PRESET', list('MLKJEDCBA'))
    add('dlss_int8', '超分与帧生成', 'DLSS 低精度推理', '需要安装相应的 INT8 运行库。', 'env', 'LARP_DLSS_INT8',
        ['auto-precision', 'auto-performance', 'm-int8', 'm-perf', 'l-int8', 'l-perf'])
    add('mip_bias', '画质', '纹理采样偏移', '在纹理采样时调整清晰度。负值更锐利，也可能增加闪烁。', 'env',
        'LARP_MIP_BIAS', ['auto', '-2', '-1.5', '-1', '-0.5', '0', '0.5', '1'])
    for uid, label, desc, values in [
        ('subrender_workers', '渲染线程数', '选择参与渲染命令录制的线程数。', ['5', '6', '7', '8']),
        ('preload_threads', '预编译线程', '线程越多，占用的处理器资源越多。', ['low', 'medium', 'high', 'max']),
        ('keep_graphics_pipelines', '保留图形管线', '减少重复编译，额外占用系统内存。', SWITCH),
        ('kept_mips_mb', '纹理缓存预算', '限制缓存纹理层级使用的内存。', ['256', '512', '1024', '2048', '4096']),
        ('dstorage_cache_gb', '解压缓存上限', '设置磁盘上解压缓存的容量。', ['1', '2', '4', '8', '16', '32', '64']),
    ]:
        add(uid, '性能与内存', label, desc, 'env', 'LARP_' + uid.upper(), values, both)
    add('inflate_cache_mb', '性能与内存', '内存解压缓存', '设置在内存中保留的解压数据大小。', 'env',
        'LARP_INFLATE_CACHE_MB', ['0', '256', '512', '1024', '2048'])
    add('gpu_crash_diagnostics', '性能与内存', '显卡崩溃诊断', '记录显卡异常的额外信息，可能影响性能。', 'env',
        'LARP_D3D12_DRED', SWITCH, both)
    add('async_compute', '性能与内存', '异步计算队列', '允许显卡并行执行部分计算任务。驱动不稳定时可关闭。',
        'env', 'LARP_ASYNC_COMPUTE', SWITCH)
    add('lazy_pipelines', '性能与内存', '延迟编译图形管线', '加快启动，首次进入新区域可能有卡顿。',
        'env', 'LARP_LAZY_PIPELINES', SWITCH)
    add('hide_pipeline_banner', '菜单', '隐藏着色器进度', '准备着色器时隐藏进度条。', 'env',
        'LARP_HIDE_PIPELINE_BANNER', SWITCH)
    add('ds_input', '手柄', 'PlayStation 输入方式', '手柄无法识别时可尝试 SDL 输入。', 'env',
        'LARP_DS_SDL', {'native': '0', 'sdl': '1'})
    for uid, native_key, label, text in [
        ('enabled', 'Enabled', '启用键鼠', '允许使用键盘和鼠标操作游戏。'),
        ('keyboard_driving', 'KeyboardDriving', '键盘驾驶', '使用移动键控制油门、刹车和方向。'),
        ('native_aim', 'NativeAim', '原生鼠标瞄准', '使用原生鼠标输入控制瞄准。'),
        ('menu_mouse', 'MenuMouse', '菜单鼠标', '允许在游戏菜单中使用鼠标。'),
        ('native_actions', 'NativeActions', '原生键鼠动作', '启用独立的车灯、快速投掷等动作。'),
        ('aircraft_bumper_yaw', 'AircraftBumperYaw', '经典飞行操控', '使用肩键偏航，启用独立的飞机滚转和开火键。调整手柄映射需开启原生键鼠动作。'),
        ('aircraft_tenkeyless', 'AircraftTenkeyless', '无小键盘飞行操控', '需先开启经典飞行操控。驾驶飞机时，用四个键盘视角键控制俯仰和滚转。'),
        ('auto_pad_layout', 'AutoPadLayout', '自动调整手柄布局', '使用键鼠时自动适配游戏的手柄按键方案。'),
        ('wheel_weapon_switch', 'WheelWeaponSwitch', '滚轮切换武器', '用鼠标滚轮切换武器。'),
        ('invert_y', 'InvertY', '反转鼠标纵轴', '鼠标向前移动时视角向下。'),
    ]:
        add(uid, '键鼠设置', label, text, 'controls', native_key, SWITCH)
        if uid in ('enabled', 'keyboard_driving'):
            attach(model[uid], 'larp', 'controls', uid, SWITCH)
    attach(model['vehicle_auto_center'], 'vodka', 'controls', 'VehicleAutoCenter', ['on', 'auto', 'off'])
    # VODKA and LarpCity measure mouse speed in different units.
    steps = model['sensitivity']['larp']['values']
    attach(model['sensitivity'], 'vodka', 'controls', 'Sensitivity',
           {n: format(float(n) * 0.135, '.6g') for n in steps if n != 'default'})
    add('aim_sensitivity', '键鼠设置', '鼠标瞄准灵敏度', '调整原生瞄准时的鼠标转动速度。', 'controls',
        'AimSensitivity', ['0.0005', '0.001', '0.0015', '0.002', '0.003', '0.004'])
    add('sprint_mode', '键鼠设置', '自动冲刺模式', '选择自动冲刺键模拟的手柄操作。', 'controls',
        'SprintMode', ['tap', 'holda', 'click', 'hold'])

    # These additional controls are read by LarpCity's gameinput/mouse.rs.
    # ads_sensitivity scales aiming on foot, not native camera movement.
    for uid, label, text, values in [
        ('lmb_melee', '空手时左键近战', '步行且未持武器时，按鼠标左键发动近战攻击。', SWITCH),
        ('ads_sensitivity', '步行瞄准倍率', '仅在步行并瞄准武器时调整视角移动速度。', '0.1 0.25 0.5 0.75 1 1.25 1.5 1.75 2'),
        ('walk_scale', '步行速度', '按住步行键时，模拟左摇杆推到的幅度。', '0.1 0.25 0.4 0.5 0.75 0.95'),
        ('soft_trigger_scale', '轻按扳机力度', '按住轻按扳机键时，模拟左右扳机按下的深度。', '0.05 0.1 0.25 0.45 0.5 0.75 0.95'),
        ('smooth_steering', '键盘转向过渡', '驾驶时逐渐增加转向幅度。时间越长，转向越平缓。', 'off 30 60 90 120 180 240 360 500'),
        ('flight_mouse', '鼠标飞行控制', '驾驶飞行器时，使用鼠标控制飞行方向。', SWITCH),
        ('wheel_phone_back', '驾驶时手机返回', '驾驶时允许用 Ctrl 返回手机上一级菜单。', SWITCH),
        ('wheel_radial_panels', '滚轮切换轮盘分页', '打开轮盘时，用滚轮模拟左右肩键切换分页。', SWITCH),
        ('stick_drag_range', '摇杆拖动距离', '解谜时，鼠标移动多远才算把摇杆推到底。', '50 100 200 400 800 1600 3200 5000'),
    ]:
        add(uid, '键鼠设置', label, text, 'controls', uid,
            values.split() if isinstance(values, str) else values, ('larp',))


# Map the actual buttons for a Classic in-game pad layout (Modern PC controls
# in LarpCity). LarpCity names A "sprint" and X "jump", even when the Default
# pad layout shown by the stock Classic PC preset gives them other actions.
BINDINGS = {
    'MoveUp': ('move_up', '前进 / 油门'), 'MoveDown': ('move_down', '后退 / 刹车'),
    'MoveLeft': ('move_left', '左移 / 向左转'), 'MoveRight': ('move_right', '右移 / 向右转'),
    'Sprint': (None, '自动冲刺'), 'RT': ('shoot_key', '射击 / 攻击'), 'LT': ('aim_key', '瞄准 / 制动'),
    'A': ('sprint', '奔跑 / 确认'), 'B': ('reload', '装弹 / 取消 / 近战'), 'X': ('jump', '跳跃 / 攀爬'),
    'Y': ('enter_vehicle', '上下车'), 'LB': ('weapon_wheel', '武器轮盘'), 'RB': ('cover', '掩体 / 车内射击'),
    'LS': ('crouch', '蹲下'), 'RS': ('look_behind', '向后看'), 'Menu': ('menu', '暂停菜单'),
    'View': ('view', '地图 / 视角'), 'DpadUp': ('dpad_up', '方向键上 / 手机'),
    'DpadDown': ('dpad_down', '方向键下'), 'DpadLeft': ('dpad_left', '方向键左'),
    'DpadRight': ('dpad_right', '方向键右 / 互动'), 'Headlights': ('headlights', '车灯'),
    'QuickThrow': (None, '快速投掷 / 引爆'), 'SwitchShoulder': (None, '切换瞄准肩位'),
    'Dive': (None, '潜水'), 'VehicleAim': (None, '车内瞄准'), 'Horn': ('horn', '鸣笛'),
    'Handbrake': ('handbrake', '手刹'), 'AircraftYawLeft': ('flight_yaw_left', '飞机向左偏航'),
    'AircraftYawRight': ('flight_yaw_right', '飞机向右偏航'), 'AircraftPitchForward': ('flight_pitch_down', '压低机头'),
    'AircraftPitchBack': ('flight_pitch_up', '抬高机头'), 'AircraftGear': ('flight_gear', '收放起落架'),
    'Focus': ('focus', '专注 / 特殊能力'), 'RightStickMouse': ('right_stick_mouse', '鼠标模拟右摇杆'),
    'LookUp': ('right_stick_up', '右摇杆向上'), 'LookDown': ('right_stick_down', '右摇杆向下'),
    'LookLeft': ('right_stick_left', '右摇杆向左'), 'LookRight': ('right_stick_right', '右摇杆向右'),
}


# VODKA shares these optional, initially unbound controls with LARP only.
VODKA_FLIGHT = {
    'AircraftRollLeft': 'flight_roll_left',
    'AircraftRollRight': 'flight_roll_right',
    'AircraftFire': 'flight_fire',
}


# LARP's build_bindings reads these additional keys from controls.ini. They
# emit the same pad buttons as existing actions, without context filtering.
LARP_AUXILIARY = {
    'melee': ('近战（附加键）', '按下手柄 X，和跳跃键相同。实际动作取决于游戏内的手柄布局和场景。'),
    'confirm': ('确认（附加键）', '按下手柄 A。在菜单中确认，游戏中也会触发奔跑键的动作。'),
    'cancel': ('取消（附加键）', '按下手柄 B。在菜单中返回，游戏中也会触发装弹键的动作。'),
    'pause': ('暂停（附加键）', '按下手柄 Menu，和暂停菜单键相同。'),
    'map': ('地图（附加键）', '按下手柄 View，和地图 / 视角键相同。'),
}


def bindings(model, tr):
    actions, single, keys, ini_only = input_data()
    for action, (other, label) in BINDINGS.items():
        uid = 'control.auto_sprint' if action == 'Sprint' else 'control.' + (other or re.sub(r'(?<!^)(?=[A-Z])', '_', action).lower())
        default = actions[action]
        row = dict(id=uid, label=label, group='键位', description=f'设置“{label}”的键盘或鼠标按键。',
                   kind='key', default=default, choices=[],
                   vodka=dict(file='controls', key=action, single=action in single))
        if other:
            keys.pop(other)
            only = other in ('aim_key', 'shoot_key', 'handbrake', 'right_stick_mouse')
            row['larp'] = dict(file='controls', key=other, single=only)
        assert uid not in model
        model[uid] = row
    for key, (label, about, default) in keys.items():
        uid = 'control.' + key
        if key == 'interact':
            default = ''  # DpadRight already includes E in the unified layout.
        description = {
            'walk': '按住此键减速步行，速度可在键鼠设置中调整。',
            'radio_wheel': '键盘驾驶时打开车载电台和载具菜单。',
            'soft_trigger': '按住此键可模拟轻按扳机，适用于需要控制扳机力度的小游戏。',
            'left_stick_drag': '解谜时按住此键移动鼠标，模拟拖动左摇杆。松开后摇杆回中。',
            'right_stick_drag': '解谜时按住此键移动鼠标，模拟拖动右摇杆。松开后摇杆回中。',
            'flight_throttle_up': '驾驶飞机时加大油门，驾驶直升机时爬升。',
            'flight_throttle_down': '驾驶飞机时刹车或倒退，驾驶直升机时下降。',
            'flight_roll_left': '驾驶飞行器时向左滚转。',
            'flight_roll_right': '驾驶飞行器时向右滚转。',
            'flight_fire': '驾驶飞行器时发射机载武器。',
        }.get(key) or tr[about]
        model[uid] = dict(id=uid, label=tr[label], group='键位', description=description, kind='key',
                          default=default, choices=[], larp=dict(file='controls', key=key, single=False))
    for action, key in VODKA_FLIGHT.items():
        row = model['control.' + key]
        assert row['default'] == actions[action], action
        row['vodka'] = dict(file='controls', key=action, single=action in single)
        row['description'] += 'VODKA 需开启经典飞行操控。'
    # Keep Dayline's existing defaults, including Enter and Backspace on the
    # shared A/B rows. Explicit "none" suppresses LARP's implicit shortcuts.
    for key in ini_only:
        uid = 'control.' + key
        assert uid not in model
        label, description = LARP_AUXILIARY[key]
        model[uid] = dict(id=uid, label=label, group='键位', description=description, kind='key',
                          default='', choices=[], larp=dict(file='controls', key=key, single=False))


def kovak(model, data):
    # Read Kovak's own table. Its renderer supports only a subset of the
    # VODKA options, even when the names match.
    for key, (_, _, _, *choices) in data['kovak'].items():
        if key == 'resolution':
            attach(model[key], 'kovak', 'env', 'KOVAK_RESOLUTION', choices)
        else:
            attach(model[key], 'kovak', 'settings', key, choices)
    raw = read(K / 'desktop/src-tauri/src/bindings.rs')
    actions = set(re.findall(r'"(\w+)"', between(raw, 'pub const ACTION_KEYS:', '];')))
    singles = set(re.findall(r'"(\w+)"', between(raw, 'pub const SINGLE_KEY_ACTIONS:', '];')))
    assert actions == set(BINDINGS)
    fields = set(re.findall(r'out.push_str\(&format!\("(\w+) = ', raw))
    # Restrict shared runtime switches to names present in the Kovak source.
    env = set()
    for tree in ('engine', 'runtime'):
        for path in (K / tree).rglob('*.rs'):
            if path.name != 'manifest.rs':
                env.update(re.findall(r'"(KOVAK_[A-Z_0-9]+)"', read(path)))
    for entry in model.values():
        if 'kovak' in entry or 'vodka' not in entry:
            continue
        source = entry['vodka']
        file, key = source['file'], source['key']
        if file == 'controls' and key in actions:
            entry['kovak'] = dict(file='controls', key=key, single=key in singles)
        elif file == 'arg' or (file == 'controls' and key in fields):
            attach(entry, 'kovak', file, key, source['values'])
        elif file == 'env' and key.replace('LARP_', 'KOVAK_') in env:
            attach(entry, 'kovak', file, key.replace('LARP_', 'KOVAK_'), source['values'])


DARNER_SAME = (
    'display_mode', 'hdr', 'upscaler_mode', 'upscaler_sharpening', 'upscaler_sharpener',
    'ray_reconstruction', 'neural_rendering', 'hud_placement', 'hud_scale', 'exposure',
    'frame_generation', 'reflex', 'frame_warp', 'nvapi_cvv', 'texture_detail',
    'depth_of_field', 'first_person', 'first_person_fov', 'vignette', 'aim_vignette',
    'dark_edges', 'heat_haze', 'crowd_density', 'traffic_density', 'scaling_mode', 'taa',
    'motion_blur', 'motion_blur_limit', 'motion_blur_scale', 'gamma', 'sync_interval',
    'panel_scale', 'desired_fps', 'directional_shadow_quality', 'global_illumination_quality',
    'graphics_quality_preset', 'lighting_quality', 'local_shadow_quality', 'mirror_quality',
    'particle_quality', 'reflection_quality', 'subsurface_scatter_quality', 'tessellation',
    'texture_quality', 'volumetrics_quality', 'water_quality', 'async_compute_enabled',
    'alpha_transmission', 'bvh_quality', 'damage_models_enabled', 'decal_quality',
    'deepsurface_quality', 'directional_screen_space_shadow_quality', 'fur_display_quality',
    'grass_lod', 'hair_gpu_memory_budget', 'hair_simulation_quality', 'small_cull_threshold',
    'texture_streaming_quality', 'lens_flares_screen_res_div_exponent', 'pom_quality',
    'rt_directional_shadows', 'rt_local_shadows', 'rt_lod_light_shadows', 'rt_dynamic_shadows',
    'shadow_alpha_shadow_quality', 'shadow_alpha_tinted_shadows', 'shadow_grass_shadows',
    'shadow_long_shadows', 'shadow_particle_shadows', 'shadow_soft_shadows',
    'sharpen_intensity', 'ssro_sample_count', 'transfer_queues_enabled', 'tree_quality',
    'tree_tessellation_enabled', 'imposter_quality', 'vehicle_lod_bias', 'vehicle_hd_count',
    'volumetrics_lighting_quality', 'volumetrics_raymarch_resolution_unclamped',
    'water_lighting_quality', 'water_reflection_res_x', 'water_reflection_res_y',
    'water_reflection_ssr', 'water_simulation_quality', 'water_surface_wave_sim_quality',
    'water_tessellation_quality', 'world_height_shadow_quality', 'map_msaa', 'vrs_enabled',
    'timecycle_quality',
)
DARNER_RENAMED = {
    'raw_reflections': 'rr_raw',
    'fov_first_vehicle': 'first_person_vehicle_fov',
    'fov_third_on_foot': 'third_person_fov',
    'fov_third_vehicle': 'third_person_vehicle_fov',
    'lens_flares': 'lens_flare',
    'decoration_resolution_shift': 'decoration_texture_shift',
    'lod_scale': 'object_detail_distance',
    'tex_lod_scale_global': 'texture_distance_all',
    'tex_lod_scale_mat_high': 'texture_distance_high_mat',
    'tex_lod_scale_mat_med': 'texture_distance_medium_mat',
    'tex_lod_scale_mat_low': 'texture_distance_low_mat',
    'tex_lod_scale_buildings': 'texture_distance_buildings',
    'tex_lod_scale_objects': 'texture_distance_objects',
    'tex_lod_scale_hd': 'texture_distance_hd_models',
    'tex_lod_scale_orphan_hd': 'texture_distance_lone_hd',
    'tex_lod_scale_lod': 'texture_distance_distant',
    'tex_lod_scale_slod1': 'texture_distance_far_1',
    'tex_lod_scale_slod2': 'texture_distance_far_2',
    'tex_lod_scale_slod3': 'texture_distance_far_3',
    'tex_lod_scale_slod4': 'texture_distance_far_4',
    'max_tex_upgrades_per_frame': 'texture_upgrades_a_frame',
    'ped_max_texture_quality': 'people_texture_limit',
    'ped_prop_max_texture_quality': 'people_props_texture_limit',
    'vehicle_max_texture_quality': 'vehicle_texture_limit',
    'weapon_max_texture_quality': 'weapon_texture_limit',
    'manual_mip_bias': 'texture_level_bias',
}
DARNER_SUBSETS = {
    'resolution': ('resolution', [
        '5120x2160', '5120x1440', '3840x2400', '3840x2160', '3840x1600',
        '3440x1440', '2560x1600', '2560x1440', '2560x1080', '1920x1200',
        '1920x1080', '1680x1050', '1664x936', '1280x800', '1280x720',
    ]),
    'frame_rate': ('frame_rate', ['20', '30', '40', '60', '120']),
    'upscaler': ('upscaler', ['off', 'dlss', 'fsr']),
    'dlss_preset': ('dlss_preset', {'M': 'm', 'L': 'l', 'K': 'k', 'J': 'j'}),
    'neural_rendering_scale': ('neural_rendering_scale', ['100%', '75%', '50%']),
    'frame_generator': ('frame_generator', ['dlss', 'fsr', 'xess']),
    'frame_warp_reach': ('frame_warp_reach', {v: v + '°' for v in ('1.0', '1.5', '1.9', '2.5', '3.0', '4.0')}),
    'mip_bias': ('mip_bias', ['auto', '-2', '-1.5', '-1', '-0.5', '0.5', '1']),
    'draw_scale': ('draw_distance', ['20%', '30%', '40%', '50%', '60%', '70%', '80%', '90%', '100%', '125%', '150%']),
}


def darner(model):
    # Official prebuilt Darner reads settings.ini ([picture]), --console and DARNER_* switches.
    for uid in DARNER_SAME:
        row = model[uid]
        attach(row, 'darner', 'settings', uid, [c['value'] for c in row['choices'] if c['value'] != 'default'])
    for uid, key in DARNER_RENAMED.items():
        row = model[uid]
        attach(row, 'darner', 'settings', key, [c['value'] for c in row['choices'] if c['value'] != 'default'])
    for uid, (key, choices) in DARNER_SUBSETS.items():
        attach(model[uid], 'darner', 'settings', key, choices)
    attach(model['console'], 'darner', 'arg', '--console', ['series-s', 'series-x'])
    for uid, env, choices in [
        ('allow_tearing', 'DARNER_NO_TEARING', {'off': '1', 'on': '0'}),
        ('controls', 'DARNER_CONTROLS', ['auto', 'mnk', 'pad']),
        ('prompts', 'DARNER_PROMPTS', ['auto', 'xbox', 'playstation', 'nintendo', 'keys']),
        ('ds_triggers', 'DARNER_DS_TRIGGERS', {'off': '0', 'on': '1'}),
        ('ds_trigger_strength', 'DARNER_DS_TRIGGER_STRENGTH', ['strong', 'medium', 'weak', 'off']),
        ('ds_lightbar', 'DARNER_DS_LIGHTBAR', ['dynamic', 'off', 'blue', 'red', 'amber', 'magenta', 'white']),
        ('ds_haptics', 'DARNER_DS_HAPTICS', {'off': '0', 'on': '1'}),
        ('haptics_gain', 'DARNER_HAPTICS_GAIN_DB', [c['value'] for c in model['haptics_gain']['choices'] if c['value'] != 'default']),
        ('fg_backend', 'DARNER_FG_BACKEND', ['ngx', 'streamline']),
        ('mfg_unlocker', 'DARNER_MFG_UNLOCKER', SWITCH),
        ('card_budget', 'DARNER_CARD_BUDGET_MB', [c['value'] for c in model['card_budget']['choices'] if c['value'] != 'default']),
        ('gpu_crash_diagnostics', 'DARNER_D3D12_DRED', SWITCH),
        ('advisor', 'DARNER_ADVISOR', {'on': '1', 'off': '0'}),
        ('language', 'DARNER_LANGUAGE', [c['value'] for c in model['language']['choices'] if c['value'] != 'default']),
    ]:
        attach(model[uid], 'darner', 'env', env, choices)


def catalog():
    tr, zh = translations()
    data = native()
    model = graphics(data, tr, zh)
    engine(model)
    bindings(model, tr)
    kovak(model, data)
    darner(model)
    attach(model['ds_input'], 'larp', 'env', 'LARP_DS_SDL', {'default':'default','sdl':'1','native':'0'})
    # Dayline owns the F9 shortcut and painter across all three cores.
    for key in ('panel_corner', 'panel_color', 'panel_opacity', 'panel_small_detail'):
        del model[key]
    attach(model['hide_pipeline_banner'], 'larp', 'env', 'UNIFIED_HIDE_PIPELINE_BANNER', SWITCH)
    for key in ('frame_rate', 'sensitivity', 'haptics_gain'):
        choices = model[key]['choices']
        choices[1:] = sorted(choices[1:], key=lambda c: float(c['value']))
    sizes = model['resolution']['choices']
    sizes[1:] = sorted(sizes[1:], key=lambda c: tuple(map(int, c['value'].split('x'))), reverse=True)
    presets = model['dlss_preset']['choices']
    presets[1:] = ([c for c in presets[1:] if c['value'] == 'auto']
                   + sorted((c for c in presets[1:] if c['value'] != 'auto'), key=lambda c: c['value'], reverse=True))
    result = sorted(model.values(), key=lambda r: (GROUPS.index(r['group']), INDEX.get(r['id'], ('', 999))[1]))
    for row in result:
        for core in ('vodka', 'larp', 'kovak', 'darner'):
            if core not in row or row['kind'] == 'key':
                continue
            values = row[core]['values']
            assert set(values) <= {c['value'] for c in row['choices']}
            assert len(values) == len(set(values.values())), row
        assert row['description'] and row['label'], row['id']
    return result


if __name__ == '__main__':
    rows = catalog()
    (ROOT / 'catalog.json').write_bytes((json.dumps(rows, ensure_ascii=False, indent=2) + '\n').encode())
    print(len(rows), 'items,', {k: sum(k in r for r in rows) for k in ('vodka', 'larp', 'kovak', 'darner')})

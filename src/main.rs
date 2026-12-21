//! «Боярство» — панорамная сцена в духе Myst.
//!
//! Рендер: один фуллскрин-квад (2D-меш) с кастомным WGSL-шейдером. Шейдер
//! для каждого пикселя строит направление луча по yaw/pitch и сэмплит
//! эквиректангулярную панораму (360° по горизонтали, 180° по вертикали).
//! Управление: перетаскивание пальцем или мышью; взгляд следует за пальцем
//! с экспоненциальным сглаживанием. Горизонталь зациклена на полный оборот,
//! наклон ограничен по вертикали, чтобы нельзя было «перекувырнуться».

use std::f32::consts::{PI, TAU};

use bevy::{
    asset::{AssetMetaCheck, LoadState, RenderAssetUsages},
    image::{ImageAddressMode, ImageFilterMode, ImageSamplerDescriptor},
    input::{mouse::MouseButton, touch::Touches},
    mesh::Indices,
    prelude::*,
    render::render_resource::{AsBindGroup, PrimitiveTopology, ShaderType},
    shader::ShaderRef,
    sprite_render::{Material2d, Material2dPlugin},
};

const PANORAMA_PATH: &str = "textures/panorama_hd.jpg";
const SHADER_PATH: &str = "shaders/panorama.wgsl";

const DEG: f32 = PI / 180.0;
/// Базовый вертикальный угол обзора.
const BASE_VFOV: f32 = 60.0 * DEG;
/// Минимальный горизонтальный угол обзора: в портретной ориентации
/// вертикальный FOV расширяется, чтобы на узком экране было видно достаточно сцены.
const MIN_HFOV: f32 = 58.0 * DEG;
/// Максимальный наклон взгляда вверх/вниз (комфортный предел).
const MAX_PITCH: f32 = 50.0 * DEG;
/// Строка текстуры, где нарисован горизонт (доля высоты, 0 — верх).
const HORIZON_V: f32 = 0.55;
/// Ширина полосы сшивки у шва панорамы (доля ширины текстуры).
/// В этой полосе шейдер плавно смешивает края картинки с зеркальной копией.
const SEAM_BLEND: f32 = 0.02;
/// Скорость экспоненциального сглаживания взгляда, 1/с.
const LOOK_SMOOTH: f32 = 12.0;
/// Защита от «телепортации» при кривом событии ввода (CSS-пиксели за кадр).
const MAX_DELTA_PER_FRAME: f32 = 600.0;

/// Состояние взгляда. `target_*` меняется вводом, `yaw/pitch` догоняют его
/// экспоненциальным сглаживанием (инерция).
#[derive(Resource)]
struct ViewState {
    yaw: f32,
    pitch: f32,
    target_yaw: f32,
    target_pitch: f32,
    active_touch: Option<u64>,
    last_touch_pos: Option<Vec2>,
    last_mouse_pos: Option<Vec2>,
    ready: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.0,
            target_yaw: 0.0,
            target_pitch: 0.0,
            active_touch: None,
            last_touch_pos: None,
            last_mouse_pos: None,
            ready: false,
        }
    }
}

/// Хэндл текстуры панорамы — нужен, чтобы отслеживать загрузку.
#[derive(Resource)]
struct PanoramaImage(Handle<Image>);

/// Униформа шейдера. Раскладка полностью совпадает с WGSL-структурой `Uniforms`.
#[derive(Clone, Copy, Debug, ShaderType, Default)]
struct PanoramaUniform {
    /// x = yaw (рад), y = pitch (рад), z = tan(vfov/2), w = aspect
    view: Vec4,
    /// x = строка горизонта (v), y = ширина полосы сшивки у шва, z/w — резерв
    mapping: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct PanoramaMaterial {
    #[uniform(0)]
    params: PanoramaUniform,
    #[texture(1)]
    #[sampler(2)]
    texture: Handle<Image>,
}

impl Material2d for PanoramaMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }
}

/// Небольшой мост для отладки/автотестов на вебе: последнее состояние взгляда
/// и окна. На нативе модуль не компилируется.
#[cfg(target_arch = "wasm32")]
mod wasm_api {
    use super::ViewState;
    use std::sync::atomic::{AtomicU32, Ordering};

    static YAW: AtomicU32 = AtomicU32::new(0);
    static PITCH: AtomicU32 = AtomicU32::new(0);
    static WIDTH: AtomicU32 = AtomicU32::new(0);
    static HEIGHT: AtomicU32 = AtomicU32::new(0);
    static SCALE: AtomicU32 = AtomicU32::new(0);
    static VFOV: AtomicU32 = AtomicU32::new(0);

    pub fn publish(view: &ViewState, width: f32, height: f32, scale: f32, vfov: f32) {
        YAW.store(view.yaw.to_bits(), Ordering::Relaxed);
        PITCH.store(view.pitch.to_bits(), Ordering::Relaxed);
        WIDTH.store(width.to_bits(), Ordering::Relaxed);
        HEIGHT.store(height.to_bits(), Ordering::Relaxed);
        SCALE.store(scale.to_bits(), Ordering::Relaxed);
        VFOV.store(vfov.to_bits(), Ordering::Relaxed);
    }

    /// [yaw, pitch, window_width, window_height, scale_factor, vfov] в радианах/пикселях.
    #[wasm_bindgen::prelude::wasm_bindgen]
    pub fn boyarstvo_state() -> Vec<f32> {
        vec![
            f32::from_bits(YAW.load(Ordering::Relaxed)),
            f32::from_bits(PITCH.load(Ordering::Relaxed)),
            f32::from_bits(WIDTH.load(Ordering::Relaxed)),
            f32::from_bits(HEIGHT.load(Ordering::Relaxed)),
            f32::from_bits(SCALE.load(Ordering::Relaxed)),
            f32::from_bits(VFOV.load(Ordering::Relaxed)),
        ]
    }
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    console_error_panic_hook::set_once();

    App::new()
        .add_plugins(
            DefaultPlugins
                .set(ImagePlugin {
                    default_sampler: ImageSamplerDescriptor {
                        // По U текстура повторяется бесшовно (зацикленная панорама),
                        // по V — прижимаем край, чтобы не было артефактов.
                        address_mode_u: ImageAddressMode::Repeat,
                        address_mode_v: ImageAddressMode::ClampToEdge,
                        address_mode_w: ImageAddressMode::ClampToEdge,
                        mag_filter: ImageFilterMode::Linear,
                        min_filter: ImageFilterMode::Linear,
                        mipmap_filter: ImageFilterMode::Linear,
                        ..default()
                    },
                })
                // На вебе не запрашиваем .meta-файлы ассетов (это лишние 404 в консоли).
                .set(AssetPlugin {
                    meta_check: AssetMetaCheck::Never,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Боярство".into(),
                        canvas: Some("#bevy".into()),
                        fit_canvas_to_parent: true,
                        prevent_default_event_handling: true,
                        resolution: (1280, 720).into(),
                        ..default()
                    }),
                    ..default()
                }),
        )
        .add_plugins(Material2dPlugin::<PanoramaMaterial>::default())
        .insert_resource(ClearColor(Color::srgb(0.012, 0.016, 0.024)))
        .init_resource::<ViewState>()
        .add_systems(Startup, setup)
        .add_systems(Update, (look_input, smooth_view, update_panorama).chain())
        .run();
}

fn setup(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<PanoramaMaterial>>,
) {
    commands.spawn(Camera2d);

    let texture = asset_server.load(PANORAMA_PATH);
    commands.insert_resource(PanoramaImage(texture.clone()));

    let material = materials.add(PanoramaMaterial {
        params: PanoramaUniform {
            view: Vec4::new(0.0, 0.0, (BASE_VFOV * 0.5).tan(), 16.0 / 9.0),
            mapping: Vec4::new(HORIZON_V, SEAM_BLEND, 0.0, 0.0),
        },
        texture,
    });

    commands.spawn((
        Mesh2d(meshes.add(fullscreen_quad())),
        MeshMaterial2d(material),
        Name::new("Panorama"),
    ));
}

/// Квад 2×2 в clip space: позиции уже в [-1, 1], поэтому вершинный шейдер
/// пишет их напрямую в `clip_position` и меш всегда накрывает экран целиком,
/// независимо от размеров окна и его аспекта. UV — как у картинки:
/// (0, 0) — левый верх, (1, 1) — правый низ.
fn fullscreen_quad() -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [-1.0_f32, -1.0, 0.0], // левый низ
            [1.0, -1.0, 0.0],      // правый низ
            [1.0, 1.0, 0.0],       // правый верх
            [-1.0, 1.0, 0.0],      // левый верх
        ],
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![
            [0.0_f32, 1.0], // левый низ
            [1.0, 1.0],     // правый низ
            [1.0, 0.0],     // правый верх
            [0.0, 0.0],     // левый верх
        ],
    );
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

/// Размер области отрисовки в CSS-пикселях — в тех же единицах, в которых
/// Bevy отдаёт координаты касаний и курсора. На вебе берём прямоугольник
/// канваса из DOM (надёжнее, чем логический размер окна: winit в некоторых
/// окружениях сообщает физический размер без учёта DPR). На нативе —
/// логический размер окна.
fn viewport_size(window: &Window) -> (f32, f32) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some((w, h)) = css_canvas_size() {
            if w > 1.0 && h > 1.0 {
                return (w, h);
            }
        }
    }
    (window.width().max(1.0), window.height().max(1.0))
}

#[cfg(target_arch = "wasm32")]
fn css_canvas_size() -> Option<(f32, f32)> {
    let window = web_sys::window()?;
    let document = window.document()?;
    let canvas = document.get_element_by_id("bevy")?;
    let rect = canvas.get_bounding_client_rect();
    Some((rect.width() as f32, rect.height() as f32))
}

fn aspect_of(window: &Window) -> f32 {
    let (w, h) = viewport_size(window);
    (w / h.max(1.0)).max(0.05)
}

/// Вертикальный FOV с учётом аспекта: в портрете расширяем вертикаль,
/// чтобы горизонтальный угол обзора не становился слишком узким.
fn vertical_fov(aspect: f32) -> f32 {
    let needed = 2.0 * ((MIN_HFOV * 0.5).tan() / aspect).atan();
    BASE_VFOV.max(needed)
}

/// Симметричный предел наклона. Нижняя граница валидных строк текстуры —
/// высота `-(1 - HORIZON_V) * PI` (≈ -81°); при наклоне вниз нижний луч
/// не должен выйти за неё. Верхний луч ограничен зенитом (+90°), что даёт
/// более щедрый предел, поэтому берём минимум и обрезаем комфортным MAX_PITCH.
fn pitch_limit(vfov: f32) -> f32 {
    let down_margin = (1.0 - HORIZON_V) * PI;
    (down_margin - vfov * 0.5).min(MAX_PITCH).max(0.0)
}

/// Ввод: палец (первый) или зажатая левая кнопка мыши. Считаем дельту по
/// позициям в логических (CSS) пикселях — одинаково для тача и мыши.
fn look_input(
    touches: Res<Touches>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    mut view: ResMut<ViewState>,
) {
    if !view.ready {
        return;
    }
    let Ok(window) = windows.single() else {
        return;
    };

    let (width, _height) = viewport_size(window);
    let aspect = aspect_of(window);
    let vfov = vertical_fov(aspect);
    let hfov = 2.0 * ((vfov * 0.5).tan() * aspect).atan();
    // Столько радиан «стоит» один CSS-пиксель перетаскивания:
    // панорама «прилипает» к пальцу при любом FOV.
    let radians_per_pixel = hfov / width;

    let mut delta = Vec2::ZERO;

    // --- Палец: ведёт только первое касание, остальные игнорируются.
    // Bevy уже переводит координаты касаний в логические (CSS) пиксели.
    if let Some(id) = view.active_touch {
        if let Some(touch) = touches.get_pressed(id) {
            let position = touch.position();
            if let Some(previous) = view.last_touch_pos {
                delta += position - previous;
            }
            view.last_touch_pos = Some(position);
        } else {
            view.active_touch = None;
            view.last_touch_pos = None;
        }
    }
    if view.active_touch.is_none() {
        if let Some(touch) = touches.iter_just_pressed().next() {
            view.active_touch = Some(touch.id());
            view.last_touch_pos = Some(touch.position());
        }
    }

    // --- Мышь: для отладки на десктопе.
    if view.active_touch.is_none() && mouse.pressed(MouseButton::Left) {
        if let Some(position) = window.cursor_position() {
            if let Some(previous) = view.last_mouse_pos {
                delta += position - previous;
            }
            view.last_mouse_pos = Some(position);
        }
    } else {
        view.last_mouse_pos = None;
    }

    if delta != Vec2::ZERO {
        let delta = delta.clamp(
            Vec2::splat(-MAX_DELTA_PER_FRAME),
            Vec2::splat(MAX_DELTA_PER_FRAME),
        );
        // Тянем вправо — смотрим левее; тянем вниз — смотрим выше.
        view.target_yaw += delta.x * radians_per_pixel;
        view.target_pitch += delta.y * radians_per_pixel;
    }

    let limit = pitch_limit(vfov);
    view.target_pitch = view.target_pitch.clamp(-limit, limit);
}

/// Экспоненциальное сглаживание взгляда (инерция) и удержание yaw в пределах,
/// где f32 ещё сохраняет точность. Полный оборот на 360° — просто свободное yaw.
fn smooth_view(time: Res<Time>, windows: Query<&Window>, mut view: ResMut<ViewState>) {
    let aspect = windows.single().map(aspect_of).unwrap_or(16.0 / 9.0);
    let limit = pitch_limit(vertical_fov(aspect));

    view.target_pitch = view.target_pitch.clamp(-limit, limit);
    view.pitch = view.pitch.clamp(-limit, limit);

    let k = 1.0 - (-LOOK_SMOOTH * time.delta_secs()).exp();
    view.yaw += (view.target_yaw - view.yaw) * k;
    view.pitch += (view.target_pitch - view.pitch) * k;

    if view.yaw.abs() > 100.0 * TAU {
        let shift = (view.yaw / TAU).trunc() * TAU;
        view.yaw -= shift;
        view.target_yaw -= shift;
    }
}

/// Раз в кадр обновляем униформу материала; когда панорама загружена —
/// сообщаем оболочке, что можно убирать экран загрузки.
fn update_panorama(
    windows: Query<&Window>,
    mut view: ResMut<ViewState>,
    material: Query<&MeshMaterial2d<PanoramaMaterial>>,
    mut materials: ResMut<Assets<PanoramaMaterial>>,
    asset_server: Res<AssetServer>,
    image: Res<PanoramaImage>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let aspect = aspect_of(window);
    let vfov = vertical_fov(aspect);

    #[cfg(target_arch = "wasm32")]
    {
        let (css_w, css_h) = viewport_size(window);
        wasm_api::publish(&view, css_w, css_h, window.scale_factor(), vfov);
    }

    if let Ok(material) = material.single() {
        if let Some(mut mat) = materials.get_mut(&material.0) {
            mat.params = PanoramaUniform {
                view: Vec4::new(view.yaw, view.pitch, (vfov * 0.5).tan(), aspect),
                mapping: Vec4::new(HORIZON_V, SEAM_BLEND, 0.0, 0.0),
            };
        }
    }

    match asset_server.get_load_state(&image.0) {
        Some(LoadState::Loaded) if !view.ready => {
            view.ready = true;
            notify_ready();
        }
        Some(LoadState::Failed(err)) => {
            error!("Не удалось загрузить панораму: {err}");
        }
        _ => {}
    }
}

fn notify_ready() {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = js_sys::eval("window.__boyarstvoReady && window.__boyarstvoReady()");
    }
}

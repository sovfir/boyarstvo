// Панорамный шейдер. Для каждого пикселя строим направление луча в системе
// камеры, поворачиваем его на yaw/pitch и сэмплим эквиректангулярную
// панораму (360° по горизонтали, 180° по вертикали).

struct Uniforms {
    // x = yaw (рад), y = pitch (рад), z = tan(vfov / 2), w = aspect
    view: vec4<f32>,
    // x = строка горизонта в текстуре (v), y..w = резерв
    mapping: vec4<f32>,
};

@group(2) @binding(0) var<uniform> u: Uniforms;
@group(2) @binding(1) var panorama_texture: texture_2d<f32>;
@group(2) @binding(2) var panorama_sampler: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vertex(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    // Позиция меша (квадрат 2×2 вокруг центра) уже в clip space.
    out.clip_position = vec4<f32>(input.position.xy, 0.0, 1.0);
    out.uv = input.uv;
    return out;
}

const PI: f32 = 3.141592653589793;

@fragment
fn fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    // UV меша: (0,0) — левый верх. Переводим в NDC с Y вверх.
    let ndc = vec2<f32>(input.uv.x * 2.0 - 1.0, 1.0 - input.uv.y * 2.0);

    let tan_half_v = u.view.z;
    let tan_half_h = tan_half_v * u.view.w;

    // Направление луча в системе камеры (вперёд — -Z).
    let ray_cam = normalize(vec3<f32>(ndc.x * tan_half_h, ndc.y * tan_half_v, -1.0));

    // Наклон (pitch): положительный — смотрим вверх.
    let cp = cos(u.view.y);
    let sp = sin(u.view.y);
    let ray_pitched = vec3<f32>(
        ray_cam.x,
        ray_cam.y * cp - ray_cam.z * sp,
        ray_cam.y * sp + ray_cam.z * cp,
    );

    // Поворот по горизонтали (yaw): положительный — взгляд левее.
    let cy = cos(u.view.x);
    let sy = sin(u.view.x);
    let ray = vec3<f32>(
        ray_pitched.x * cy + ray_pitched.z * sy,
        ray_pitched.y,
        -ray_pitched.x * sy + ray_pitched.z * cy,
    );

    // Эквиректангулярная проекция: азимут → U (сэмплер зацикливает по U),
    // высота → V (0 — верх изображения, зенит).
    let azimuth = atan2(ray.x, -ray.z);
    let elevation = asin(clamp(ray.y, -1.0, 1.0));

    let u_coord = azimuth / (2.0 * PI) + 0.5;
    let v_coord = clamp(u.mapping.x - elevation / PI, 0.0005, 0.9995);

    let base = textureSample(panorama_texture, panorama_sampler, vec2<f32>(u_coord, v_coord));

    // Сшивка краёв панорамы. У шва (U = 0 ≡ 1) исходник не идеально
    // непрерывен, поэтому в узкой полосе симметрично подмешиваем зеркальную
    // копию текстуры — жёсткая вертикальная линия исчезает.
    // Ширина полосы (доля ширины текстуры) — в mapping.y (0 — выключено).
    let band = u.mapping.y;
    let frac = u_coord - floor(u_coord);
    let seam_dist = min(frac, 1.0 - frac);
    let mirrored = textureSample(panorama_texture, panorama_sampler, vec2<f32>(-u_coord, v_coord));
    let own_weight = clamp(0.5 + 0.5 * seam_dist / max(band, 0.0001), 0.5, 1.0);
    let in_band = select(0.0, 1.0, seam_dist < band);
    let color = mix(mirrored, base, mix(1.0, own_weight, in_band));
    return vec4<f32>(color.rgb, 1.0);
}

//! 程序图标：后面一块蓝色屏幕，前面一块粉色屏幕，两块都是圆角矩形，表示"把扩展屏的画面镜像过来"。
//!
//! 这里用纯 Rust 栅格化，不依赖任何 Windows API：运行时的窗口/托盘图标和 exe 文件里的资源图标
//! 都来自同一份像素（build.rs 也直接引用这个文件），保证两处显示完全一致。

/// 参考图里图形整体的比例：蓝屏在左上，粉屏向右下错开。
const ART_W: f32 = 192.0;
const ART_H: f32 = 335.0;
const RADIUS: f32 = 42.0;

const BLUE: (f32, f32, f32) = (0.0, 181.0, 233.0);
const PINK: (f32, f32, f32) = (242.0, 67.0, 133.0);

/// 渲染成 32 位 BGRA、直通 alpha（非预乘）、自上而下的像素。
pub fn render(size: u32) -> Vec<u8> {
    // 图形高度占图标边长的 88%，四周留白，水平居中。
    let scale = size as f32 * 0.88 / ART_H;
    let origin_x = (size as f32 - ART_W * scale) / 2.0;
    let origin_y = (size as f32 - ART_H * scale) / 2.0;
    let radius = RADIUS * scale;

    let mut bgra = vec![0u8; (size * size * 4) as usize];
    // 每像素 4x4 超采样，圆角边缘才有抗锯齿。
    const SAMPLES: u32 = 4;
    let sample_count = (SAMPLES * SAMPLES) as f32;

    for y in 0..size {
        for x in 0..size {
            // 按"先蓝后粉"叠加，用预乘累加，最后再换回直通 alpha。
            let mut accumulated = [0.0f32; 3];
            let mut alpha = 0.0f32;
            for (color, left, top, width, height) in [
                (BLUE, 0.0, 0.0, 200.0, 300.0),
                (PINK, 50.0, 50.0, 200.0, 300.0),
            ] {
                let mut inside = 0u32;
                for sy in 0..SAMPLES {
                    for sx in 0..SAMPLES {
                        let px = x as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                        let py = y as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                        if inside_rounded_rect(
                            px,
                            py,
                            origin_x + left * scale,
                            origin_y + top * scale,
                            width * scale,
                            height * scale,
                            radius,
                        ) {
                            inside += 1;
                        }
                    }
                }
                if inside == 0 {
                    continue;
                }
                let cover = inside as f32 / sample_count;
                for (channel, value) in [color.0, color.1, color.2].into_iter().enumerate() {
                    let value = value / 255.0;
                    accumulated[channel] = value * cover + accumulated[channel] * (1.0 - cover);
                }
                alpha = cover + alpha * (1.0 - cover);
            }

            if alpha <= 0.0 {
                continue;
            }
            let index = ((y * size + x) * 4) as usize;
            // 存直通 alpha：图标不需要预乘颜色。
            bgra[index] = ((accumulated[2] / alpha) * 255.0).round() as u8;
            bgra[index + 1] = ((accumulated[1] / alpha) * 255.0).round() as u8;
            bgra[index + 2] = ((accumulated[0] / alpha) * 255.0).round() as u8;
            bgra[index + 3] = (alpha * 255.0).round() as u8;
        }
    }

    bgra
}

/// 点是否落在圆角矩形内：把点夹到内缩 radius 的矩形上，再看距离是否超过半径。
fn inside_rounded_rect(
    px: f32,
    py: f32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
) -> bool {
    if px < left || px >= left + width || py < top || py >= top + height {
        return false;
    }
    let cx = px.clamp(left + radius, left + width - radius);
    let cy = py.clamp(top + radius, top + height - radius);
    let (dx, dy) = (px - cx, py - cy);
    dx * dx + dy * dy <= radius * radius
}

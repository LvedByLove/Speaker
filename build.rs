//! 把代码绘制的图标写进 exe 的资源段，让资源管理器/任务栏显示程序自己的图标。
//!
//! 本机是 x86_64-pc-windows-gnu 工具链，没有 windres / rc.exe，所以这里直接生成一个只含
//! `.rsrc` 段的 COFF 目标文件交给链接器（gnu 的默认链接脚本里有 `*(.rsrc)`），
//! 里面的资源数据项用 IMAGE_REL_AMD64_ADDR32NB 重定位让链接器填成 RVA。

use std::fs;
use std::path::PathBuf;

#[path = "src/icon_art.rs"]
mod icon_art;

/// exe 里要放的图标尺寸（资源管理器会按显示需要挑）。
const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];
const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const GROUP_ID: u32 = 1;

fn main() {
    println!("cargo:rerun-if-changed=src/icon_art.rs");

    let images: Vec<Vec<u8>> = SIZES.iter().map(|&size| ico_image(size)).collect();
    let group = group_icon(&images);
    let mut section = ResourceSection::default();
    section.build(&images, &group);

    let object_path = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("icon_resource.o");
    fs::write(&object_path, section.to_coff()).expect("写入图标资源目标文件失败");
    println!("cargo:rustc-link-arg={}", object_path.display());
}

/// 一张 32 位图标位图：BITMAPINFOHEADER + 自下而上的 BGRA 像素 + 全零的 1 位遮罩。
fn ico_image(size: u32) -> Vec<u8> {
    let bgra = icon_art::render(size);
    let mask_stride = size.div_ceil(32) * 4;
    let mask_bytes = (mask_stride * size) as usize;
    let image_bytes = (size * size * 4) as usize;

    let mut image = Vec::with_capacity(40 + image_bytes + mask_bytes);
    push_u32(&mut image, 40); // biSize
    push_u32(&mut image, size); // biWidth
    push_u32(&mut image, size * 2); // biHeight：XOR 图 + AND 遮罩
    push_u16(&mut image, 1); // biPlanes
    push_u16(&mut image, 32); // biBitCount
    push_u32(&mut image, 0); // biCompression
    push_u32(&mut image, (image_bytes + mask_bytes) as u32); // biSizeImage
    for _ in 0..4 {
        push_u32(&mut image, 0); // 分辨率与调色板
    }

    // ICO 里的像素是自下而上的，按行倒着写。
    for y in (0..size as usize).rev() {
        let row = y * size as usize * 4;
        image.extend_from_slice(&bgra[row..row + size as usize * 4]);
    }
    // 32 位图标靠 alpha 通道透明，遮罩全零即可。
    image.extend(std::iter::repeat_n(0u8, mask_bytes));
    image
}

/// GRPICONDIR：把多张图标登记成一组，资源管理器从这里读尺寸表。
fn group_icon(images: &[Vec<u8>]) -> Vec<u8> {
    let mut group = Vec::new();
    push_u16(&mut group, 0); // 保留
    push_u16(&mut group, 1); // 1 = 图标
    push_u16(&mut group, images.len() as u16);
    for (index, image) in images.iter().enumerate() {
        let size = SIZES[index];
        group.push(if size >= 256 { 0 } else { size as u8 });
        group.push(if size >= 256 { 0 } else { size as u8 });
        group.push(0); // 调色板颜色数
        group.push(0); // 保留
        push_u16(&mut group, 1); // 平面数
        push_u16(&mut group, 32); // 位数
        push_u32(&mut group, image.len() as u32);
        push_u16(&mut group, index as u16 + 1); // 对应的 RT_ICON 编号
    }
    group
}

/// `.rsrc` 段的内容：资源目录树 + 数据项 + 数据本体。
#[derive(Default)]
struct ResourceSection {
    data: Vec<u8>,
    /// 需要按 RVA 填的字段位置（数据项的 OffsetToData）。
    relocations: Vec<u32>,
}

impl ResourceSection {
    fn build(&mut self, images: &[Vec<u8>], group: &[u8]) {
        let count = images.len();
        // 先把三段目录的位置算清楚，再按顺序写：根目录(16+2*8) → RT_ICON 目录 → RT_GROUP_ICON 目录 → 数据项 → 数据本体。
        let icon_dir = 32;
        let group_dir = icon_dir + 16 + count * 8;
        let data_entries = group_dir + 16 + 8;
        let first_blob = data_entries + (count + 1) * 16;

        // 根目录下按类型编号升序排列：RT_ICON(3) 在前，RT_GROUP_ICON(14) 在后。
        self.directory(2);
        self.entry(RT_ICON, icon_dir as u32, true);
        self.entry(RT_GROUP_ICON, group_dir as u32, true);

        // RT_ICON 子目录：每张图标一个编号。
        self.directory(count as u16);
        for index in 0..count {
            self.entry(index as u32 + 1, (data_entries + index * 16) as u32, false);
        }

        // RT_GROUP_ICON 子目录：只放一组。
        self.directory(1);
        self.entry(GROUP_ID, (data_entries + count * 16) as u32, false);

        // 数据本体按 4 字节对齐依次排开，数据项里记下各自的位置。
        let mut blobs = Vec::with_capacity(count + 1);
        let mut offset = first_blob;
        for image in images {
            blobs.push(offset);
            offset += image.len().div_ceil(4) * 4;
        }
        blobs.push(offset);

        for (index, image) in images.iter().enumerate() {
            self.data_entry(blobs[index] as u32, image.len() as u32);
        }
        self.data_entry(blobs[count] as u32, group.len() as u32);

        for (index, image) in images.iter().enumerate() {
            self.data.resize(blobs[index], 0);
            self.data.extend_from_slice(image);
        }
        self.data.resize(blobs[count], 0);
        self.data.extend_from_slice(group);
    }

    fn directory(&mut self, count: u16) {
        push_u32(&mut self.data, 0); // 特性
        push_u32(&mut self.data, 0); // 时间戳
        push_u16(&mut self.data, 4); // 主版本
        push_u16(&mut self.data, 0); // 次版本
        push_u16(&mut self.data, 0); // 按名字的条目数
        push_u16(&mut self.data, count); // 按编号的条目数
    }

    fn entry(&mut self, id: u32, offset: u32, subdirectory: bool) {
        push_u32(&mut self.data, id);
        let offset = if subdirectory { offset | 0x8000_0000 } else { offset };
        push_u32(&mut self.data, offset);
    }

    /// 数据项：OffsetToData 在链接时才会被填成真正的 RVA，所以登记一条重定位。
    fn data_entry(&mut self, offset: u32, size: u32) {
        self.relocations.push(self.data.len() as u32);
        push_u32(&mut self.data, offset);
        push_u32(&mut self.data, size);
        push_u32(&mut self.data, 0); // 代码页
        push_u32(&mut self.data, 0); // 保留
    }

    /// 只含一个 `.rsrc` 段的 COFF 目标文件。
    fn to_coff(&self) -> Vec<u8> {
        const HEADER: usize = 20 + 40;
        let mut section_data = self.data.clone();
        while !section_data.len().is_multiple_of(4) {
            section_data.push(0);
        }
        let symbol_table = HEADER + section_data.len() + self.relocations.len() * 10;

        let mut object = Vec::with_capacity(symbol_table + 18 + 4);
        // COFF 文件头
        push_u16(&mut object, 0x8664); // x86-64
        push_u16(&mut object, 1); // 段数
        push_u32(&mut object, 0); // 时间戳
        push_u32(&mut object, symbol_table as u32);
        push_u32(&mut object, 1); // 符号数
        push_u16(&mut object, 0); // 可选头长度
        push_u16(&mut object, 0); // 特性

        // `.rsrc` 段头
        object.extend_from_slice(b".rsrc\0\0\0");
        push_u32(&mut object, self.data.len() as u32); // 未初始化前的长度
        push_u32(&mut object, 0); // 虚拟地址：由链接器安排
        push_u32(&mut object, section_data.len() as u32);
        push_u32(&mut object, HEADER as u32); // 数据在文件里的位置
        push_u32(&mut object, (HEADER + section_data.len()) as u32); // 重定位表位置
        push_u32(&mut object, 0); // 行号表位置
        push_u16(&mut object, self.relocations.len() as u16);
        push_u16(&mut object, 0); // 行号数
        push_u32(&mut object, 0x4000_0040); // 已初始化数据 | 可读

        object.extend_from_slice(&section_data);
        // 重定位：IMAGE_REL_AMD64_ADDR32NB，目标都是同一个段符号。
        for offset in &self.relocations {
            push_u32(&mut object, *offset);
            push_u32(&mut object, 0); // 符号表下标
            push_u16(&mut object, 3); // ADDR32NB = 不带基址的 32 位 RVA
        }

        // 符号表：一个指向 `.rsrc` 段首的静态符号。
        object.extend_from_slice(b".rsrc\0\0\0");
        push_u32(&mut object, 0); // 值
        push_u16(&mut object, 1); // 所在段
        push_u16(&mut object, 0); // 类型
        object.push(3); // 静态符号
        object.push(0); // 辅助符号数
        push_u32(&mut object, 4); // 空字符串表
        object
    }
}

fn push_u16(buffer: &mut Vec<u8>, value: u16) {
    buffer.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(buffer: &mut Vec<u8>, value: u32) {
    buffer.extend_from_slice(&value.to_le_bytes());
}

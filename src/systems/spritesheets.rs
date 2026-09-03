use std::collections::HashMap;
use image::RgbaImage;
use wgpu::{FilterMode, MipmapFilterMode};
use crate::systems::renderer::renderer::RendererSystem;

pub struct Spritesheet {
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,

    pub width: u32,
    pub height: u32,

    pub sprite_width: u32,
    pub sprite_height: u32,

    pub columns: u32,
    pub rows: u32,
}

pub struct DrawSprite {
    pub spritesheet: String,
    pub frame: u32,

    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub struct SpritesheetsSystem {
    spritesheets: HashMap<String, Spritesheet>,
    sprites: Vec<DrawSprite>,
}

impl SpritesheetsSystem {
    pub fn new() -> SpritesheetsSystem {
        SpritesheetsSystem {
            spritesheets: HashMap::new(),
            sprites: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.spritesheets.clear();
        self.sprites.clear();
    }

    pub fn sprites(&mut self) -> Vec<DrawSprite> {
        std::mem::take(&mut self.sprites)
    }

    pub fn spritesheets(&self) -> &HashMap<String, Spritesheet> {
        &self.spritesheets
    }

    pub fn load_spritesheet(&mut self, renderer: &RendererSystem, name: String, image: RgbaImage, sprite_width: u32, sprite_height: u32, is_linear: bool) {
        if sprite_width == 0 || sprite_height == 0 { return; }

        let (width, height) = image.dimensions();
        let texture_size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };

        let texture = renderer.device().create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: texture_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        renderer.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &image,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            texture_size,
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let sample_mode = if is_linear { FilterMode::Linear } else { FilterMode::Nearest };
        let sampler = renderer.device().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Spritesheet Sampler"),
            mag_filter: sample_mode,
            min_filter: sample_mode,
            mipmap_filter: if is_linear { MipmapFilterMode::Linear } else { MipmapFilterMode::Nearest },
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,

            ..Default::default()
        });

        let columns = width / sprite_width;
        let rows = height / sprite_height;

        self.spritesheets.insert(name, Spritesheet {
            view,
            sampler,

            width,
            height,

            sprite_width,
            sprite_height,

            columns,
            rows
        });
    }

    pub fn unload_spritesheet(&mut self, name: String) {
        self.spritesheets.remove(&name);
    }

    pub fn draw_sprite_at(&mut self, spritesheet_name: String, frame: u32, x: f32, y: f32) {
        if let Some(spritesheet) = self.spritesheets.get(&spritesheet_name) {
            self.sprites.push(DrawSprite {
                spritesheet: spritesheet_name,
                frame, 
                x, y,
                width: spritesheet.sprite_width as f32, height: spritesheet.sprite_height as f32,
            });
        }
    }
}
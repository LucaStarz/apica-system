use std::collections::HashMap;
use glyphon::{Attrs, Buffer, Cache, Color, Family, FontSystem, Metrics, Resolution, Shaping, SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport};
use crate::systems::logger::LoggerSystem;
use crate::systems::renderer::renderer::RendererSystem;

pub struct DrawText {
    pub font: String,
    pub text: String,

    pub size: f32,

    pub x: f32,
    pub y: f32,
}

pub struct FontsSystem {
    fonts: HashMap<String, glyphon::fontdb::ID>,
    texts: Vec<DrawText>,

    font_system: FontSystem,
    swash_cache: SwashCache,
    atlas: TextAtlas,
    text_renderer: TextRenderer,
    viewport: Viewport,
    buffers: Vec<Buffer>,
}

impl FontsSystem {
    pub fn new(renderer: &RendererSystem) -> FontsSystem {
        let cache = Cache::new(renderer.device());
        let font_system = FontSystem::new();
        let swash_cache = SwashCache::new();

        let mut atlas = TextAtlas::new(
            renderer.device(),
            renderer.queue(),
            &cache,
            renderer.surface_format(),
        );

        let text_renderer = TextRenderer::new(
            &mut atlas,
            renderer.device(),
            wgpu::MultisampleState::default(),
            None,
        );

        let viewport = Viewport::new(
            renderer.device(),
            &cache,
        );

        FontsSystem {
            fonts: HashMap::new(),
            texts: Vec::new(),

            font_system,
            swash_cache,
            atlas,
            text_renderer,
            viewport,
            buffers: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.fonts.clear();
        self.texts.clear();
        self.buffers.clear();
    }

    pub fn load_font(&mut self, logger: &mut LoggerSystem, name: String, path: String) {
        let previous_ids: std::collections::HashSet<_> = self.font_system.db().faces()
            .map(|face| face.id).collect();

        if self.font_system.db_mut().load_font_file(path).is_err() {
            logger.system_logn_error(format!("Failed to load font: {}", name));
            return;
        }

        let id = self.font_system.db().faces()
            .find(|face| !previous_ids.contains(&face.id)).map(|face| face.id);

        if let Some(id) = id {
            self.fonts.insert(name, id);
        }
    }

    pub fn unload_font(&mut self, name: String) {
        self.fonts.remove(&name);
    }

    pub fn display_text_at(&mut self, font: String, text: String, size: f32, x: f32, y: f32) {
        if size == 0.0 || !self.fonts.contains_key(&font) { return; }

        self.texts.push(DrawText {
            font,
            text,
            size,
            x, y
        });
    }

    pub fn resize(&mut self, renderer: &RendererSystem, width: u32, height: u32) {
        if width == 0 || height == 0 { return; }
        self.viewport.update(
            renderer.queue(),
            Resolution { width, height }
        )
    }

    pub fn prepare(&mut self, renderer: &RendererSystem) -> bool {
        self.buffers.clear();
        let resolution = self.viewport.resolution();
        for text in &self.texts {
            let font_id = match self.fonts.get(&text.font) {
                Some(id) => *id,
                None => continue,
            };

            let font_size = text.size;
            let mut buffer = Buffer::new(
                &mut self.font_system,
                Metrics::new(font_size, font_size * 1.2),
            );

            let face = match self.font_system.db().face(font_id) {
                Some(face) => face,
                None => continue,
            };

            let family = match face.families.first() {
                Some((family, _)) => family.as_str(),
                None => continue,
            };

            let attrs = Attrs::new().family(Family::Name(family));

            buffer.set_size(
                Some(resolution.width as f32),
                Some(resolution.height as f32),
            );

            buffer.set_text(
                &text.text,
                &attrs,
                Shaping::Advanced,
                None,
            );

            buffer.shape_until_scroll(
                &mut self.font_system,
                true,
            );

            self.buffers.push(buffer);
        }

        let mut text_areas = Vec::with_capacity(self.buffers.len());
        for (index, text) in self.texts.iter().enumerate() {
            if index >= self.buffers.len() { break; }

            text_areas.push(TextArea {
                buffer: &self.buffers[index],

                left: text.x, top: text.y,
                scale: 1.0,

                bounds: TextBounds {
                    left: 0, top: 0,
                    right: resolution.width as i32, bottom: resolution.height as i32,
                },

                default_color: Color::rgb(255, 255, 255, ),
                custom_glyphs: &[],
            });
        }

        self.text_renderer.prepare(
            renderer.device(),
            renderer.queue(),
            &mut self.font_system,
            &mut self.atlas,
            &self.viewport,
            text_areas,
            &mut self.swash_cache,
        ).is_ok()
    }

    pub fn render(&mut self, render_pass: &mut wgpu::RenderPass<'_>) {
        self.text_renderer.render(
            &self.atlas,
            &self.viewport,
            render_pass
        ).unwrap_or(());
    }
}
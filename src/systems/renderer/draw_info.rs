use wgpu::{CommandEncoder, SurfaceTexture, TextureView};
use crate::systems::renderer::renderer::RendererSystem;

pub struct DrawInfo {
    pub output: SurfaceTexture,
    pub encoder: CommandEncoder,
    pub view: TextureView,
}

impl DrawInfo {
    pub fn new(renderer: &RendererSystem) -> Result<DrawInfo, ()> {
        let output = match renderer.surface().get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => texture,
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded | wgpu::CurrentSurfaceTexture::Validation
            => return Err(()),

            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                renderer.surface().configure(renderer.device(), renderer.config());
                return Err(());
            }
        };

        let view = output.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let encoder = renderer.device().create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Sprite Render Encoder"),
        });

        Ok(DrawInfo { output, encoder, view })
    }
}
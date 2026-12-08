//! The gameplay renderer (`game_renderer`) and the sprite instance it draws.
use bytemuck::{Pod, Zeroable};

pub mod game_renderer;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default, Debug)]
pub struct Instance {
    pub pos: [f32; 2],
    pub half_size: [f32; 2],
    pub rot_alpha: [f32; 2],
    pub _pad: [f32; 2],
    pub uv: [f32; 4],
    pub color: [f32; 4],
    pub params: [f32; 4],
}

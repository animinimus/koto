use std::sync::OnceLock;

use rune::{ElementShader, Live, ShaderSpec};

use super::SHADER_UNIFORM_SLOTS;

static CHLADNI_SHADER_SPEC: OnceLock<ShaderSpec> = OnceLock::new();

/// Live uniform slots driving the Chladni + 3D ripple Bayer GPU shader without view rebuilds.
#[derive(Clone)]
pub struct FieldShaderUniforms {
    pub slots: [Live<[f32; 4]>; SHADER_UNIFORM_SLOTS],
}

impl FieldShaderUniforms {
    pub fn new(initial: [[f32; 4]; SHADER_UNIFORM_SLOTS]) -> Self {
        Self {
            slots: std::array::from_fn(|i| Live::new(initial[i])),
        }
    }

    pub fn push(&self, values: &[[f32; 4]; SHADER_UNIFORM_SLOTS]) {
        for (slot, val) in self.slots.iter().zip(values.iter()) {
            slot.set(*val);
        }
    }

    pub fn element_shader(&self) -> ElementShader {
        let spec = CHLADNI_SHADER_SPEC.get_or_init(|| ShaderSpec::new(include_str!("shader.wgsl")));
        let mut shader = ElementShader::new(spec);
        for slot in &self.slots {
            shader = shader.live_vec4(slot);
        }
        shader
    }
}

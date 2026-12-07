//! Embedded multi-backend GPU compute shaders (Apple Metal MSL, Vulkan GLSL 450 + compiled SPIR-V,
//! NVIDIA CUDA C++, and WebGPU WGSL) with structural SPIR-V validation.

/// Apple Metal Shading Language (MSL) compute kernel compiled at runtime via `Metal.framework`
/// (`MTLDevice::newLibraryWithSource:options:error:`) — zero offline `xcrun metal` required.
pub const AGON_BATCH_MSL: &str = include_str!("../shaders/agon_batch.metal");

/// Vulkan Compute GLSL 450 source (`shaders/agon_batch.comp`).
pub const AGON_BATCH_GLSL: &str = include_str!("../shaders/agon_batch.comp");

/// Pre-compiled, `glslc -O`-validated SPIR-V 1.0 compute binary (`shaders/agon_batch.spv`)
/// ready for direct `vkCreateShaderModule` execution on Vulkan 1.0+ GPUs.
pub const AGON_BATCH_SPIRV_BYTES: &[u8] = include_bytes!("../shaders/agon_batch.spv");

/// NVIDIA CUDA C++ kernel (`shaders/agon_batch.cu`) compiled at runtime via `libnvrtc` -> PTX
/// or offline via `nvcc`.
pub const AGON_BATCH_CUDA: &str = include_str!("../shaders/agon_batch.cu");

/// WebGPU WGSL compute shader (`shaders/agon_batch.wgsl`).
pub const AGON_BATCH_WGSL: &str = include_str!("../shaders/agon_batch.wgsl");

/// SPIR-V magic number (`0x07230203` in little-endian).
pub const SPIRV_MAGIC: u32 = 0x0723_0203;

/// Parsed SPIR-V binary header summary for runtime & CI validation.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SpirvHeader {
    pub magic: u32,
    pub version_major: u8,
    pub version_minor: u8,
    pub generator: u32,
    pub bound: u32,
    pub word_count: usize,
}

/// Validate that `bytes` is a structurally well-formed little-endian SPIR-V module and parse its header.
pub fn validate_spirv(bytes: &[u8]) -> Result<SpirvHeader, &'static str> {
    if bytes.len() < 20 || !bytes.len().is_multiple_of(4) {
        return Err("SPIR-V binary length must be >= 20 bytes and a multiple of 4");
    }
    let word = |idx: usize| -> u32 {
        let off = idx * 4;
        u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    };
    let magic = word(0);
    if magic != SPIRV_MAGIC {
        return Err("SPIR-V binary missing magic number 0x07230203");
    }
    let version = word(1);
    let version_major = ((version >> 16) & 0xFF) as u8;
    let version_minor = ((version >> 8) & 0xFF) as u8;
    let generator = word(2);
    let bound = word(3);
    if bound == 0 {
        return Err("SPIR-V ID bound must be non-zero");
    }
    Ok(SpirvHeader {
        magic,
        version_major,
        version_minor,
        generator,
        bound,
        word_count: bytes.len() / 4,
    })
}

/// Convert the embedded SPIR-V byte slice into aligned `u32` words for `vkCreateShaderModule`.
pub fn spirv_words() -> Vec<u32> {
    AGON_BATCH_SPIRV_BYTES
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

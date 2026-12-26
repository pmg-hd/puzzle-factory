//! What the picture is drawn with.

use crate::raw;
use sdl3::gpu::Device;

/// The graphics device, as far as its driver tells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gpu {
    /// Name of the device, such as `NVIDIA GeForce RTX 3060`. May be empty.
    pub name: String,
    /// The processor does all the work: many times slower than any real one.
    pub is_software: bool,
}

/// Parts of the names of all renderers in software that Vulkan and Direct3D
/// come with: Mesa's, the one of Chrome and the Android emulator, and WARP.
const SOFTWARE: [&str; 6] = [
    "llvmpipe",
    "lavapipe",
    "softpipe",
    "swiftshader",
    "basic render driver",
    "software rasterizer",
];

impl Gpu {
    pub(crate) fn of(device: &Device) -> Self {
        let [name, driver] = raw::device_words(device);
        Self::from_words(name, &driver)
    }

    fn from_words(name: String, driver: &str) -> Self {
        let words = format!("{name} {driver}").to_lowercase();
        let is_warp = words
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w == "warp");
        Self {
            is_software: is_warp || SOFTWARE.iter().any(|s| words.contains(s)),
            name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_is_told_from_hardware() {
        let software = |name: &str, driver| Gpu::from_words(name.into(), driver).is_software;
        assert!(software("llvmpipe (LLVM 20.1.2, 256 bits)", "llvmpipe"));
        assert!(software(
            "SwiftShader Device (Subzero)",
            "SwiftShader driver"
        ));
        assert!(software("Microsoft Basic Render Driver", ""));
        assert!(software("Microsoft Direct3D12 (WARP)", ""));
        assert!(software("", "lavapipe"));
        for (name, driver) in [
            (
                "Adreno (TM) 740",
                "Qualcomm Technologies Inc. Adreno Vulkan Driver",
            ),
            ("Mali-G78", "Mali-G78"),
            (
                "Intel(R) UHD Graphics 620 (KBL GT2)",
                "Intel open-source Mesa driver",
            ),
            ("NVIDIA GeForce RTX 3060", "NVIDIA"),
            ("AMD Radeon RX 6600 (RADV NAVI23)", "radv"),
            ("Warpdrive 9000", ""),
            ("", ""),
        ] {
            assert!(!software(name, driver), "{name}");
        }
    }
}

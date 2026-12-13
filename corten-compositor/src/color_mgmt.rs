//! Output color capabilities and surface transform negotiation helpers (wire-level wp_color_management_v1 pending).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferFunction {
    Srgb,
    Gamma22,
    St2084Pq,
    Hlg,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPrimaries {
    SrgbBt709,
    DisplayP3,
    Bt2020,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceImageDescription {
    pub primaries: ColorPrimaries,
    pub transfer: TransferFunction,
    pub max_cll_nits: Option<u32>,
    pub max_fall_nits: Option<u32>,
}

impl Default for SurfaceImageDescription {
    fn default() -> Self {
        Self {
            primaries: ColorPrimaries::SrgbBt709,
            transfer: TransferFunction::Srgb,
            max_cll_nits: None,
            max_fall_nits: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputColorCapabilities {
    pub hdr_supported: bool,
    pub active_primaries: ColorPrimaries,
    pub active_transfer: TransferFunction,
    pub max_luminance_nits: u32,
}

impl Default for OutputColorCapabilities {
    fn default() -> Self {
        Self {
            hdr_supported: false,
            active_primaries: ColorPrimaries::SrgbBt709,
            active_transfer: TransferFunction::Srgb,
            max_luminance_nits: 400,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorTransformPlan {
    pub needs_gamut_conversion: bool,
    pub needs_tone_mapping: bool,
    pub target_nits: u32,
}

/// Computes whether a client surface requires gamut matrix conversion and/or HDR-to-SDR
/// tone mapping when presented on `output`.
pub fn negotiate_surface_color_transform(
    surface: &SurfaceImageDescription,
    output: &OutputColorCapabilities,
) -> ColorTransformPlan {
    let needs_gamut_conversion = surface.primaries != output.active_primaries;
    let surface_is_hdr = matches!(
        surface.transfer,
        TransferFunction::St2084Pq | TransferFunction::Hlg
    );
    let output_is_hdr = output.hdr_supported
        && matches!(
            output.active_transfer,
            TransferFunction::St2084Pq | TransferFunction::Hlg
        );
    let needs_tone_mapping = if surface_is_hdr && !output_is_hdr {
        true
    } else if surface_is_hdr && output_is_hdr {
        surface
            .max_cll_nits
            .is_some_and(|cll| cll > output.max_luminance_nits)
    } else {
        surface.transfer != output.active_transfer
    };

    ColorTransformPlan {
        needs_gamut_conversion,
        needs_tone_mapping,
        target_nits: if output_is_hdr {
            output.max_luminance_nits.max(200)
        } else {
            100
        },
    }
}

#[derive(Debug, Default)]
pub struct ColorManagementState {
    pub output: OutputColorCapabilities,
}

impl ColorManagementState {
    pub fn update_output_from_config(
        &mut self,
        hdr_enabled: bool,
        color_space: &str,
        max_luminance_nits: Option<u32>,
    ) {
        let primaries = match color_space.trim().to_ascii_lowercase().as_str() {
            "bt2020" | "rec2020" | "hdr10" => ColorPrimaries::Bt2020,
            "p3" | "display-p3" | "display_p3" => ColorPrimaries::DisplayP3,
            _ => ColorPrimaries::SrgbBt709,
        };
        let transfer = if hdr_enabled {
            TransferFunction::St2084Pq
        } else {
            TransferFunction::Srgb
        };
        self.output = OutputColorCapabilities {
            hdr_supported: hdr_enabled,
            active_primaries: primaries,
            active_transfer: transfer,
            max_luminance_nits: max_luminance_nits.unwrap_or(400),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hdr_pq_surface_on_sdr_output_requires_tonemap_and_gamut() {
        let hdr_surface = SurfaceImageDescription {
            primaries: ColorPrimaries::Bt2020,
            transfer: TransferFunction::St2084Pq,
            max_cll_nits: Some(1000),
            max_fall_nits: Some(400),
        };
        let sdr_output = OutputColorCapabilities::default();
        let plan = negotiate_surface_color_transform(&hdr_surface, &sdr_output);
        assert!(plan.needs_gamut_conversion);
        assert!(plan.needs_tone_mapping);
        assert_eq!(plan.target_nits, 100);
    }

    #[test]
    fn test_hdr_pq_surface_on_hdr_bt2020_output_passes_through() {
        let hdr_surface = SurfaceImageDescription {
            primaries: ColorPrimaries::Bt2020,
            transfer: TransferFunction::St2084Pq,
            max_cll_nits: Some(800),
            max_fall_nits: Some(300),
        };
        let hdr_output = OutputColorCapabilities {
            hdr_supported: true,
            active_primaries: ColorPrimaries::Bt2020,
            active_transfer: TransferFunction::St2084Pq,
            max_luminance_nits: 1000,
        };
        let plan = negotiate_surface_color_transform(&hdr_surface, &hdr_output);
        assert!(!plan.needs_gamut_conversion);
        assert!(!plan.needs_tone_mapping);
        assert_eq!(plan.target_nits, 1000);
    }

    #[test]
    fn test_srgb_surface_on_srgb_output_is_identity() {
        let plan = negotiate_surface_color_transform(
            &SurfaceImageDescription::default(),
            &OutputColorCapabilities::default(),
        );
        assert!(!plan.needs_gamut_conversion);
        assert!(!plan.needs_tone_mapping);
    }
}

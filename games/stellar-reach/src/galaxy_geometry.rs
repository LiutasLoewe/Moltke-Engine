const TAU: f64 = std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GalaxyBounds {
    min_x: i64,
    max_x: i64,
    min_y: i64,
    max_y: i64,
}

impl GalaxyBounds {
    pub(crate) fn from_extent(extent: f64) -> Self {
        let extent = extent.ceil().max(1.0) as i64;
        Self {
            min_x: -extent,
            max_x: extent,
            min_y: -extent,
            max_y: extent,
        }
    }

    pub const fn min_x(self) -> i64 {
        self.min_x
    }
    pub const fn max_x(self) -> i64 {
        self.max_x
    }
    pub const fn min_y(self) -> i64 {
        self.min_y
    }
    pub const fn max_y(self) -> i64 {
        self.max_y
    }

    pub const fn width(self) -> i64 {
        self.max_x - self.min_x
    }
    pub const fn height(self) -> i64 {
        self.max_y - self.min_y
    }
    pub const fn center_x(self) -> i64 {
        self.min_x + (self.max_x - self.min_x) / 2
    }
    pub const fn center_y(self) -> i64 {
        self.min_y + (self.max_y - self.min_y) / 2
    }
}

#[derive(Clone, Debug)]
pub(crate) struct GalaxyGeometry {
    components: Vec<GalaxyComponent>,
    bounds: GalaxyBounds,
    peak_density: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SpiralArmParameters {
    pub(crate) count: u32,
    pub(crate) phase: f64,
    pub(crate) pitch: f64,
    pub(crate) width: f64,
    pub(crate) start_radius: f64,
    pub(crate) end_radius: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RadialSpokeParameters {
    pub(crate) count: u32,
    pub(crate) phase: f64,
    pub(crate) width: f64,
    pub(crate) outer_radius: f64,
}

#[derive(Clone, Debug)]
pub(crate) enum GalaxyComponent {
    Disk {
        strength: f64,
        scale: f64,
        cutoff: f64,
    },
    Bulge {
        strength: f64,
        scale: f64,
    },
    SpiralArms {
        count: u32,
        strength: f64,
        phase: f64,
        pitch: f64,
        width: f64,
        start_radius: f64,
        end_radius: f64,
    },
    Bar {
        strength: f64,
        angle: f64,
        half_length: f64,
        half_width: f64,
    },
    Ring {
        strength: f64,
        mean_radius: f64,
        width: f64,
    },
    Spokes {
        count: u32,
        strength: f64,
        phase: f64,
        width: f64,
        radial_scale: f64,
        outer_radius: f64,
    },
    Halo {
        strength: f64,
        scale: f64,
    },
}

impl GalaxyComponent {
    fn strength(&self) -> f64 {
        match self {
            Self::Disk { strength, .. }
            | Self::Bulge { strength, .. }
            | Self::Bar { strength, .. }
            | Self::Ring { strength, .. }
            | Self::Halo { strength, .. }
            | Self::SpiralArms { strength, .. }
            | Self::Spokes { strength, .. } => *strength,
        }
    }

    fn outer_extent(&self) -> f64 {
        match self {
            Self::Disk { cutoff, .. } => *cutoff,
            Self::Bulge { scale, .. } => *scale * 3.0,
            Self::SpiralArms { end_radius, .. } => *end_radius,
            Self::Bar {
                half_length,
                half_width,
                ..
            } => (*half_length).hypot(*half_width),
            Self::Ring {
                mean_radius, width, ..
            } => *mean_radius + *width * 3.0,
            Self::Spokes { outer_radius, .. } => *outer_radius,
            Self::Halo { scale, .. } => *scale * 3.0,
        }
    }

    fn density_at(&self, x: f64, y: f64, radius: f64) -> f64 {
        match self {
            Self::Disk {
                strength,
                scale,
                cutoff,
            } => {
                if radius > *cutoff {
                    0.0
                } else {
                    strength * (-radius / scale).exp()
                }
            }
            Self::Bulge { strength, scale } => strength * (-0.5 * (radius / scale).powi(2)).exp(),
            Self::SpiralArms {
                count,
                strength,
                phase,
                pitch,
                width,
                start_radius,
                end_radius,
            } => {
                if *count == 0 || radius < *start_radius || radius > *end_radius {
                    return 0.0;
                }
                let theta = y.atan2(x);
                let reference_radius = (*end_radius * 0.22).max(1.0);
                let spiral_angle =
                    *phase + *pitch * ((radius + *end_radius * 0.055) / reference_radius).ln();
                let arm_spacing = TAU / f64::from(*count);
                let relative = (theta - spiral_angle).rem_euclid(arm_spacing);
                let distance = relative.min(arm_spacing - relative);
                let arm = (-0.5 * (distance / width).powi(2)).exp();
                let emergence =
                    smoothstep((radius - *start_radius) / (*end_radius * 0.18).max(1.0));
                let outer_fade =
                    1.0 - smoothstep((radius - *end_radius * 0.88) / (*end_radius * 0.12).max(1.0));
                strength * arm * (0.25 + 0.75 * emergence) * outer_fade
            }
            Self::Bar {
                strength,
                angle,
                half_length,
                half_width,
            } => {
                let (bar_x, bar_y) = rotate(x, y, -*angle);
                let along = (bar_x / half_length).powi(2);
                let across = (bar_y / half_width).powi(2);
                strength * (-0.5 * (along + across)).exp()
            }
            Self::Ring {
                strength,
                mean_radius,
                width,
            } => strength * (-0.5 * ((radius - mean_radius) / width).powi(2)).exp(),
            Self::Spokes {
                count,
                strength,
                phase,
                width,
                radial_scale,
                outer_radius,
            } => {
                if *count == 0 || radius > *outer_radius {
                    return 0.0;
                }
                let theta = y.atan2(x);
                let spacing = TAU / f64::from(*count);
                let relative = (theta - *phase).rem_euclid(spacing);
                let distance = relative.min(spacing - relative);
                let spoke = (-0.5 * (distance / width).powi(2)).exp();
                strength * spoke * (-radius / radial_scale).exp()
            }
            Self::Halo { strength, scale } => strength * (-radius / scale).exp(),
        }
    }

    fn ring_parameters(&self) -> Option<(f64, f64)> {
        match self {
            Self::Ring {
                mean_radius, width, ..
            } => Some((*mean_radius, *width)),
            _ => None,
        }
    }

    fn spiral_parameters(&self) -> Option<SpiralArmParameters> {
        match self {
            Self::SpiralArms {
                count,
                phase,
                pitch,
                width,
                start_radius,
                end_radius,
                ..
            } => Some(SpiralArmParameters {
                count: *count,
                phase: *phase,
                pitch: *pitch,
                width: *width,
                start_radius: *start_radius,
                end_radius: *end_radius,
            }),
            _ => None,
        }
    }

    fn spoke_parameters(&self) -> Option<RadialSpokeParameters> {
        match self {
            Self::Spokes {
                count,
                phase,
                width,
                outer_radius,
                ..
            } => Some(RadialSpokeParameters {
                count: *count,
                phase: *phase,
                width: *width,
                outer_radius: *outer_radius,
            }),
            _ => None,
        }
    }
}

impl GalaxyGeometry {
    pub(crate) fn new(components: Vec<GalaxyComponent>, reference_radius: f64) -> Self {
        let extent = components
            .iter()
            .map(GalaxyComponent::outer_extent)
            .fold(reference_radius, f64::max);
        let peak_density = components
            .iter()
            .map(GalaxyComponent::strength)
            .sum::<f64>()
            .max(1.0);
        Self {
            components,
            bounds: GalaxyBounds::from_extent(extent),
            peak_density,
        }
    }

    pub(crate) fn bounds(&self) -> GalaxyBounds {
        self.bounds
    }

    #[cfg(test)]
    pub(crate) fn has_ring(&self) -> bool {
        self.components
            .iter()
            .any(|component| component.ring_parameters().is_some())
    }

    pub(crate) fn ring_parameters(&self) -> Option<(f64, f64)> {
        self.components
            .iter()
            .find_map(GalaxyComponent::ring_parameters)
    }

    pub(crate) fn spiral_parameters(&self) -> Option<SpiralArmParameters> {
        self.components
            .iter()
            .find_map(GalaxyComponent::spiral_parameters)
    }

    pub(crate) fn spoke_parameters(&self) -> Option<RadialSpokeParameters> {
        self.components
            .iter()
            .find_map(GalaxyComponent::spoke_parameters)
    }

    pub(crate) fn density_at(&self, x: f64, y: f64) -> f64 {
        let radius = x.hypot(y);
        if radius > self.bounds.max_x as f64 {
            return 0.0;
        }
        let density = self
            .components
            .iter()
            .map(|component| component.density_at(x, y, radius))
            .sum::<f64>();
        (density / self.peak_density).clamp(0.0, 1.0)
    }
}

fn smoothstep(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn rotate(x: f64, y: f64, angle: f64) -> (f64, f64) {
    let (sin, cos) = angle.sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

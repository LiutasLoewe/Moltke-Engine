use crate::galaxy::GalaxyShape;
use crate::galaxy_geometry::{
    GalaxyBounds, GalaxyComponent, GalaxyGeometry, RadialSpokeParameters, SpiralArmParameters,
};

use moltke_core::DeterministicRng;

pub(crate) const REFERENCE_GALAXY_RADIUS: f64 = 1_000.0;
const TAU: f64 = std::f64::consts::TAU;

pub(crate) fn radius_for_system_count(system_count: usize) -> f64 {
    REFERENCE_GALAXY_RADIUS * (system_count as f64 / crate::DEFAULT_SYSTEM_COUNT as f64).sqrt()
}

#[derive(Clone, Debug)]
pub(crate) struct GalaxyDensityProfile {
    radius: f64,
    geometry: GalaxyGeometry,
    ring_sampling_percent: u64,
    spiral_sampling_percent: u64,
    spoke_sampling_percent: u64,
    inner_bridge_sampling_percent: u64,
}

impl GalaxyDensityProfile {
    pub(crate) fn new(rng: &mut DeterministicRng, shape: GalaxyShape, radius: f64) -> Self {
        let phase = random_angle(rng);
        let bar_angle = random_angle(rng);
        let arm_count = match shape {
            GalaxyShape::Spiral2 | GalaxyShape::BarredSpiral => 2,
            GalaxyShape::Spiral3 => 3,
            GalaxyShape::Spiral4 | GalaxyShape::Cartwheel => 4,
            GalaxyShape::Spiral6 => 6,
            GalaxyShape::Starburst => 8,
            GalaxyShape::Spoked => 6,
            GalaxyShape::Elliptical | GalaxyShape::Ring => 0,
        };
        let arm_width = match shape {
            GalaxyShape::Spiral2 => 0.145,
            GalaxyShape::Spiral3 => 0.125,
            GalaxyShape::Spiral4 => 0.112,
            GalaxyShape::Spiral6 => 0.095,
            GalaxyShape::BarredSpiral => 0.135,
            GalaxyShape::Starburst => 0.082,
            GalaxyShape::Cartwheel => 0.105,
            GalaxyShape::Spoked => 0.090,
            GalaxyShape::Elliptical | GalaxyShape::Ring => 0.12,
        };
        let arm_pitch = match shape {
            GalaxyShape::Starburst => 0.50 + random_unit(rng) * 0.20,
            GalaxyShape::Cartwheel => 0.70 + random_unit(rng) * 0.25,
            _ => 1.25 + random_unit(rng) * 0.55,
        };
        let ring_radius = radius * (0.75 + random_unit(rng) * 0.035);
        let ring_width = radius * (0.075 + random_unit(rng) * 0.015);
        let mut components = Vec::new();

        match shape {
            GalaxyShape::Elliptical => {
                components.push(GalaxyComponent::Disk {
                    strength: 0.78,
                    scale: radius * 0.90,
                    cutoff: radius,
                });
                components.push(GalaxyComponent::Bulge {
                    strength: 0.28,
                    scale: radius * 0.22,
                });
                components.push(GalaxyComponent::Halo {
                    strength: 0.025,
                    scale: radius * 0.30,
                });
            }
            GalaxyShape::Ring => {
                components.push(GalaxyComponent::Ring {
                    strength: 1.0,
                    mean_radius: ring_radius,
                    width: ring_width,
                });
                components.push(GalaxyComponent::Halo {
                    strength: 0.002,
                    scale: radius * 0.22,
                });
            }
            GalaxyShape::Spiral2
            | GalaxyShape::Spiral3
            | GalaxyShape::Spiral4
            | GalaxyShape::Spiral6 => {
                add_spiral_components(
                    &mut components,
                    radius,
                    arm_count,
                    phase,
                    arm_pitch,
                    arm_width,
                    0.045,
                    0.12,
                    0.27,
                    1.12,
                );
            }
            GalaxyShape::BarredSpiral => {
                add_spiral_components(
                    &mut components,
                    radius,
                    arm_count,
                    bar_angle,
                    1.05,
                    arm_width,
                    0.045,
                    0.10,
                    0.34,
                    1.05,
                );
                components.push(GalaxyComponent::Bar {
                    strength: 0.55,
                    angle: bar_angle,
                    half_length: radius * 0.34,
                    half_width: radius * 0.075,
                });
            }
            GalaxyShape::Starburst => {
                add_spiral_components(
                    &mut components,
                    radius,
                    arm_count,
                    phase,
                    arm_pitch,
                    arm_width,
                    0.035,
                    0.065,
                    0.52,
                    1.30,
                );
            }
            GalaxyShape::Cartwheel => {
                components.push(GalaxyComponent::Ring {
                    strength: 0.82,
                    mean_radius: ring_radius,
                    width: ring_width * 1.1,
                });
                components.push(GalaxyComponent::Spokes {
                    count: 4,
                    strength: 0.78,
                    phase,
                    width: 0.105,
                    radial_scale: radius * 0.72,
                    outer_radius: radius,
                });
                components.push(GalaxyComponent::Bulge {
                    strength: 0.12,
                    scale: radius * 0.17,
                });
                components.push(GalaxyComponent::Halo {
                    strength: 0.012,
                    scale: radius * 0.28,
                });
            }
            GalaxyShape::Spoked => {
                components.push(GalaxyComponent::Disk {
                    strength: 0.12,
                    scale: radius * 0.72,
                    cutoff: radius,
                });
                components.push(GalaxyComponent::Spokes {
                    count: 6,
                    strength: 1.0,
                    phase,
                    width: arm_width,
                    radial_scale: radius * 0.68,
                    outer_radius: radius,
                });
                components.push(GalaxyComponent::Bulge {
                    strength: 0.22,
                    scale: radius * 0.18,
                });
                components.push(GalaxyComponent::Halo {
                    strength: 0.012,
                    scale: radius * 0.30,
                });
            }
        }

        let geometry = GalaxyGeometry::new(components, radius);
        let (
            ring_sampling_percent,
            spiral_sampling_percent,
            spoke_sampling_percent,
            inner_bridge_sampling_percent,
        ) = match shape {
            GalaxyShape::Ring => (99, 0, 0, 0),
            GalaxyShape::Cartwheel => (70, 0, 28, 0),
            GalaxyShape::Spiral2
            | GalaxyShape::Spiral3
            | GalaxyShape::Spiral4
            | GalaxyShape::Spiral6
            | GalaxyShape::BarredSpiral
            | GalaxyShape::Starburst => (0, 78, 0, 22),
            GalaxyShape::Spoked => (0, 0, 98, 0),
            GalaxyShape::Elliptical => (0, 0, 0, 0),
        };

        Self {
            radius,
            geometry,
            ring_sampling_percent,
            spiral_sampling_percent,
            spoke_sampling_percent,
            inner_bridge_sampling_percent,
        }
    }

    pub(crate) fn bounds(&self) -> GalaxyBounds {
        self.geometry.bounds()
    }

    pub(crate) fn spiral_parameters(&self) -> Option<SpiralArmParameters> {
        self.geometry.spiral_parameters()
    }

    pub(crate) fn ring_parameters(&self) -> Option<(f64, f64)> {
        self.geometry.ring_parameters()
    }

    pub(crate) fn spoke_parameters(&self) -> Option<RadialSpokeParameters> {
        self.geometry.spoke_parameters()
    }

    /// Candidate proposals follow the geometric components; the density field
    /// then supplies the continuous weighting used by the rejection sampler.
    pub(crate) fn sample_candidate(&self, rng: &mut DeterministicRng) -> (f64, f64) {
        let proposal = random_range(rng, 100);
        if proposal < self.ring_sampling_percent
            && let Some((ring_radius, ring_width)) = self.geometry.ring_parameters()
        {
            return self.sample_ring_candidate(rng, ring_radius, ring_width);
        }

        let spiral_limit = self.ring_sampling_percent + self.spiral_sampling_percent;
        if proposal < spiral_limit
            && let Some(parameters) = self.geometry.spiral_parameters()
        {
            return self.sample_spiral_candidate(rng, parameters);
        }

        let spoke_limit = spiral_limit + self.spoke_sampling_percent;
        if proposal < spoke_limit
            && let Some(parameters) = self.geometry.spoke_parameters()
        {
            return self.sample_spoke_candidate(rng, parameters);
        }

        let bridge_limit = spoke_limit + self.inner_bridge_sampling_percent;
        if proposal < bridge_limit && self.geometry.spiral_parameters().is_some() {
            return self.sample_inner_bridge_candidate(rng);
        }

        sample_uniform_disk(rng, self.radius)
    }

    pub(crate) fn acceptance_probability(&self, x: f64, y: f64) -> f64 {
        let density = self.geometry.density_at(x, y).clamp(0.0, 1.0);
        let has_structured_components = self.ring_sampling_percent
            + self.spiral_sampling_percent
            + self.spoke_sampling_percent
            + self.inner_bridge_sampling_percent
            > 0;
        if has_structured_components {
            density.powf(1.15)
        } else {
            density.sqrt()
        }
    }

    fn sample_ring_candidate(
        &self,
        rng: &mut DeterministicRng,
        ring_radius: f64,
        ring_width: f64,
    ) -> (f64, f64) {
        let offset = (random_unit(rng) + random_unit(rng) - 1.0) * ring_width * 1.35;
        let radius = (ring_radius + offset).clamp(self.radius * 0.05, self.radius);
        let angle = random_angle(rng);
        (radius * angle.cos(), radius * angle.sin())
    }

    fn sample_spiral_candidate(
        &self,
        rng: &mut DeterministicRng,
        parameters: SpiralArmParameters,
    ) -> (f64, f64) {
        if parameters.count == 0 {
            return sample_uniform_disk(rng, self.radius);
        }

        let start_squared = parameters.start_radius.powi(2);
        let end_squared = parameters.end_radius.powi(2);
        let radius = (start_squared + random_unit(rng) * (end_squared - start_squared)).sqrt();
        let arm_index = random_range(rng, u64::from(parameters.count)) as f64;
        let arm_spacing = TAU / f64::from(parameters.count);
        let reference_radius = (parameters.end_radius * 0.22).max(1.0);
        let arm_angle = parameters.phase
            + parameters.pitch * ((radius + parameters.end_radius * 0.055) / reference_radius).ln()
            + arm_index * arm_spacing;
        let angular_offset = (random_unit(rng) * 2.0 - 1.0) * parameters.width * 1.35;
        let angle = arm_angle + angular_offset;
        (radius * angle.cos(), radius * angle.sin())
    }

    fn sample_inner_bridge_candidate(&self, rng: &mut DeterministicRng) -> (f64, f64) {
        // A sparse inner orbital band sits outside the central exclusion zone.
        // It gives the separate spiral-arm networks nearby stepping-stone systems
        // without filling the empty galactic core or the broad inter-arm regions.
        let offset = (random_unit(rng) + random_unit(rng) - 1.0) * self.radius * 0.018;
        let radius = (self.radius * 0.16 + offset).max(self.radius * 0.13);
        let angle = random_angle(rng);
        (radius * angle.cos(), radius * angle.sin())
    }

    fn sample_spoke_candidate(
        &self,
        rng: &mut DeterministicRng,
        parameters: RadialSpokeParameters,
    ) -> (f64, f64) {
        if parameters.count == 0 {
            return sample_uniform_disk(rng, self.radius);
        }

        let radius = parameters.outer_radius * random_unit(rng).sqrt();
        let spoke_index = random_range(rng, u64::from(parameters.count)) as f64;
        let spoke_spacing = TAU / f64::from(parameters.count);
        let spoke_angle = parameters.phase + spoke_index * spoke_spacing;
        let angular_offset = (random_unit(rng) * 2.0 - 1.0) * parameters.width * 1.35;
        let angle = spoke_angle + angular_offset;
        (radius * angle.cos(), radius * angle.sin())
    }

    #[cfg(test)]
    fn density_for_test(&self, x: f64, y: f64) -> f64 {
        self.geometry.density_at(x, y)
    }

    #[cfg(test)]
    fn spiral_arm_angle_for_test(&self, radius: f64) -> f64 {
        let parameters = self
            .geometry
            .spiral_parameters()
            .expect("spiral shape should have an arm component");
        parameters.phase
            + parameters.pitch
                * ((radius + parameters.end_radius * 0.055) / (parameters.end_radius * 0.22)).ln()
    }

    #[cfg(test)]
    fn ring_radius_for_test(&self) -> f64 {
        self.geometry
            .ring_parameters()
            .expect("ring shape should have a ring component")
            .0
    }
}

#[allow(clippy::too_many_arguments)]
fn add_spiral_components(
    components: &mut Vec<GalaxyComponent>,
    radius: f64,
    arm_count: u32,
    phase: f64,
    pitch: f64,
    arm_width: f64,
    disk_strength: f64,
    bulge_strength: f64,
    bulge_scale: f64,
    arm_strength: f64,
) {
    components.push(GalaxyComponent::Disk {
        strength: disk_strength,
        scale: radius * 0.56,
        cutoff: radius,
    });
    components.push(GalaxyComponent::Bulge {
        strength: bulge_strength,
        scale: radius * bulge_scale,
    });
    components.push(GalaxyComponent::SpiralArms {
        count: arm_count,
        strength: arm_strength,
        phase,
        pitch,
        width: arm_width,
        start_radius: radius * 0.10,
        end_radius: radius,
    });
    components.push(GalaxyComponent::Halo {
        strength: 0.004,
        scale: radius * 0.31,
    });
}

fn sample_uniform_disk(rng: &mut DeterministicRng, galaxy_radius: f64) -> (f64, f64) {
    let radius = galaxy_radius * random_unit(rng).sqrt();
    let angle = random_angle(rng);
    (radius * angle.cos(), radius * angle.sin())
}

fn random_range(rng: &mut DeterministicRng, upper_exclusive: u64) -> u64 {
    rng.range(upper_exclusive)
        .expect("galaxy density sampling only uses non-empty random ranges")
}

fn random_unit(rng: &mut DeterministicRng) -> f64 {
    random_range(rng, 1_000_001) as f64 / 1_000_000.0
}

fn random_angle(rng: &mut DeterministicRng) -> f64 {
    random_unit(rng) * TAU
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(seed: u64, shape: GalaxyShape) -> GalaxyDensityProfile {
        GalaxyDensityProfile::new(
            &mut DeterministicRng::seeded(seed),
            shape,
            REFERENCE_GALAXY_RADIUS,
        )
    }

    #[test]
    fn elliptical_profile_is_round_and_evenly_distributed() {
        let density = profile(42, GalaxyShape::Elliptical);
        for radius in [100.0, 350.0, 650.0, 900.0] {
            let east = density.density_for_test(radius, 0.0);
            let north = density.density_for_test(0.0, radius);
            let diagonal = density.density_for_test(
                radius * std::f64::consts::FRAC_1_SQRT_2,
                radius * std::f64::consts::FRAC_1_SQRT_2,
            );
            assert!((east - north).abs() < 1.0e-12);
            assert!((east - diagonal).abs() < 1.0e-12);
        }
    }

    #[test]
    fn spiral_arms_have_higher_density_than_inter_arm_regions() {
        let density = profile(1234, GalaxyShape::Spiral4);
        let radius = REFERENCE_GALAXY_RADIUS * 0.62;
        let arm_angle = density.spiral_arm_angle_for_test(radius);
        let spacing = TAU / 4.0;
        let arm_density =
            density.density_for_test(radius * arm_angle.cos(), radius * arm_angle.sin());
        let inter_arm_angle = arm_angle + spacing * 0.5;
        let inter_arm_density = density.density_for_test(
            radius * inter_arm_angle.cos(),
            radius * inter_arm_angle.sin(),
        );

        assert!(
            arm_density > inter_arm_density * 4.0,
            "arm density {arm_density} should exceed inter-arm density {inter_arm_density}"
        );
    }

    #[test]
    fn spiral_candidates_are_concentrated_along_the_defined_arms() {
        let density = profile(24680, GalaxyShape::Spiral4);
        let parameters = density
            .geometry
            .spiral_parameters()
            .expect("spiral shape should expose its arm parameters");
        let spacing = TAU / f64::from(parameters.count);
        let mut rng = DeterministicRng::seeded(24680);
        let mut accepted = 0_usize;
        let mut near_arm = 0_usize;

        for _ in 0..5_000 {
            let (x, y) = density.sample_candidate(&mut rng);
            if random_unit(&mut rng) > density.acceptance_probability(x, y) {
                continue;
            }
            accepted += 1;

            let radius = x.hypot(y);
            if radius < parameters.start_radius || radius > parameters.end_radius {
                continue;
            }
            let theta = y.atan2(x);
            let arm_angle = density.spiral_arm_angle_for_test(radius);
            let relative = (theta - arm_angle).rem_euclid(spacing);
            let distance = relative.min(spacing - relative);
            if distance <= parameters.width * 1.8 {
                near_arm += 1;
            }
        }

        assert!(accepted > 1_000, "enough spiral systems should be accepted");
        assert!(
            near_arm as f64 / accepted as f64 > 0.92,
            "only {near_arm} of {accepted} accepted systems follow the spiral arms"
        );
    }

    #[test]
    fn ring_candidates_stay_close_to_the_ring() {
        let density = profile(13579, GalaxyShape::Ring);
        let ring_radius = density.ring_radius_for_test();
        let (_, ring_width) = density.geometry.ring_parameters().unwrap();
        let mut rng = DeterministicRng::seeded(13579);
        let mut accepted = 0_usize;
        let mut near_ring = 0_usize;

        for _ in 0..5_000 {
            let (x, y) = density.sample_candidate(&mut rng);
            if random_unit(&mut rng) > density.acceptance_probability(x, y) {
                continue;
            }
            accepted += 1;
            if (x.hypot(y) - ring_radius).abs() <= ring_width * 2.5 {
                near_ring += 1;
            }
        }

        assert!(accepted > 1_000, "enough ring systems should be accepted");
        assert!(
            near_ring as f64 / accepted as f64 > 0.95,
            "only {near_ring} of {accepted} accepted systems belong to the ring band"
        );
    }

    #[test]
    fn ring_profile_has_a_strong_annulus_and_sparse_inner_disk() {
        let density = profile(5678, GalaxyShape::Ring);
        let ring_radius = density.ring_radius_for_test();
        let ring = density.density_for_test(ring_radius, 0.0);
        let inner = density.density_for_test(ring_radius * 0.55, 0.0);
        let outer = density.density_for_test(ring_radius + REFERENCE_GALAXY_RADIUS * 0.24, 0.0);

        assert!(
            ring > inner * 8.0,
            "ring density {ring} should exceed inner density {inner}"
        );
        assert!(
            ring > outer * 5.0,
            "ring density {ring} should exceed outer density {outer}"
        );
    }

    #[test]
    fn geometry_bounds_cover_the_outermost_component() {
        for shape in GalaxyShape::ALL {
            let density = profile(99, shape);
            let bounds = density.bounds();
            assert!(bounds.width() >= (REFERENCE_GALAXY_RADIUS * 2.0) as i64);
            assert_eq!(bounds.width(), bounds.height());
            assert!(bounds.min_x() <= 0 && bounds.max_x() >= 0);
        }
    }

    #[test]
    fn shape_profiles_are_composed_from_distinct_components() {
        let ring = profile(321, GalaxyShape::Ring);
        let spiral = profile(321, GalaxyShape::Spiral4);
        assert!(ring.geometry.has_ring());
        assert!(!spiral.geometry.has_ring());
        assert!(spiral.geometry.spiral_parameters().is_some());
    }
}

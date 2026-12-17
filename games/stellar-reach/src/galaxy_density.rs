//! Density-weighted galaxy placement inspired by published procedural galaxy models.
//!
//! The generator deliberately keeps a finite, requested system count. It uses
//! density profiles to accept/reject candidate locations, then applies the
//! game's minimum-spacing rule before a system is added to the map.

use moltke_core::DeterministicRng;

use crate::galaxy::GalaxyShape;

pub(crate) const REFERENCE_GALAXY_RADIUS: f64 = 1_000.0;
const TAU: f64 = std::f64::consts::TAU;

pub(crate) fn radius_for_system_count(system_count: usize) -> f64 {
    REFERENCE_GALAXY_RADIUS
        * (system_count as f64 / crate::DEFAULT_SYSTEM_COUNT as f64).sqrt()
}

#[derive(Clone, Debug)]
pub(crate) struct GalaxyDensityProfile {
    shape: GalaxyShape,
    radius: f64,
    bar_angle: f64,
    arm_phase: f64,
    arm_count: u32,
    arm_pitch: f64,
    arm_width: f64,
    disk_scale: f64,
    core_scale: f64,
    ring_radius: f64,
    ring_width: f64,
}

impl GalaxyDensityProfile {
    pub(crate) fn new(rng: &mut DeterministicRng, shape: GalaxyShape, radius: f64) -> Self {
        let bar_angle = random_angle(rng);
        let arm_phase = if shape == GalaxyShape::BarredSpiral {
            bar_angle
        } else {
            random_angle(rng)
        };
        let arm_pitch = match shape {
            GalaxyShape::Starburst => 0.48 + random_unit(rng) * 0.24,
            GalaxyShape::Cartwheel => 0.72 + random_unit(rng) * 0.30,
            _ => 1.35 + random_unit(rng) * 0.55,
        };
        let arm_width = match shape {
            GalaxyShape::Spiral2 => 0.145,
            GalaxyShape::Spiral3 => 0.125,
            GalaxyShape::Spiral4 => 0.112,
            GalaxyShape::Spiral6 => 0.095,
            GalaxyShape::BarredSpiral => 0.125,
            GalaxyShape::Starburst => 0.085,
            GalaxyShape::Cartwheel => 0.115,
            GalaxyShape::Spoked => 0.090,
            GalaxyShape::Elliptical | GalaxyShape::Ring => 0.12,
        };
        let arm_count = match shape {
            GalaxyShape::Spiral2 | GalaxyShape::BarredSpiral => 2,
            GalaxyShape::Spiral3 | GalaxyShape::Cartwheel => 3,
            GalaxyShape::Spiral4 => 4,
            GalaxyShape::Spiral6 => 6,
            GalaxyShape::Starburst => 8,
            GalaxyShape::Spoked => 6,
            GalaxyShape::Elliptical | GalaxyShape::Ring => 0,
        };
        let disk_scale = radius * (0.41 + random_unit(rng) * 0.07);
        let core_scale = radius * (0.14 + random_unit(rng) * 0.045);
        // A narrower, stronger annulus gives Ring galaxies a clearly open centre
        // and a continuous outer band. The small variation remains seed-deterministic.
        let ring_radius = 0.75 + random_unit(rng) * 0.03;
        let ring_width = 0.085 + random_unit(rng) * 0.015;

        Self {
            shape,
            radius,
            bar_angle,
            arm_phase,
            arm_count,
            arm_pitch,
            arm_width,
            disk_scale,
            core_scale,
            ring_radius,
            ring_width,
        }
    }

    /// Returns a candidate location from a proposal distribution suited to the shape.
    /// The density function below still decides whether that candidate is accepted.
    pub(crate) fn sample_candidate(&self, rng: &mut DeterministicRng) -> (f64, f64) {
        match self.shape {
            GalaxyShape::Elliptical => sample_uniform_disk(rng, self.radius),
            GalaxyShape::Ring => {
                if random_range(rng, 100) < 94 {
                    self.sample_ring_candidate(rng)
                } else {
                    sample_uniform_disk(rng, self.radius)
                }
            }
            GalaxyShape::Cartwheel => {
                if random_range(rng, 100) < 58 {
                    self.sample_ring_candidate(rng)
                } else {
                    sample_uniform_disk(rng, self.radius)
                }
            }
            _ => sample_uniform_disk(rng, self.radius),
        }
    }

    pub(crate) fn acceptance_probability(&self, x: f64, y: f64) -> f64 {
        // The square root is a deliberate softening of the physical-inspired
        // density curve. It keeps faint outer regions populated in game-sized
        // galaxies instead of allowing the core to consume almost every system.
        self.density(x, y).clamp(0.005, 1.0).sqrt()
    }

    fn sample_ring_candidate(&self, rng: &mut DeterministicRng) -> (f64, f64) {
        // The sum of two uniform samples gives a triangular radial profile
        // around the ring instead of a hard-edged circular band.
        let offset =
            (random_unit(rng) + random_unit(rng) - 1.0) * self.ring_width * self.radius * 1.35;
        let radius =
            (self.ring_radius * self.radius + offset).clamp(self.radius * 0.05, self.radius);
        let angle = random_angle(rng);
        (radius * angle.cos(), radius * angle.sin())
    }

    fn density(&self, x: f64, y: f64) -> f64 {
        let radius = x.hypot(y);
        if radius > self.radius * 1.05 {
            return 0.0;
        }

        match self.shape {
            GalaxyShape::Elliptical => self.elliptical_density(x, y),
            GalaxyShape::Ring => self.ring_density(radius),
            GalaxyShape::Spiral2
            | GalaxyShape::Spiral3
            | GalaxyShape::Spiral4
            | GalaxyShape::Spiral6
            | GalaxyShape::BarredSpiral => self.spiral_density(x, y, radius, false),
            GalaxyShape::Starburst => self.spiral_density(x, y, radius, true),
            GalaxyShape::Cartwheel => self.cartwheel_density(x, y, radius),
            GalaxyShape::Spoked => self.spoked_density(x, y, radius),
        }
    }

    fn elliptical_density(&self, x: f64, y: f64) -> f64 {
        // Stellaris-style Elliptical is a round, evenly filled disk, not a flattened oval.
        // A mild radial bulge adds depth without pulling the outline into an ellipse.
        let normalized_radius = (x.hypot(y) / self.radius).clamp(0.0, 1.0);
        let disk = (-0.75 * normalized_radius).exp();
        let central_bulge = (-2.2 * (normalized_radius / 0.28).powi(2)).exp();
        (0.76 + 0.15 * disk + 0.09 * central_bulge).clamp(0.0, 1.0)
    }

    fn spiral_density(&self, x: f64, y: f64, radius: f64, starburst: bool) -> f64 {
        let theta = y.atan2(x);
        let core = (-2.0 * (radius / self.core_scale).powi(2)).exp();
        let disk = (-radius / self.disk_scale).exp();
        let emergence = smoothstep(
            (radius / self.radius - if starburst { 0.06 } else { 0.13 })
                / if starburst { 0.22 } else { 0.24 },
        );

        let arm_profile = self.arm_profile(theta, radius);
        let inter_arm_density = if starburst { 0.055 } else { 0.10 };
        let arm_boost = if starburst { 2.8 } else { 3.4 };
        let arm_modulation =
            (1.0 - emergence) + emergence * (inter_arm_density + arm_boost * arm_profile);
        let disk_component = 0.66 * disk * arm_modulation;
        let bulge_component = (if starburst { 0.78 } else { 0.55 }) * core;

        let bar_component = if self.shape == GalaxyShape::BarredSpiral {
            self.bar_density(x, y)
        } else {
            0.0
        };

        // A faint halo prevents a mathematically empty outer edge but remains
        // sparse compared with the disk and arm components.
        let halo = 0.012 * (-radius / (self.radius * 1.25)).exp();
        ((disk_component + bulge_component + bar_component + halo) / 1.85).clamp(0.0, 1.0)
    }

    fn arm_profile(&self, theta: f64, radius: f64) -> f64 {
        if self.arm_count == 0 {
            return 0.0;
        }

        let reference_radius = self.radius * 0.22;
        let spiral_angle = self.arm_phase
            + self.arm_pitch * ((radius + self.radius * 0.055) / reference_radius).ln();
        let arm_spacing = TAU / f64::from(self.arm_count);
        let relative = (theta - spiral_angle).rem_euclid(arm_spacing);
        let distance_to_arm = relative.min(arm_spacing - relative);
        (-0.5 * (distance_to_arm / self.arm_width).powi(2)).exp()
    }

    fn bar_density(&self, x: f64, y: f64) -> f64 {
        let (bar_x, bar_y) = rotate(x, y, -self.bar_angle);
        let along = (bar_x / (self.radius * 0.35)).powi(2);
        let across = (bar_y / (self.radius * 0.075)).powi(2);
        0.68 * (-0.5 * (along + across)).exp()
    }

    fn ring_density(&self, radius: f64) -> f64 {
        let normalized_radius = radius / self.radius;
        let ring = (-0.5
            * ((normalized_radius - self.ring_radius) / self.ring_width.max(0.01)).powi(2))
        .exp();
        // Keep the inner disk sparse so the annulus reads as a distinct ring.
        let inner_haze = 0.0015 * (-2.0 * (normalized_radius / 0.42).powi(2)).exp();
        let outer_halo = 0.003 * (-normalized_radius / 1.1).exp();
        (0.99 * ring + inner_haze + outer_halo).clamp(0.0, 1.0)
    }

    fn cartwheel_density(&self, x: f64, y: f64, radius: f64) -> f64 {
        let ring = (-0.5
            * ((radius / self.radius - self.ring_radius) / (self.ring_width * 1.25).max(0.01))
                .powi(2))
        .exp();
        let spokes = angular_spokes(y.atan2(x), 4, 0.105, self.arm_phase);
        let disk = (-radius / (self.radius * 0.72)).exp();
        let core = (-2.0 * (radius / (self.radius * 0.17)).powi(2)).exp();
        (0.66 * ring + 0.34 * disk * spokes + 0.10 * core).clamp(0.0, 1.0)
    }

    fn spoked_density(&self, x: f64, y: f64, radius: f64) -> f64 {
        let spokes = angular_spokes(y.atan2(x), 6, self.arm_width, self.arm_phase);
        let disk = (-radius / (self.radius * 0.62)).exp();
        let core = (-2.0 * (radius / (self.radius * 0.18)).powi(2)).exp();
        (disk * (0.11 + 1.55 * spokes) + 0.25 * core).clamp(0.0, 1.0)
    }

    #[cfg(test)]
    fn density_for_test(&self, x: f64, y: f64) -> f64 {
        self.density(x, y)
    }

    #[cfg(test)]
    fn spiral_arm_angle_for_test(&self, radius: f64) -> f64 {
        self.arm_phase
            + self.arm_pitch * ((radius + self.radius * 0.055) / (self.radius * 0.22)).ln()
    }
}

fn angular_spokes(theta: f64, count: u32, width: f64, phase: f64) -> f64 {
    let spacing = TAU / f64::from(count);
    let relative = (theta - phase).rem_euclid(spacing);
    let distance = relative.min(spacing - relative);
    (-0.5 * (distance / width).powi(2)).exp()
}

fn smoothstep(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn rotate(x: f64, y: f64, angle: f64) -> (f64, f64) {
    let (sin, cos) = angle.sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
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
    fn ring_profile_has_a_strong_annulus_and_sparse_inner_disk() {
        let density = profile(5678, GalaxyShape::Ring);
        let ring_radius = density.ring_radius * REFERENCE_GALAXY_RADIUS;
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
}

//! Density-weighted galaxy placement inspired by published procedural galaxy models.
//!
//! The generator deliberately keeps a finite, requested system count. It uses
//! density profiles to accept/reject candidate locations, then applies the
//! game's minimum-spacing rule before a system is added to the map.

use moltke_core::DeterministicRng;

use crate::galaxy::GalaxyShape;

const GALAXY_RADIUS: f64 = 1_000.0;
const TAU: f64 = std::f64::consts::TAU;

#[derive(Clone, Copy, Debug)]
struct DensityBlob {
    x: f64,
    y: f64,
    scale: f64,
    weight: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct GalaxyDensityProfile {
    shape: GalaxyShape,
    axis_ratio: f64,
    orientation: f64,
    bar_angle: f64,
    arm_phase: f64,
    arm_count: u32,
    arm_pitch: f64,
    arm_width: f64,
    disk_scale: f64,
    core_scale: f64,
    ring_radius: f64,
    ring_width: f64,
    blobs: Vec<DensityBlob>,
}

impl GalaxyDensityProfile {
    pub(crate) fn new(rng: &mut DeterministicRng, shape: GalaxyShape) -> Self {
        let axis_ratio = 0.62 + random_unit(rng) * 0.10;
        let orientation = random_angle(rng);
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
        let disk_scale = GALAXY_RADIUS * (0.41 + random_unit(rng) * 0.07);
        let core_scale = GALAXY_RADIUS * (0.14 + random_unit(rng) * 0.045);
        let ring_radius = 0.72 + random_unit(rng) * 0.07;
        let ring_width = 0.115 + random_unit(rng) * 0.035;

        // Elliptical galaxies receive a handful of low-amplitude density
        // components, which subtly break perfect symmetry without creating arms.
        let mut blobs = Vec::new();
        if shape == GalaxyShape::Elliptical {
            let blob_count = 2 + random_range(rng, 4) as usize;
            for _ in 0..blob_count {
                let angle = random_angle(rng);
                let radius = GALAXY_RADIUS * (0.12 + random_unit(rng) * 0.35);
                blobs.push(DensityBlob {
                    x: radius * angle.cos(),
                    y: radius * angle.sin() * axis_ratio,
                    scale: GALAXY_RADIUS * (0.10 + random_unit(rng) * 0.08),
                    weight: 0.045 + random_unit(rng) * 0.055,
                });
            }
        }

        Self {
            shape,
            axis_ratio,
            orientation,
            bar_angle,
            arm_phase,
            arm_count,
            arm_pitch,
            arm_width,
            disk_scale,
            core_scale,
            ring_radius,
            ring_width,
            blobs,
        }
    }

    /// Returns a candidate location from a proposal distribution suited to the shape.
    /// The density function below still decides whether that candidate is accepted.
    pub(crate) fn sample_candidate(&self, rng: &mut DeterministicRng) -> (f64, f64) {
        match self.shape {
            GalaxyShape::Elliptical => {
                let radius = GALAXY_RADIUS * random_unit(rng).sqrt();
                let angle = random_angle(rng);
                let local_x = radius * angle.cos();
                let local_y = radius * angle.sin() * self.axis_ratio;
                rotate(local_x, local_y, self.orientation)
            }
            GalaxyShape::Ring => {
                if random_range(rng, 100) < 68 {
                    self.sample_ring_candidate(rng)
                } else {
                    sample_uniform_disk(rng)
                }
            }
            GalaxyShape::Cartwheel => {
                if random_range(rng, 100) < 58 {
                    self.sample_ring_candidate(rng)
                } else {
                    sample_uniform_disk(rng)
                }
            }
            _ => sample_uniform_disk(rng),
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
        let offset = (random_unit(rng) + random_unit(rng) - 1.0)
            * self.ring_width
            * GALAXY_RADIUS
            * 1.7;
        let radius = (self.ring_radius * GALAXY_RADIUS + offset).clamp(
            GALAXY_RADIUS * 0.05,
            GALAXY_RADIUS,
        );
        let angle = random_angle(rng);
        (radius * angle.cos(), radius * angle.sin())
    }

    fn density(&self, x: f64, y: f64) -> f64 {
        let radius = x.hypot(y);
        if radius > GALAXY_RADIUS * 1.05 {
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
        let (local_x, local_y) = rotate(x, y, -self.orientation);
        let elliptical_radius = local_x.hypot(local_y / self.axis_ratio);
        let effective_radius = GALAXY_RADIUS * 0.28;
        let normalized_radius = (elliptical_radius / effective_radius).max(0.01);

        // de Vaucouleurs/Sersic n=4 radial profile. The central value is
        // capped at one; the extended wings create a visible stellar halo.
        let sersic = (-7.669 * (normalized_radius.powf(0.25) - 1.0))
            .exp()
            .min(1.0);

        let blob_density = self
            .blobs
            .iter()
            .map(|blob| {
                let dx = local_x - blob.x;
                let dy = (local_y - blob.y) / self.axis_ratio;
                let distance_squared = dx * dx + dy * dy;
                blob.weight * (-0.5 * distance_squared / blob.scale.powi(2)).exp()
            })
            .sum::<f64>();

        let halo = 0.018 * (-elliptical_radius / (GALAXY_RADIUS * 0.95)).exp();
        (0.92 * sersic + blob_density + halo).clamp(0.0, 1.0)
    }

    fn spiral_density(&self, x: f64, y: f64, radius: f64, starburst: bool) -> f64 {
        let theta = y.atan2(x);
        let core = (-2.0 * (radius / self.core_scale).powi(2)).exp();
        let disk = (-radius / self.disk_scale).exp();
        let emergence = smoothstep(
            (radius / GALAXY_RADIUS - if starburst { 0.06 } else { 0.13 })
                / if starburst { 0.22 } else { 0.24 },
        );

        let arm_profile = self.arm_profile(theta, radius);
        let inter_arm_density = if starburst { 0.055 } else { 0.10 };
        let arm_boost = if starburst { 2.8 } else { 3.4 };
        let arm_modulation = (1.0 - emergence) + emergence * (inter_arm_density + arm_boost * arm_profile);
        let disk_component = 0.66 * disk * arm_modulation;
        let bulge_component = (if starburst { 0.78 } else { 0.55 }) * core;

        let bar_component = if self.shape == GalaxyShape::BarredSpiral {
            self.bar_density(x, y)
        } else {
            0.0
        };

        // A faint halo prevents a mathematically empty outer edge but remains
        // sparse compared with the disk and arm components.
        let halo = 0.012 * (-radius / (GALAXY_RADIUS * 1.25)).exp();
        ((disk_component + bulge_component + bar_component + halo) / 1.85).clamp(0.0, 1.0)
    }

    fn arm_profile(&self, theta: f64, radius: f64) -> f64 {
        if self.arm_count == 0 {
            return 0.0;
        }

        let reference_radius = GALAXY_RADIUS * 0.22;
        let spiral_angle = self.arm_phase
            + self.arm_pitch * ((radius + GALAXY_RADIUS * 0.055) / reference_radius).ln();
        let arm_spacing = TAU / f64::from(self.arm_count);
        let relative = (theta - spiral_angle).rem_euclid(arm_spacing);
        let distance_to_arm = relative.min(arm_spacing - relative);
        (-0.5 * (distance_to_arm / self.arm_width).powi(2)).exp()
    }

    fn bar_density(&self, x: f64, y: f64) -> f64 {
        let (bar_x, bar_y) = rotate(x, y, -self.bar_angle);
        let along = (bar_x / (GALAXY_RADIUS * 0.35)).powi(2);
        let across = (bar_y / (GALAXY_RADIUS * 0.075)).powi(2);
        0.68 * (-0.5 * (along + across)).exp()
    }

    fn ring_density(&self, radius: f64) -> f64 {
        let ring = (-0.5 * ((radius / GALAXY_RADIUS - self.ring_radius)
            / self.ring_width.max(0.01))
        .powi(2))
        .exp();
        let central_hole = 0.045 * (-2.0 * (radius / (GALAXY_RADIUS * 0.18)).powi(2)).exp();
        let halo = 0.025 * (-radius / (GALAXY_RADIUS * 0.95)).exp();
        (0.92 * ring + central_hole + halo).clamp(0.0, 1.0)
    }

    fn cartwheel_density(&self, x: f64, y: f64, radius: f64) -> f64 {
        let ring = (-0.5 * ((radius / GALAXY_RADIUS - self.ring_radius)
            / (self.ring_width * 1.25).max(0.01))
        .powi(2))
        .exp();
        let spokes = angular_spokes(y.atan2(x), 4, 0.105, self.arm_phase);
        let disk = (-radius / (GALAXY_RADIUS * 0.72)).exp();
        let core = (-2.0 * (radius / (GALAXY_RADIUS * 0.17)).powi(2)).exp();
        (0.66 * ring + 0.34 * disk * spokes + 0.10 * core).clamp(0.0, 1.0)
    }

    fn spoked_density(&self, x: f64, y: f64, radius: f64) -> f64 {
        let spokes = angular_spokes(y.atan2(x), 6, self.arm_width, self.arm_phase);
        let disk = (-radius / (GALAXY_RADIUS * 0.62)).exp();
        let core = (-2.0 * (radius / (GALAXY_RADIUS * 0.18)).powi(2)).exp();
        (disk * (0.11 + 1.55 * spokes) + 0.25 * core).clamp(0.0, 1.0)
    }

    #[cfg(test)]
    fn density_for_test(&self, x: f64, y: f64) -> f64 {
        self.density(x, y)
    }

    #[cfg(test)]
    fn spiral_arm_angle_for_test(&self, radius: f64) -> f64 {
        self.arm_phase
            + self.arm_pitch * ((radius + GALAXY_RADIUS * 0.055) / (GALAXY_RADIUS * 0.22)).ln()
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

fn sample_uniform_disk(rng: &mut DeterministicRng) -> (f64, f64) {
    let radius = GALAXY_RADIUS * random_unit(rng).sqrt();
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
        GalaxyDensityProfile::new(&mut DeterministicRng::seeded(seed), shape)
    }

    #[test]
    fn elliptical_profile_is_centrally_concentrated_and_flattened() {
        let density = profile(42, GalaxyShape::Elliptical);
        let center = density.density_for_test(0.0, 0.0);
        let major_axis_edge = density.density_for_test(GALAXY_RADIUS, 0.0);
        let minor_axis_edge = density.density_for_test(0.0, GALAXY_RADIUS * density.axis_ratio);

        assert!(center > major_axis_edge * 5.0);
        assert!(major_axis_edge > 0.0);
        assert!((0.62..=0.72).contains(&density.axis_ratio));
        assert!(minor_axis_edge > 0.0);
    }

    #[test]
    fn spiral_arms_have_higher_density_than_inter_arm_regions() {
        let density = profile(1234, GalaxyShape::Spiral4);
        let radius = GALAXY_RADIUS * 0.62;
        let arm_angle = density.spiral_arm_angle_for_test(radius);
        let spacing = TAU / 4.0;
        let arm_density = density.density_for_test(
            radius * arm_angle.cos(),
            radius * arm_angle.sin(),
        );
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
    fn ring_profile_keeps_a_central_hole() {
        let density = profile(5678, GalaxyShape::Ring);
        let center = density.density_for_test(0.0, 0.0);
        let ring = density.density_for_test(density.ring_radius * GALAXY_RADIUS, 0.0);

        assert!(
            ring > center * 5.0,
            "ring density {ring} should exceed central density {center}"
        );
    }
}

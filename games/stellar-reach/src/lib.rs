mod app;
mod empires;
mod galaxy;
mod galaxy_density;
mod galaxy_geometry;

/// Experimental Rust port of the standalone GalaxyBuilder generator.
pub mod galaxy_builder_port;
mod session;

pub use app::StellarReachApp;
pub use empires::{Empire, EmpireId, EmpireState, Species, SpeciesId, SpeciesTrait};
pub use galaxy::{
    DEFAULT_SYSTEM_COUNT, GALACTIC_CORE_EXCLUSION_RADIUS, Galaxy, GalaxyError, GalaxyShape,
    GalaxySize, MAX_SYSTEM_COUNT, MIN_SYSTEM_COUNT, MIN_SYSTEM_SPACING, Moon, Planet,
    PlanetModifier, PlanetType, PlanetaryFeature, StarClass, StarSystem,
};
pub use galaxy_geometry::GalaxyBounds;
pub use session::GameSession;

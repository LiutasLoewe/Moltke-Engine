//! Renderer-neutral snapshots and data-bound UI values.
//!
//! This crate keeps presentation data outside the authoritative simulation.
//! A frontend can consume the snapshots through `wgpu`, another renderer, or
//! a test/debug view without gaining mutable access to game state.

use moltke_core::{EdgeId, MapGraph, NodeId, Position3, Tick};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

const MAX_TOOLTIP_DEPTH: usize = 32;
const MAX_TOOLTIP_NODES: usize = 1_024;
const MAX_UI_FIELDS: usize = 16_384;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct MapModeId(String);

impl TryFrom<String> for MapModeId {
    type Error = PresentationError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl MapModeId {
    pub fn new(value: impl Into<String>) -> Result<Self, PresentationError> {
        let value = value.into();
        if valid_identifier(&value) {
            Ok(Self(value))
        } else {
            Err(PresentationError::InvalidIdentifier(value))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NodeStyle {
    pub fill_rgba: [u8; 4],
    pub border_rgba: [u8; 4],
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MapModeDefinition {
    pub id: MapModeId,
    /// First matching tag wins. An explicit order makes overlapping styles
    /// independent of hash-map iteration or content load order.
    pub tag_priority: Vec<String>,
    pub styles: BTreeMap<String, NodeStyle>,
    pub default_style: NodeStyle,
}

impl MapModeDefinition {
    pub fn validate(&self) -> Result<(), PresentationError> {
        if !valid_identifier(self.id.as_str()) {
            return Err(PresentationError::InvalidMapMode(self.id.clone()));
        }
        let mut seen = BTreeSet::new();
        for tag in &self.tag_priority {
            if !valid_identifier(tag) || !seen.insert(tag) {
                return Err(PresentationError::InvalidMapMode(self.id.clone()));
            }
            if !self.styles.contains_key(tag) {
                return Err(PresentationError::MissingTagStyle {
                    mode: self.id.clone(),
                    tag: tag.clone(),
                });
            }
        }
        if self.styles.keys().any(|tag| !valid_identifier(tag)) {
            return Err(PresentationError::InvalidMapMode(self.id.clone()));
        }
        Ok(())
    }

    fn style_for<'a>(&'a self, tags: &BTreeSet<String>) -> &'a NodeStyle {
        self.tag_priority
            .iter()
            .find_map(|tag| tags.contains(tag).then(|| self.styles.get(tag)).flatten())
            .unwrap_or(&self.default_style)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RenderNode {
    pub id: NodeId,
    pub key: String,
    pub position: Option<Position3>,
    pub tags: BTreeSet<String>,
    pub style: NodeStyle,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RenderEdge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    pub base_cost: u32,
    pub tags: BTreeSet<String>,
}

/// Immutable frontend payload. Ordered graph storage gives a stable node and
/// edge order for renderer uploads and deterministic UI selection.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MapRenderSnapshot {
    pub mode: MapModeId,
    pub tick: Tick,
    pub nodes: Vec<RenderNode>,
    pub edges: Vec<RenderEdge>,
}

impl MapRenderSnapshot {
    pub fn build(
        graph: &MapGraph,
        mode: &MapModeDefinition,
        tick: Tick,
    ) -> Result<Self, PresentationError> {
        mode.validate()?;
        let nodes = graph
            .nodes()
            .values()
            .map(|node| RenderNode {
                id: node.id,
                key: node.key.clone(),
                position: node.position,
                tags: node.tags.clone(),
                style: *mode.style_for(&node.tags),
            })
            .collect();
        let edges = graph
            .edges()
            .values()
            .map(|edge| RenderEdge {
                id: edge.id,
                from: edge.from,
                to: edge.to,
                base_cost: edge.base_cost,
                tags: edge.tags.clone(),
            })
            .collect();
        Ok(Self {
            mode: mode.id.clone(),
            tick,
            nodes,
            edges,
        })
    }

    /// Exports a bounded, dependency-free 2D SVG. It is useful for in-engine
    /// previews and tooling; OpenGL/Vulkan/wgpu remains a separate renderer
    /// responsible for GPU presentation.
    pub fn to_svg(&self) -> String {
        let mut output = String::from(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1280\" height=\"720\" viewBox=\"0 0 1280 720\">",
        );
        output.push_str("<rect width=\"1280\" height=\"720\" fill=\"#111827\"/>");
        let layout = SvgLayout::for_nodes(&self.nodes);
        let positions: BTreeMap<NodeId, (i64, i64)> = self
            .nodes
            .iter()
            .map(|node| (node.id, layout.place(node.position, node.id.0)))
            .collect();
        for edge in &self.edges {
            let (Some((x1, y1)), Some((x2, y2))) =
                (positions.get(&edge.from), positions.get(&edge.to))
            else {
                continue;
            };
            use fmt::Write;
            let _ = writeln!(
                output,
                "<line x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" stroke=\"#94a3b8\" stroke-width=\"2\"/>"
            );
        }
        for node in &self.nodes {
            let (x, y) = positions[&node.id];
            let fill = format!(
                "#{:02x}{:02x}{:02x}",
                node.style.fill_rgba[0], node.style.fill_rgba[1], node.style.fill_rgba[2]
            );
            let border = format!(
                "#{:02x}{:02x}{:02x}",
                node.style.border_rgba[0], node.style.border_rgba[1], node.style.border_rgba[2]
            );
            use fmt::Write;
            let _ = writeln!(
                output,
                "<circle cx=\"{x}\" cy=\"{y}\" r=\"18\" fill=\"{fill}\" stroke=\"{border}\" stroke-width=\"3\"><title>{}</title></circle>",
                node.key.replace('&', "&amp;").replace('<', "&lt;")
            );
        }
        output.push_str("</svg>");
        output
    }
}

const SVG_SIZE: (i64, i64) = (1_280, 720);
const SVG_MARGIN: i64 = 20;

/// Maps node coordinates onto the fixed SVG canvas. Coordinates around the
/// origin keep one pixel per unit; larger or shifted maps are scaled to fit, so
/// no node ends up stacked on the border.
enum SvgLayout {
    Centered,
    Fitted {
        min: (i128, i128),
        span: (i128, i128),
    },
}

impl SvgLayout {
    fn for_nodes(nodes: &[RenderNode]) -> Self {
        let positions = || nodes.iter().filter_map(|node| node.position);
        let half = (SVG_SIZE.0 / 2 - SVG_MARGIN, SVG_SIZE.1 / 2 - SVG_MARGIN);
        if positions().all(|position| {
            (-half.0..=half.0).contains(&position.x) && (-half.1..=half.1).contains(&position.y)
        }) {
            return Self::Centered;
        }
        let (mut min, mut max) = ((i64::MAX, i64::MAX), (i64::MIN, i64::MIN));
        for position in positions() {
            min = (min.0.min(position.x), min.1.min(position.y));
            max = (max.0.max(position.x), max.1.max(position.y));
        }
        let min = (i128::from(min.0), i128::from(min.1));
        Self::Fitted {
            min,
            span: (i128::from(max.0) - min.0, i128::from(max.1) - min.1),
        }
    }

    fn place(&self, position: Option<Position3>, id: u32) -> (i64, i64) {
        let Some(position) = position else {
            let column = i64::from(id % 20);
            let row = i64::from(id / 20);
            return (40 + column * 60, 40 + row * 60);
        };
        match self {
            Self::Centered => (position.x + SVG_SIZE.0 / 2, position.y + SVG_SIZE.1 / 2),
            Self::Fitted { min, span } => {
                let area = (
                    i128::from(SVG_SIZE.0 - 2 * SVG_MARGIN),
                    i128::from(SVG_SIZE.1 - 2 * SVG_MARGIN),
                );
                // Use the tighter axis for both, which keeps the proportions.
                let (numerator, denominator) = if span.0 * area.1 >= span.1 * area.0 {
                    (area.0, span.0.max(1))
                } else {
                    (area.1, span.1.max(1))
                };
                // Never enlarge a small map that is merely off-center.
                let (numerator, denominator) = if numerator > denominator {
                    (1, 1)
                } else {
                    (numerator, denominator)
                };
                let axis = |value: i64, min: i128, span: i128, area: i128| {
                    let used = span * numerator / denominator;
                    let offset = (i128::from(value) - min) * numerator / denominator;
                    i64::try_from(i128::from(SVG_MARGIN) + (area - used) / 2 + offset)
                        .unwrap_or(SVG_MARGIN)
                };
                (
                    axis(position.x, min.0, span.0, area.0),
                    axis(position.y, min.1, span.1, area.1),
                )
            }
        }
    }
}

/// Values bound to a UI view without coupling the simulation to a widget
/// toolkit. Text can be literal or a localization key resolved by the client.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum UiValue {
    Text(String),
    LocalizationKey(String),
    Integer(i64),
    Fixed(moltke_core::Fixed),
    Boolean(bool),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UiField {
    pub key: String,
    pub value: UiValue,
    #[serde(default)]
    pub tooltip: Option<TooltipNode>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TooltipNode {
    pub title_key: String,
    #[serde(default)]
    pub value: Option<UiValue>,
    #[serde(default)]
    pub children: Vec<TooltipNode>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct UiDataView {
    pub fields: Vec<UiField>,
}

impl UiDataView {
    pub fn validate(&self) -> Result<(), PresentationError> {
        if self.fields.len() > MAX_UI_FIELDS {
            return Err(PresentationError::TooManyUiFields(self.fields.len()));
        }
        let mut keys = BTreeSet::new();
        let mut count = 0;
        for field in &self.fields {
            if !valid_identifier(&field.key) || !keys.insert(&field.key) {
                return Err(PresentationError::InvalidUiField(field.key.clone()));
            }
            if let Some(tooltip) = &field.tooltip {
                validate_tooltip(tooltip, 0, &mut count)?;
            }
        }
        Ok(())
    }
}

fn validate_tooltip(
    tooltip: &TooltipNode,
    depth: usize,
    count: &mut usize,
) -> Result<(), PresentationError> {
    if depth >= MAX_TOOLTIP_DEPTH {
        return Err(PresentationError::TooltipTooDeep);
    }
    *count += 1;
    if *count > MAX_TOOLTIP_NODES {
        return Err(PresentationError::TooManyTooltipNodes);
    }
    if !valid_identifier(&tooltip.title_key) {
        return Err(PresentationError::InvalidLocalizationKey(
            tooltip.title_key.clone(),
        ));
    }
    for child in &tooltip.children {
        validate_tooltip(child, depth + 1, count)?;
    }
    Ok(())
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':'))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PresentationError {
    InvalidIdentifier(String),
    InvalidMapMode(MapModeId),
    MissingTagStyle { mode: MapModeId, tag: String },
    InvalidUiField(String),
    InvalidLocalizationKey(String),
    TooltipTooDeep,
    TooManyTooltipNodes,
    TooManyUiFields(usize),
}

impl fmt::Display for PresentationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid presentation data: {self:?}")
    }
}

impl std::error::Error for PresentationError {}

#[cfg(test)]
mod tests {
    use super::*;
    use moltke_core::{MapEdge, MapGraph, MapNode};

    #[test]
    fn map_snapshot_exports_bounded_svg_preview() {
        let mut graph = MapGraph::default();
        graph
            .add_node(MapNode {
                id: NodeId(1),
                key: "alpha".to_owned(),
                position: Some(Position3 {
                    x: 100,
                    y: 100,
                    z: 0,
                }),
                tags: BTreeSet::new(),
            })
            .expect("node");
        graph
            .add_node(MapNode {
                id: NodeId(2),
                key: "beta".to_owned(),
                position: Some(Position3 {
                    x: 300,
                    y: 200,
                    z: 0,
                }),
                tags: BTreeSet::new(),
            })
            .expect("node");
        graph
            .add_edge(MapEdge {
                id: EdgeId(1),
                from: NodeId(1),
                to: NodeId(2),
                base_cost: 1,
                tags: BTreeSet::new(),
            })
            .expect("edge");
        let mode = MapModeDefinition {
            id: MapModeId::new("terrain").expect("mode"),
            tag_priority: Vec::new(),
            styles: BTreeMap::new(),
            default_style: NodeStyle {
                fill_rgba: [40, 120, 80, 255],
                border_rgba: [220, 220, 220, 255],
            },
        };
        let snapshot = MapRenderSnapshot::build(&graph, &mode, Tick(1)).expect("snapshot");
        let svg = snapshot.to_svg();
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("<circle"));
        assert!(svg.contains("<line"));
        assert!(svg.ends_with("</svg>"));
    }

    #[test]
    fn svg_layout_keeps_large_maps_inside_the_canvas_without_stacking_nodes() {
        let node = |id, x, y| RenderNode {
            id: NodeId(id),
            key: format!("n{id}"),
            position: Some(Position3 { x, y, z: 0 }),
            tags: BTreeSet::new(),
            style: NodeStyle {
                fill_rgba: [0; 4],
                border_rgba: [0; 4],
            },
        };
        for corners in [
            [(180, 160), (430, 210), (330, 470), (110, 390)],
            [(0, 0), (9_000, 0), (9_000, 4_000), (8_000, 4_000)],
            [(i64::MIN, 0), (i64::MAX, 0), (0, i64::MAX), (0, i64::MIN)],
        ] {
            let nodes: Vec<_> = (1..)
                .zip(corners)
                .map(|(id, (x, y))| node(id, x, y))
                .collect();
            let layout = SvgLayout::for_nodes(&nodes);
            let placed: BTreeSet<_> = nodes
                .iter()
                .map(|node| layout.place(node.position, node.id.0))
                .collect();
            assert_eq!(placed.len(), nodes.len(), "{placed:?}");
            assert!(
                placed
                    .iter()
                    .all(|(x, y)| (20..=1_260).contains(x) && (20..=700).contains(y)),
                "{placed:?}"
            );
        }
    }
}

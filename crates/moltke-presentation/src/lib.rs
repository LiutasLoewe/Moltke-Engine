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
#[serde(transparent)]
pub struct MapModeId(String);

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
        for edge in &self.edges {
            let Some(from) = self.nodes.iter().find(|node| node.id == edge.from) else {
                continue;
            };
            let Some(to) = self.nodes.iter().find(|node| node.id == edge.to) else {
                continue;
            };
            let (x1, y1) = svg_position(from.position, from.id.0);
            let (x2, y2) = svg_position(to.position, to.id.0);
            use fmt::Write;
            let _ = writeln!(
                output,
                "<line x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" stroke=\"#94a3b8\" stroke-width=\"2\"/>"
            );
        }
        for node in &self.nodes {
            let (x, y) = svg_position(node.position, node.id.0);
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

fn svg_position(position: Option<Position3>, id: u32) -> (i64, i64) {
    position
        .map(|value| {
            (
                (value.x.clamp(-640, 640) + 640).clamp(20, 1260),
                (value.y.clamp(-360, 360) + 360).clamp(20, 700),
            )
        })
        .unwrap_or_else(|| {
            let column = i64::from(id % 20);
            let row = i64::from(id / 20);
            (40 + column * 60, 40 + row * 60)
        })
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
}

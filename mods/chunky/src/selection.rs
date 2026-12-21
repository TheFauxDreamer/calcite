//! What a task covers (`Selection`): a world, a center, radii, a shape, a pattern to visit chunks in, and a rate limit.

/// `Selection.DEFAULT_RADIUS`.
pub const DEFAULT_RADIUS: f64 = 500.0;

/// A pattern and its value, such as `csv` and a file name (`Parameter`).
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub kind: String,
    pub value: Option<String>,
}

impl Pattern {
    pub fn of(kind: &str) -> Pattern {
        Pattern { kind: kind.to_owned(), value: None }
    }

    /// `Parameter.of(expression)`: `kind=value`, split as `String.split("=")` splits.
    pub fn parse(expression: &str) -> Pattern {
        let mut parts: Vec<&str> = expression.split('=').collect();
        while parts.len() > 1 && parts.last().is_some_and(|part| part.is_empty()) {
            parts.pop();
        }
        Pattern { kind: parts.first().copied().unwrap_or_default().to_owned(), value: parts.get(1).map(|value| (*value).to_owned()) }
    }

    /// `Parameter.toString`.
    pub fn name(&self) -> String {
        match &self.value {
            Some(value) => format!("{}={value}", self.kind),
            None => self.kind.clone(),
        }
    }
}

/// The patterns a player may name (`PatternType.ALL`).
pub const PATTERNS: [&str; 8] = ["concentric", "loop", "spiral", "csv", "region", "world", "strip", "ring"];

#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    pub world: String,
    pub center_x: f64,
    pub center_z: f64,
    pub radius_x: f64,
    pub radius_z: f64,
    pub pattern: Pattern,
    pub shape: String,
    pub rate_limit: i32,
}

impl Selection {
    /// `Selection.builder`: 0, 0, radius 500, the ring pattern, a square.
    pub fn new(world: &str) -> Selection {
        Selection {
            world: world.to_owned(),
            center_x: 0.0,
            center_z: 0.0,
            radius_x: DEFAULT_RADIUS,
            radius_z: DEFAULT_RADIUS,
            pattern: Pattern::of("ring"),
            shape: "square".to_owned(),
            rate_limit: 0,
        }
    }

    pub fn center_chunk_x(&self) -> i32 {
        (self.center_x as i32) >> 4
    }

    pub fn center_chunk_z(&self) -> i32 {
        (self.center_z as i32) >> 4
    }

    pub fn radius_chunks_x(&self) -> i32 {
        (self.radius_x / 16.0).ceil() as i32
    }

    pub fn radius_chunks_z(&self) -> i32 {
        (self.radius_z / 16.0).ceil() as i32
    }

    pub fn diameter_chunks_x(&self) -> i32 {
        2 * self.radius_chunks_x() + 1
    }

    pub fn diameter_chunks_z(&self) -> i32 {
        2 * self.radius_chunks_z() + 1
    }

    pub fn center_region_x(&self) -> i32 {
        self.center_chunk_x() >> 5
    }

    pub fn center_region_z(&self) -> i32 {
        self.center_chunk_z() >> 5
    }

    /// `(int) Math.ceil(radiusChunks / 32.0F)`, in floats as the original divides.
    pub fn radius_regions_x(&self) -> i32 {
        (self.radius_chunks_x() as f32 / 32.0).ceil() as i32
    }

    pub fn radius_regions_z(&self) -> i32 {
        (self.radius_chunks_z() as f32 / 32.0).ceil() as i32
    }

    /// Whether the shape uses its own z radius.
    pub fn uses_z(&self) -> bool {
        matches!(self.shape.as_str(), "rectangle" | "ellipse" | "oval")
    }
}

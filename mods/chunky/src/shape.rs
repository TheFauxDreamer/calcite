//! The shapes a selection can take (`org.popcraft.chunky.shape`): each says whether a point is inside it.

use crate::selection::Selection;

/// `Math.toRadians`, as the JDK computes it.
fn to_radians(degrees: f64) -> f64 {
    degrees * 0.017_453_292_519_943_295
}

/// `ShapeUtil.insideLine`: whether `c` is on the inner side of the line from `a` to `b`.
fn inside_line(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    (b[0] - a[0]) * (c[1] - a[1]) > (b[1] - a[1]) * (c[0] - a[0])
}

#[derive(Debug, Clone)]
pub enum Kind {
    Circle,
    Diamond([[f64; 2]; 4]),
    Ellipse,
    Hexagon([[f64; 2]; 6]),
    Pentagon([[f64; 2]; 5]),
    Rectangle,
    Square,
    /// The five points.
    Star([[f64; 2]; 5]),
    Triangle([[f64; 2]; 3]),
}

/// A shape over a selection (`AbstractShape`).
#[derive(Debug, Clone)]
pub struct Shape {
    pub center: [f64; 2],
    pub radius: [f64; 2],
    pub kind: Kind,
}

/// The shapes a player may name (`ShapeType.all`).
pub const NAMES: [&str; 9] = ["circle", "diamond", "ellipse", "hexagon", "pentagon", "rectangle", "square", "star", "triangle"];

impl Shape {
    /// `ShapeFactory.getShape`: chunk-aligned shapes center on the middle of the center chunk and cover whole chunks.
    pub fn of(selection: &Selection, chunk_aligned: bool) -> Shape {
        let (center, radius) = if chunk_aligned {
            let center = [f64::from(selection.center_chunk_x() << 4) + 8.0, f64::from(selection.center_chunk_z() << 4) + 8.0];
            let diameter = [f64::from(selection.diameter_chunks_x() << 4), f64::from(selection.diameter_chunks_z() << 4)];
            (center, [diameter[0] / 2.0, diameter[1] / 2.0])
        } else {
            ([selection.center_x, selection.center_z], [selection.radius_x, selection.radius_z])
        };
        let [cx, cz] = center;
        let r = radius[0];
        let around = |degrees: f64| [cx + r * to_radians(degrees).cos(), cz + r * to_radians(degrees).sin()];
        let kind = match selection.shape.as_str() {
            "circle" => Kind::Circle,
            "diamond" => Kind::Diamond([[cx, cz + r], [cx - r, cz], [cx, cz - r], [cx + r, cz]]),
            "ellipse" | "oval" => Kind::Ellipse,
            "hexagon" => Kind::Hexagon([around(60.0), around(120.0), around(180.0), around(240.0), around(300.0), around(360.0)]),
            "pentagon" => Kind::Pentagon([around(54.0), around(126.0), around(198.0), around(270.0), around(342.0)]),
            "rectangle" => Kind::Rectangle,
            "star" => Kind::Star([around(54.0), around(126.0), around(198.0), around(270.0), around(342.0)]),
            "triangle" => Kind::Triangle([[cx + r, cz + r], [cx - r, cz + r], [cx, cz - r]]),
            _ => Kind::Square,
        };
        Shape { center, radius, kind }
    }

    /// `Shape.name`.
    pub fn name(&self) -> &'static str {
        match self.kind {
            Kind::Circle => "circle",
            Kind::Diamond(_) => "diamond",
            Kind::Ellipse => "ellipse",
            Kind::Hexagon(_) => "hexagon",
            Kind::Pentagon(_) => "pentagon",
            Kind::Rectangle => "rectangle",
            Kind::Square => "square",
            Kind::Star(_) => "star",
            Kind::Triangle(_) => "triangle",
        }
    }

    /// `Shape.isBounding`.
    pub fn is_bounding(&self, x: f64, z: f64) -> bool {
        let [cx, cz] = self.center;
        let [rx, rz] = self.radius;
        let point = [x, z];
        let polygon = |points: &[[f64; 2]]| (0..points.len()).all(|index| inside_line(points[index], points[(index + 1) % points.len()], point));
        match &self.kind {
            Kind::Circle => (cx - x).hypot(cz - z) <= rx,
            Kind::Ellipse => (x - cx).powi(2) / rx.powi(2) + (z - cz).powi(2) / rz.powi(2) <= 1.0,
            Kind::Rectangle => x >= cx - rx && x <= cx + rx && z >= cz - rz && z <= cz + rz,
            Kind::Square => x >= cx - rx && x <= cx + rx && z >= cz - rx && z <= cz + rx,
            Kind::Diamond(points) => polygon(points),
            Kind::Hexagon(points) => polygon(points),
            Kind::Pentagon(points) => polygon(points),
            Kind::Triangle(points) => polygon(points),
            Kind::Star(p) => {
                let side = |a: usize, b: usize| inside_line(p[a], p[b], point);
                let (s13, s24, s35, s41, s52) = (side(0, 2), side(1, 3), side(2, 4), side(3, 0), side(4, 1));
                (s13 && s24 && s35 && s41) || (s24 && s35 && s41 && s52) || (s35 && s41 && s52 && s13) || (s41 && s52 && s13 && s24) || (s52 && s13 && s24 && s35)
            }
        }
    }
}

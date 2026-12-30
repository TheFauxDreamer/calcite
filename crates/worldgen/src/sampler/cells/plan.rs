use crate::context::Field;
use crate::definition::{Axis, UpscaleAxis, UpscaleMode};
use crate::key_hasher::FastMap;
use crate::sampler::{Node, NodeId, Program};

pub(super) const MAX_STEPS: usize = 32;
pub(super) const CELL: [i32; 3] = [4, 8, 4];

pub(super) type Register = u8;

#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    Corners(u8),
    Rows(u8),
    Constant(f32),
    Abs(Register),
    Squeeze(Register),
    ConstAdd(Register, f32),
    ConstSub(f32, Register),
    ConstMul(Register, f32),
    Clamp(Register, f32, f32),
    Add(Register, Register),
    Min(Register, Register),
    Max(Register, Register),
    Range { input: Register, min: f32, max: f32, inside: Register, outside: Register },
}

#[derive(Debug)]
pub(crate) struct CellPlan {
    pub(super) steps: Vec<Step>,
    pub(super) corners: Vec<NodeId>,
    pub(super) rows: Vec<NodeId>,
    pub(super) first_bounds_all: bool,
}

impl CellPlan {
    pub(super) fn result(&self) -> usize {
        self.steps.len() - 1
    }
}

struct Writer<'p> {
    program: &'p Program,
    plan: CellPlan,
    known: FastMap<NodeId, Register>,
}

impl Program {
    pub(crate) fn cell_plan(&self, root: NodeId) -> Option<CellPlan> {
        let plan = CellPlan { steps: Vec::new(), corners: Vec::new(), rows: Vec::new(), first_bounds_all: false };
        let mut writer = Writer { program: self, plan, known: FastMap::default() };
        let result = writer.write(root)?;
        let mut plan = writer.plan;
        if plan.corners.is_empty() || usize::from(result) != plan.result() {
            return None;
        }
        plan.first_bounds_all = super::bounds::first_leaf_bounds_all(&plan);
        Some(plan)
    }

    fn reads_only_height(&self, node: &Node) -> bool {
        match node {
            Node::SliceXz(..) => true,
            Node::Gradient(gradient) => gradient.axis == Axis::Y,
            _ => false,
        }
    }
}

impl Writer<'_> {
    fn write(&mut self, id: NodeId) -> Option<Register> {
        if let Some(&register) = self.known.get(&id) {
            return Some(register);
        }
        let program = self.program;
        let step = match &program.nodes[id as usize] {
            Node::Cache { input, .. } => return self.write(*input),
            Node::Add(input, other) | Node::Add(other, input) if program.is_beardifier(*other) => return self.write(*input),
            node if program.reads_only_height(node) => {
                self.plan.rows.push(id);
                Step::Rows(self.plan.rows.len() as u8 - 1)
            }
            Node::Upscale { input, upscaler } => {
                let linear = |cell_size: i32| UpscaleAxis { mode: UpscaleMode::InterpolateLinear, cell_size };
                if *upscaler.axes() != CELL.map(linear) {
                    return None;
                }
                self.plan.corners.push(*input);
                Step::Corners(self.plan.corners.len() as u8 - 1)
            }
            Node::Constant(value) => Step::Constant(*value),
            Node::Abs(input) => Step::Abs(self.write(*input)?),
            Node::Squeeze(input) => Step::Squeeze(self.write(*input)?),
            Node::ConstAdd(input, constant) => Step::ConstAdd(self.write(*input)?, *constant),
            Node::ConstSub(constant, input) => Step::ConstSub(*constant, self.write(*input)?),
            Node::ConstMul(input, constant) if *constant != 0.0 => Step::ConstMul(self.write(*input)?, *constant),
            Node::Clamp(input, low, high) => Step::Clamp(self.write(*input)?, *low, *high),
            Node::Add(left, right) => Step::Add(self.write(*left)?, self.write(*right)?),
            Node::Min(left, right, _) => Step::Min(self.write(*left)?, self.write(*right)?),
            Node::Max(left, right, _) => Step::Max(self.write(*left)?, self.write(*right)?),
            Node::RangeChoice { input, min, max, in_range, out_of_range } => {
                let input = self.write(*input)?;
                Step::Range { input, min: *min, max: *max, inside: self.write(*in_range)?, outside: self.write(*out_of_range)? }
            }
            Node::RangeChoiceConst { input, min, max, in_range, out_of_range } => {
                let input = self.write(*input)?;
                let inside = self.push(Step::Constant(*in_range))?;
                Step::Range { input, min: *min, max: *max, inside, outside: self.push(Step::Constant(*out_of_range))? }
            }
            _ => return None,
        };
        let register = self.push(step)?;
        self.known.insert(id, register);
        Some(register)
    }

    fn push(&mut self, step: Step) -> Option<Register> {
        self.plan.steps.push(step);
        (self.plan.steps.len() <= MAX_STEPS).then(|| self.plan.steps.len() as Register - 1)
    }
}

impl Program {
    fn is_beardifier(&self, id: NodeId) -> bool {
        matches!(self.nodes[id as usize], Node::External(Field::Beardifier, fallback) if fallback == 0.0)
    }
}

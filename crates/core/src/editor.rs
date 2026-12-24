use crate::Plan;

const DEPTH: usize = 200;

/// A plan with undo and redo. Each edit, or each whole gesture, is one step.
#[derive(Clone, Debug, Default)]
pub struct Editor {
    pub plan: Plan,
    undo: Vec<Plan>,
    redo: Vec<Plan>,
    gesture: Option<Plan>,
    coalesce: Option<&'static str>,
}

impl Editor {
    pub fn new(plan: Plan) -> Editor {
        Editor { plan, ..Default::default() }
    }

    fn record(&mut self, before: Plan) {
        if before == self.plan {
            return;
        }
        self.undo.push(before);
        if self.undo.len() > DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Applies one undoable edit; returns whether it changed the plan.
    pub fn edit(&mut self, f: impl FnOnce(&mut Plan)) -> bool {
        self.coalesce = None;
        let before = self.plan.clone();
        f(&mut self.plan);
        let changed = before != self.plan;
        self.record(before);
        changed
    }

    /// Like `edit`, but repeated edits with the same tag (typing in one field) undo together.
    pub fn edit_coalesced(&mut self, tag: &'static str, f: impl FnOnce(&mut Plan)) -> bool {
        if self.coalesce == Some(tag) && !self.undo.is_empty() {
            let before = self.plan.clone();
            f(&mut self.plan);
            self.redo.clear();
            return before != self.plan;
        }
        let changed = self.edit(f);
        if changed {
            self.coalesce = Some(tag);
        }
        changed
    }

    /// Ends a run of coalesced edits: the next is a step of its own, whatever its tag.
    pub fn seal(&mut self) {
        self.coalesce = None;
    }

    /// Starts a gesture (a drag): its live changes become one step at `end`.
    pub fn begin(&mut self) {
        self.coalesce = None;
        self.gesture = Some(self.plan.clone());
    }

    pub fn in_gesture(&self) -> bool {
        self.gesture.is_some()
    }

    pub fn end(&mut self) {
        if let Some(before) = self.gesture.take() {
            self.record(before);
        }
    }

    /// Abandons a gesture, restoring the plan from before it.
    pub fn cancel(&mut self) {
        if let Some(before) = self.gesture.take() {
            self.plan = before;
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        self.coalesce = None;
        let Some(prev) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.plan, prev));
        true
    }

    pub fn redo(&mut self) -> bool {
        self.coalesce = None;
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.plan, next));
        true
    }
}

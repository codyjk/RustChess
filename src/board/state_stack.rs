//! The `StateStack` type: a stack of values that a move changes, so that undo can restore them.

/// A generic stack for managing state that needs to be pushed/popped during move application/undo.
#[derive(Clone)]
pub(super) struct StateStack<T> {
    stack: Vec<T>,
}

impl<T: Clone> StateStack<T> {
    pub(super) fn new(initial: T) -> Self {
        Self {
            stack: vec![initial],
        }
    }

    pub(super) fn push(&mut self, value: T) -> T {
        let cloned = value.clone();
        self.stack.push(value);
        cloned
    }

    pub(super) fn peek(&self) -> &T {
        self.stack.last().expect("StateStack should never be empty")
    }

    pub(super) fn pop(&mut self) -> T {
        self.stack.pop().expect("StateStack should never be empty")
    }
}

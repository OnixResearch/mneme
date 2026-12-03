//! Postorder constructor traversal, shared by parsing and ground-term lookup.

pub(super) struct Application<'a, T> {
    pub(super) constructor: &'a str,
    pub(super) args: &'a [T],
}

struct Frame<'a, T, V> {
    constructor: &'a str,
    pending: &'a [T],
    completed: Vec<V>,
}

impl<'a, T, V> Frame<'a, T, V> {
    fn new(application: Application<'a, T>) -> Self {
        Self {
            constructor: application.constructor,
            pending: application.args,
            completed: Vec::with_capacity(application.args.len()),
        }
    }

    fn next_input(&mut self) -> Option<&'a T> {
        let (next, remaining) = self.pending.split_first()?;
        self.pending = remaining;
        Some(next)
    }
}

pub(super) fn fold<'a, T, V, E>(
    input: &'a T,
    mut inspect: impl FnMut(&'a T, usize) -> Result<std::ops::ControlFlow<V, Application<'a, T>>, E>,
    mut assemble: impl FnMut(&str, Vec<V>) -> V,
) -> Result<V, E> {
    let mut parents = Vec::<Frame<'_, _, _>>::new();
    let mut next = inspect(input, 0)?;
    loop {
        let value = match next {
            std::ops::ControlFlow::Break(value) => value,
            std::ops::ControlFlow::Continue(application) => {
                let arity = application.args.len();
                let mut frame = Frame::new(application);
                if let Some(input) = frame.next_input() {
                    debug_assert_eq!(frame.pending.len().saturating_add(1), arity);
                    parents.reserve(1);
                    parents.push(frame);
                    next = inspect(input, parents.len())?;
                    continue;
                }
                assemble(frame.constructor, frame.completed)
            }
        };
        next = match resume(&mut parents, value, &mut assemble) {
            std::ops::ControlFlow::Break(value) => return Ok(value),
            std::ops::ControlFlow::Continue(input) => {
                debug_assert!(
                    !parents.is_empty(),
                    "a sibling continues under an open parent"
                );
                inspect(input, parents.len())?
            }
        };
    }
}

fn resume<'a, T, V>(
    parents: &mut Vec<Frame<'a, T, V>>,
    mut value: V,
    assemble: &mut impl FnMut(&str, Vec<V>) -> V,
) -> std::ops::ControlFlow<V, &'a T> {
    while let Some(mut parent) = parents.pop() {
        parent.completed.push(value);
        if let Some(input) = parent.next_input() {
            parents.push(parent);
            return std::ops::ControlFlow::Continue(input);
        }
        value = assemble(parent.constructor, parent.completed);
    }
    std::ops::ControlFlow::Break(value)
}

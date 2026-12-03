//! Allocation-free wildcard matching over path segments and Unicode scalars.

pub(super) struct Pattern<'a>(&'a str);

impl<'a> Pattern<'a> {
    pub(super) const fn new(text: &'a str) -> Self {
        Self(text)
    }

    pub(super) fn matches(&self, path: &str) -> bool {
        scan(
            self.0.split('/'),
            path.split('/'),
            |part| part == "**",
            |pattern, segment| Pattern::new(pattern).matches_segment(segment),
        )
    }

    fn matches_segment(&self, segment: &str) -> bool {
        scan(
            self.0.chars(),
            segment.chars(),
            |token| token == '*',
            |token, scalar| token == '?' || token == scalar,
        )
    }
}

/// Each star initially consumes nothing. When a later token fails, extend the
/// most recent star by one item and retry its suffix. An earlier star cannot
/// give a suffix more room than the earliest match of the intervening tokens.
fn scan<I>(
    pattern: I,
    input: I,
    is_star: impl Fn(I::Item) -> bool,
    accepts: impl Fn(I::Item, I::Item) -> bool,
) -> bool
where
    I: Iterator + Clone,
    I::Item: Copy,
{
    let mut cursor = Cursor { pattern, input };
    let mut retry = None;
    loop {
        if cursor.matches_to_end(&mut retry, &is_star, &accepts) {
            return true;
        }
        let Some(next) = retry.as_mut().and_then(Cursor::extend_star) else {
            return false;
        };
        cursor = next;
    }
}

/// A position in both streams, also used to retain the last wildcard's suffix.
#[derive(Clone)]
struct Cursor<I> {
    pattern: I,
    input: I,
}

impl<I: Iterator + Clone> Cursor<I>
where
    I::Item: Copy,
{
    fn matches_to_end(
        &mut self,
        retry: &mut Option<Self>,
        is_star: &impl Fn(I::Item) -> bool,
        accepts: &impl Fn(I::Item, I::Item) -> bool,
    ) -> bool {
        loop {
            let token = self.pattern.next();
            if token.is_some_and(is_star) {
                *retry = Some(self.clone());
                continue;
            }
            match (token, self.input.next()) {
                (None, None) => return true,
                (Some(token), Some(item)) if accepts(token, item) => {}
                (Some(_) | None, Some(_) | None) => return false,
            }
        }
    }

    fn extend_star(&mut self) -> Option<Self> {
        self.input.next()?;
        Some(self.clone())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn double_star_can_backtrack_across_path_segments() {
        let pattern = super::Pattern::new("**/notes/**/review?.md");
        assert!(pattern.matches("notes/reviewé.md"));
        assert!(pattern.matches("folder/notes/archive/notes/review7.md"));
        assert!(!pattern.matches("folder/summary/review7.md"));
    }

    #[test]
    fn segment_wildcards_respect_slashes_and_scalar_boundaries() {
        let pattern = super::Pattern::new("notes/*-?.md");
        assert!(pattern.matches("notes/plan-🦀.md"));
        assert!(!pattern.matches("notes/sub/plan-🦀.md"));
        assert!(!pattern.matches("notes/plan-🦀x.md"));
    }
}

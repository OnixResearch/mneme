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
    mut pattern: I,
    mut input: I,
    is_star: impl Fn(I::Item) -> bool,
    accepts: impl Fn(I::Item, I::Item) -> bool,
) -> bool
where
    I: Iterator + Clone,
    I::Item: Copy,
{
    let mut retry = None;
    loop {
        let token = pattern.next();
        if token.is_some_and(&is_star) {
            retry = Some((pattern.clone(), input.clone()));
            continue;
        }
        match (token, input.next()) {
            (None, None) => return true,
            (Some(token), Some(item)) if accepts(token, item) => continue,
            (Some(_) | None, Some(_) | None) => {}
        }
        let Some((suffix, remaining)) = &mut retry else {
            return false;
        };
        if remaining.next().is_none() {
            return false;
        }
        pattern = suffix.clone();
        input = remaining.clone();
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

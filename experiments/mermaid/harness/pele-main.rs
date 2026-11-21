//! Minimal native harness for the pinned pele-rs checkout.
//!
//! It uses `Engine::render_source_bounded`, the entry point that applies the
//! independent 16 MiB source-byte budget, and the deterministic Rust fallback
//! metrics. A fixed clock is opt-in so Gantt can be measured without allowing
//! the host clock to change output bytes.

use std::io::Read;
use pele::compat::{
    text::MetricsResources,
    Engine, PeleError, RenderOptions, RenderResources, TextRequest,
};

struct BoundedResources {
    metrics: MetricsResources,
    fixed_clock: Option<f64>,
}

impl RenderResources for BoundedResources {
    fn text_width(&mut self, request: TextRequest<'_>) -> Result<f64, PeleError> {
        self.metrics.text_width(request)
    }

    fn now_millis(&mut self) -> Result<f64, PeleError> {
        self.fixed_clock.ok_or_else(|| {
            PeleError::new(
                "Host did not supply a clock",
                pele::compat::ErrorCode::Semantic,
            )
        })
    }
}

fn main() {
    let mut source = String::new();
    if std::io::stdin().read_to_string(&mut source).is_err() {
        eprintln!("error: source is not valid UTF-8");
        std::process::exit(3);
    }
    let mut options = RenderOptions::default();
    if let Ok(limit) = std::env::var("PELE_SOURCE_LIMIT") {
        let limit = if limit == "max" {
            usize::MAX
        } else {
            limit.parse::<usize>().unwrap_or_else(|_| {
                eprintln!("error: PELE_SOURCE_LIMIT must be an integer or max");
                std::process::exit(3);
            })
        };
        options.parse.preparation.limit = limit;
    }
    let fixed_clock = std::env::var("PELE_FIXED_CLOCK")
        .ok()
        .as_deref()
        .filter(|value| *value == "1")
        .map(|_| 1_700_000_000_000.0_f64);
    let engine = Engine::with_builtins();
    let mut resources = BoundedResources {
        metrics: MetricsResources,
        fixed_clock,
    };
    match engine.render_source_bounded(&source, &options, None, &mut resources) {
        Ok(result) => {
            println!(
                "{{\"type\":\"{}\",\"width\":{},\"height\":{},\"svgBytes\":{},\"upstream\":\"{}\"}}",
                result.diagram_type.as_str(),
                result.rendered.width,
                result.rendered.height,
                result.rendered.svg.len(),
                pele::compat::UPSTREAM_REVISION
            );
            println!("{}", result.rendered.svg);
        }
        Err(error) => {
            eprintln!(
                "error: {} [{:?}] at {}:{}: {}",
                error.name, error.code, error.line, error.column, error.message
            );
            std::process::exit(2);
        }
    }
}

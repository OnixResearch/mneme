//! A private local llama.cpp process serves the exact GGUF while the official
//! PaddleOCR pipeline performs layout, cropping, structured recognition and
//! mapping. No direct VLM prompt or remote endpoint is substituted.

const TOOL_MEMORY: u64 = 8 * 1024 * 1024 * 1024;
const TOOL_OUTPUT: u64 = 64 * 1024 * 1024;
const STARTUP_SECONDS: u64 = 120;
const ALIAS: &str = "PaddleOCR-VL-1.6";

pub(super) fn recognize(
    settings: &super::Settings,
    decoded: mneme_doc::images::Decoded,
    page: u32,
) -> Result<serde_json::Value, String> {
    settings.check()?;
    let dimensions = (decoded.width, decoded.height);
    let scratch = crate::model::media::pages::process::scratch("mneme-paddle-page-")?;
    let input = scratch.path().join("page.png");
    write_png(&input, decoded)?;
    let output = scratch.path().join("output");
    std::fs::create_dir(&output).map_err(|error| error.to_string())?;
    let fonts = scratch.path().join("paddlex/fonts");
    std::fs::create_dir_all(&fonts).map_err(|error| error.to_string())?;
    let font = crate::model::media::pages::process::bounded_file(&settings.font, 32 * 1024 * 1024)?;
    std::fs::write(fonts.join("PingFang-SC-Regular.ttf"), font)
        .map_err(|error| error.to_string())?;
    let environment = environment(settings, scratch.path())?;
    let port = free_port()?;
    let api_key = mneme_store::payload::random_hex(32).map_err(|error| error.to_string())?;
    let server_args = server_arguments(settings, port, &api_key);
    let mut server = crate::model::media::pages::process::spawn(
        &settings.prlimit,
        crate::model::media::pages::process::Tool {
            path: &settings.llama_server,
            args: &server_args,
            directory: scratch.path(),
            environment: &environment,
        },
        crate::model::media::pages::process::Budget {
            memory: TOOL_MEMORY,
            output: TOOL_OUTPUT,
            seconds: settings.unit_seconds,
        },
    )?;
    wait_ready(&mut server, port)?;
    let args = pipeline_args(settings, &input, &output, port, &api_key);
    let mut pipeline = crate::model::media::pages::process::spawn(
        &settings.prlimit,
        crate::model::media::pages::process::Tool {
            path: &settings.paddleocr,
            args: &args,
            directory: scratch.path(),
            environment: &environment,
        },
        crate::model::media::pages::process::Budget {
            memory: TOOL_MEMORY,
            output: TOOL_OUTPUT,
            seconds: settings.unit_seconds,
        },
    )?;
    pipeline.wait_status(
        settings.unit_seconds.saturating_sub(STARTUP_SECONDS).max(1),
        Some(scratch.path()),
    )?;
    if let Some(exit) = server.poll()? {
        return Err(format!(
            "local llama-server exited during recognition ({exit}): {}",
            server.diagnostic()
        ));
    }
    crate::model::media::pages::process::check_scratch(scratch.path())?;
    let raw = crate::model::media::pages::process::bounded_file(
        &output.join("page_res.json"),
        4 * 1024 * 1024,
    )?;
    super::result::parse(&raw, dimensions, page)
}

/// A loopback port that was free when asked; the server binds it next.
fn free_port() -> Result<u16, String> {
    let reservation = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .map_err(|error| error.to_string())?;
    reservation
        .local_addr()
        .map(|address| address.port())
        .map_err(|error| error.to_string())
}

/// The pinned, offline, CPU-only llama-server invocation for one recognition.
fn server_arguments(
    settings: &super::Settings,
    port: u16,
    api_key: &str,
) -> Vec<std::ffi::OsString> {
    vec![
        "--model".into(),
        settings.model.as_os_str().to_owned(),
        "--mmproj".into(),
        settings.mmproj.as_os_str().to_owned(),
        "--alias".into(),
        ALIAS.into(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string().into(),
        "--ctx-size".into(),
        "8192".into(),
        "--parallel".into(),
        "1".into(),
        "--threads".into(),
        settings.threads.to_string().into(),
        "--threads-batch".into(),
        settings.threads.to_string().into(),
        "--n-gpu-layers".into(),
        "0".into(),
        "--image-max-tokens".into(),
        "2048".into(),
        "--predict".into(),
        settings.max_tokens.to_string().into(),
        "--seed".into(),
        "42".into(),
        "--temp".into(),
        "0".into(),
        "--top-p".into(),
        "1".into(),
        "--min-p".into(),
        "0".into(),
        "--offline".into(),
        "--no-webui".into(),
        "--api-key".into(),
        api_key.into(),
    ]
}

fn pipeline_args(
    settings: &super::Settings,
    input: &std::path::Path,
    output: &std::path::Path,
    port: u16,
    api_key: &str,
) -> Vec<std::ffi::OsString> {
    vec![
        "doc_parser".into(),
        "-i".into(),
        input.as_os_str().to_owned(),
        "--pipeline_version".into(),
        "v1.6".into(),
        "--vl_rec_model_name".into(),
        "PaddleOCR-VL-1.6-0.9B".into(),
        "--vl_rec_backend".into(),
        "llama-cpp-server".into(),
        "--vl_rec_server_url".into(),
        format!("http://127.0.0.1:{port}").into(),
        "--vl_rec_api_model_name".into(),
        ALIAS.into(),
        "--vl_rec_max_concurrency".into(),
        "1".into(),
        "--vl_rec_api_key".into(),
        api_key.into(),
        "--layout_detection_model_name".into(),
        "PP-DocLayoutV3".into(),
        "--layout_detection_model_dir".into(),
        settings.layout_model.as_os_str().to_owned(),
        "--doc_orientation_classify_model_name".into(),
        "PP-LCNet_x1_0_doc_ori".into(),
        "--doc_orientation_classify_model_dir".into(),
        settings.orientation_model.as_os_str().to_owned(),
        "--use_doc_orientation_classify".into(),
        "True".into(),
        "--use_doc_unwarping".into(),
        "False".into(),
        "--use_layout_detection".into(),
        "True".into(),
        "--use_chart_recognition".into(),
        "True".into(),
        "--use_seal_recognition".into(),
        "True".into(),
        "--use_ocr_for_image_block".into(),
        "True".into(),
        "--format_block_content".into(),
        "False".into(),
        "--merge_layout_blocks".into(),
        "False".into(),
        "--layout_shape_mode".into(),
        "rect".into(),
        "--use_queues".into(),
        "False".into(),
        "--temperature".into(),
        "0".into(),
        "--max_new_tokens".into(),
        settings.max_tokens.to_string().into(),
        "--top_p".into(),
        "1".into(),
        "--device".into(),
        "cpu".into(),
        "--cpu_threads".into(),
        settings.threads.to_string().into(),
        "--save_path".into(),
        output.as_os_str().to_owned(),
    ]
}

fn environment(
    settings: &super::Settings,
    directory: &std::path::Path,
) -> Result<Vec<(String, String)>, String> {
    let cache = directory.join("paddlex");
    let mut environment = vec![
        (
            "PADDLE_PDX_CACHE_HOME".to_owned(),
            cache.to_string_lossy().into_owned(),
        ),
        (
            "PADDLE_PDX_DISABLE_MODEL_SOURCE_CHECK".to_owned(),
            "True".to_owned(),
        ),
        ("HF_HUB_OFFLINE".to_owned(), "1".to_owned()),
        ("TRANSFORMERS_OFFLINE".to_owned(), "1".to_owned()),
        ("OMP_NUM_THREADS".to_owned(), settings.threads.to_string()),
        (
            "OPENBLAS_NUM_THREADS".to_owned(),
            settings.threads.to_string(),
        ),
    ];
    if !settings.library_path.is_empty() {
        let joined =
            std::env::join_paths(&settings.library_path).map_err(|error| error.to_string())?;
        environment.push((
            "LD_LIBRARY_PATH".to_owned(),
            joined
                .into_string()
                .map_err(|_| "native library paths must be UTF-8")?,
        ));
    }
    Ok(environment)
}

#[allow(unknown_lints, ambient_clock)]
fn wait_ready(
    server: &mut crate::model::media::pages::process::Child,
    port: u16,
) -> Result<(), String> {
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(STARTUP_SECONDS) {
        if let Some(exit) = server.poll()? {
            return Err(format!(
                "local llama-server failed ({exit}): {}",
                server.diagnostic()
            ));
        }
        let address = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port));
        if answers_health(&address)? && server.poll()?.is_none() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err(format!(
        "local llama-server did not become ready in {STARTUP_SECONDS} seconds: {}",
        server.diagnostic()
    ))
}

/// One bounded `GET /health` probe. A refused, failed or non-200 reply means
/// the server is not ready yet.
fn answers_health(address: &std::net::SocketAddr) -> Result<bool, String> {
    use std::io::{Read as _, Write as _};
    let probe = std::time::Duration::from_millis(100);
    let Ok(mut connection) = std::net::TcpStream::connect_timeout(address, probe) else {
        return Ok(false);
    };
    connection
        .set_read_timeout(Some(probe))
        .map_err(|error| error.to_string())?;
    connection
        .set_write_timeout(Some(probe))
        .map_err(|error| error.to_string())?;
    if connection
        .write_all(b"GET /health HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n")
        .is_err()
    {
        return Ok(false);
    }
    let mut response = [0_u8; 256];
    let Ok(count) = connection.read(&mut response) else {
        return Ok(false);
    };
    let response = response.get(..count).unwrap_or_default();
    Ok(response.starts_with(b"HTTP/1.1 200 ") || response.starts_with(b"HTTP/1.0 200 "))
}

fn write_png(path: &std::path::Path, decoded: mneme_doc::images::Decoded) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|error| error.to_string())?;
    let writer = LimitedWriter {
        file,
        remaining: crate::model::media::pages::MAX_PAGE_RENDER_BYTES as u64,
    };
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(writer),
        &decoded.rgba,
        decoded.width,
        decoded.height,
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|error| format!("cannot write bounded oriented page: {error}"))
}

struct LimitedWriter {
    file: std::fs::File,
    remaining: u64,
}
impl std::io::Write for LimitedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(std::io::Error::other("page PNG exceeds 64 MiB"));
        }
        let count = std::io::Write::write(&mut self.file, bytes)?;
        self.remaining -= count as u64;
        Ok(count)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        std::io::Write::flush(&mut self.file)
    }
}

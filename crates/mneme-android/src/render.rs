use std::sync::Arc;

use android_activity::AndroidApp;
use iced_winit::core::{
    Color, Event, Font, Pixels, Rectangle, mouse, renderer, time::Instant, touch, window,
};
use iced_winit::graphics::Viewport;
use iced_winit::runtime::user_interface::{self, UserInterface};
use iced_winit::{Clipboard, conversion};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::platform::android::EventLoopBuilderExtAndroid;
use winit::window::{Window, WindowId};

use crate::state::{AppState, Effect, Message};

const SHADER: &str = r#"
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[idx], 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) coord: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(tex));
    let color = textureSample(tex, samp, coord.xy / size);
    return vec4<f32>(color.rgb, 1.0);
}
"#;

struct AppData {
    window: Arc<Window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    format: wgpu::TextureFormat,
    renderer: iced::Renderer,
    clipboard: Clipboard,
    viewport: Viewport,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    bind_group_layout: wgpu::BindGroupLayout,
    pixmap: tiny_skia::Pixmap,
    mask: tiny_skia::Mask,
    upload: Vec<u8>,
    cache: user_interface::Cache,
}

impl AppData {
    fn create(event_loop: &ActiveEventLoop) -> Result<AppData, String> {
        let window = Arc::new(
            event_loop
                .create_window(Window::default_attributes().with_title("Mneme"))
                .map_err(|error| format!("create Android window: {error}"))?,
        );
        window.set_ime_allowed(true);
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);
        let viewport = Viewport::with_physical_size(
            iced_winit::core::Size::new(width, height),
            window.scale_factor() as f32,
        );
        let (surface, device, queue, format) = create_surface(&window)?;
        configure_surface(&surface, &device, format, width, height);
        let (sampler, bind_group_layout, pipeline) = create_pipeline(&device, format);
        let (texture, bind_group) =
            create_texture(&device, &bind_group_layout, &sampler, width, height);
        let pixmap = tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| "create Android render pixmap".to_owned())?;
        let mask = tiny_skia::Mask::new(width, height)
            .ok_or_else(|| "create Android render mask".to_owned())?;
        let upload = vec![0; upload_size(width, height)?];
        Ok(AppData {
            clipboard: Clipboard::connect(window.clone()),
            renderer: iced::Renderer::new(Font::default(), Pixels::from(16)),
            window,
            device,
            queue,
            surface,
            format,
            viewport,
            texture,
            bind_group,
            pipeline,
            sampler,
            bind_group_layout,
            pixmap,
            mask,
            upload,
            cache: user_interface::Cache::new(),
        })
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        self.viewport = Viewport::with_physical_size(
            iced_winit::core::Size::new(width, height),
            self.window.scale_factor() as f32,
        );
        configure_surface(&self.surface, &self.device, self.format, width, height);
        (self.texture, self.bind_group) = create_texture(
            &self.device,
            &self.bind_group_layout,
            &self.sampler,
            width,
            height,
        );
        self.pixmap = tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| "resize Android render pixmap".to_owned())?;
        self.mask = tiny_skia::Mask::new(width, height)
            .ok_or_else(|| "resize Android render mask".to_owned())?;
        self.upload.resize(upload_size(width, height)?, 0);
        Ok(())
    }
}

struct Runner {
    data: Option<AppData>,
    state: AppState,
    cursor: mouse::Cursor,
    modifiers: ModifiersState,
    gesture: Gesture,
    android_app: AndroidApp,
    ink_bridge_enabled: bool,
    ink_failed_session: Option<String>,
    ink_validated: Instant,
    started_at: Instant,
    next_media_poll: Instant,
}

/// Logical pixels a finger moves before a touch is a drag rather than a tap.
const DRAG_THRESHOLD: f32 = 10.0;

/// One touch turned into pointer events: a tap presses and releases where it
/// started, and a drag cancels that press and scrolls what is under the
/// finger by the distance it moves.
#[derive(Default)]
struct Gesture {
    start: Option<iced_winit::core::Point>,
    last: iced_winit::core::Point,
    is_dragging: bool,
}

impl Gesture {
    fn events(&mut self, event: touch::Event, cursor: &mut mouse::Cursor) -> Vec<Event> {
        match event {
            touch::Event::FingerPressed { position, .. } => {
                *self = Gesture {
                    start: Some(position),
                    last: position,
                    is_dragging: false,
                };
                *cursor = mouse::Cursor::Available(position);
                vec![
                    Event::Mouse(mouse::Event::CursorMoved { position }),
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                ]
            }
            touch::Event::FingerMoved { position, .. } => self.moved(position, cursor),
            touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. } => {
                let was_dragging = self.is_dragging;
                *self = Gesture::default();
                if was_dragging {
                    Vec::new()
                } else {
                    vec![Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))]
                }
            }
        }
    }

    fn moved(
        &mut self,
        position: iced_winit::core::Point,
        cursor: &mut mouse::Cursor,
    ) -> Vec<Event> {
        let Some(start) = self.start else {
            return Vec::new();
        };
        if !self.is_dragging {
            if start.distance(position) < DRAG_THRESHOLD {
                return Vec::new();
            }
            // Release the press away from every widget, so nothing clicks.
            self.is_dragging = true;
            self.last = position;
            *cursor = mouse::Cursor::Unavailable;
            return vec![Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))];
        }
        let delta = position - self.last;
        self.last = position;
        *cursor = mouse::Cursor::Available(position);
        vec![
            Event::Mouse(mouse::Event::CursorMoved { position }),
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels {
                    x: delta.x,
                    y: delta.y,
                },
            }),
        ]
    }
}

impl Runner {
    fn new(state: AppState, android_app: AndroidApp) -> Runner {
        Runner {
            data: None,
            state,
            cursor: mouse::Cursor::Unavailable,
            modifiers: ModifiersState::default(),
            gesture: Gesture::default(),
            android_app,
            ink_bridge_enabled: false,
            ink_failed_session: None,
            ink_validated: Instant::now(),
            started_at: Instant::now(),
            next_media_poll: Instant::now() + std::time::Duration::from_millis(250),
        }
    }

    fn input_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        if is_system_back(&event) {
            if self.state.is_root_route() {
                event_loop.exit();
            } else {
                let effect = self.state.update(Message::Back);
                apply_effect(&mut self.state, &self.android_app, effect);
                if let Some(data) = &self.data {
                    data.window.request_redraw();
                }
            }
            return;
        }
        let Runner {
            data,
            state,
            cursor,
            modifiers,
            gesture,
            started_at,
            android_app,
            ..
        } = self;
        let Some(data) = data.as_mut() else {
            return;
        };
        let mut events = Vec::new();
        if let WindowEvent::ModifiersChanged(changed) = &event {
            *modifiers = changed.state();
        }
        let scale_factor = data.window.scale_factor() as f32;
        let time_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        match conversion::window_event(event, scale_factor, *modifiers) {
            Some(Event::Touch(touch_event)) if state.route_touch(&touch_event, time_ms) => {
                *gesture = Gesture::default();
                *cursor = match &touch_event {
                    touch::Event::FingerPressed { position, .. }
                    | touch::Event::FingerMoved { position, .. }
                    | touch::Event::FingerLifted { position, .. } => mouse::Cursor::Available(*position),
                    touch::Event::FingerLost { .. } => mouse::Cursor::Unavailable,
                };
                events.push(Event::Touch(touch_event));
            }
            Some(Event::Touch(touch_event)) => events.extend(gesture.events(touch_event, cursor)),
            Some(other) => events.push(other),
            None => {}
        }
        if events.is_empty() {
            return;
        }
        let mut interface = UserInterface::build(
            state.view(),
            data.viewport.logical_size(),
            std::mem::take(&mut data.cache),
            &mut data.renderer,
        );
        let mut messages = Vec::new();
        let _ = interface.update(
            &events,
            *cursor,
            &mut data.renderer,
            &mut data.clipboard,
            &mut messages,
        );
        data.cache = interface.into_cache();
        for message in messages {
            let effect = state.update(message);
            apply_effect(state, android_app, effect);
        }
        data.window.request_redraw();
    }

    fn draw(&mut self) -> Result<(), String> {
        let Some(data) = &mut self.data else {
            return Ok(());
        };
        let frame = data
            .surface
            .get_current_texture()
            .map_err(|error| format!("acquire Android surface frame: {error:?}"))?;
        let frame_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        draw_iced(&self.state, data, self.cursor);
        upload_pixmap(
            &data.queue,
            &data.texture,
            data.pixmap.data(),
            &mut data.upload,
            data.viewport.physical_size().width,
            data.viewport.physical_size().height,
        )?;
        blit(data, &frame_view);
        frame.present();
        Ok(())
    }
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let effect = self.state.update(Message::Resumed);
        apply_effect(&mut self.state, &self.android_app, effect);
        if self.data.is_some() {
            if let Some(data) = &self.data {
                data.window.request_redraw();
            }
            return;
        }
        match AppData::create(event_loop) {
            Ok(data) => {
                data.window.request_redraw();
                self.ink_validated = Instant::now();
                self.next_media_poll = Instant::now() + std::time::Duration::from_millis(250);
                event_loop.set_control_flow(ControlFlow::WaitUntil(std::time::Instant::now() + std::time::Duration::from_millis(250)));
                self.data = Some(data);
            }
            Err(error) => {
                log::error!("Mneme Android renderer setup failed: {error}");
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::Resized(size) => self.resize(event_loop, size.width, size.height),
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            WindowEvent::CloseRequested => event_loop.exit(),
            event => self.input_event(event_loop, event),
        }
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, _cause: StartCause) {
        let now = Instant::now();
        if self.state.ink_surface().is_some() && self.ink_validated.elapsed() >= std::time::Duration::from_secs(2) {
            self.state.revalidate_ink();
            self.ink_validated = now;
        }
        match self.state.ink_surface() {
            Some((key, bounds)) if self.data.is_some() && self.ink_failed_session.as_ref() != Some(&key) => {
                let Some(data) = self.data.as_ref() else { return; };
                self.ink_bridge_enabled = true;
                match crate::ink_bridge::poll(&self.android_app, Some((key, bounds)), data.window.scale_factor() as f32)
                    .and_then(|json| self.state.ink_packets(&json)) {
                    Ok(true) => data.window.request_redraw(),
                    Ok(false) => {}
                    Err(error) => {
                        self.state.ink_input_failed(&error);
                        self.ink_failed_session = self.state.ink_surface().map(|(session, _)| session);
                        log::error!("Mneme ink: {error}");
                        data.window.request_redraw();
                    }
                }
            }
            None => {
                if self.ink_bridge_enabled {
                    if let Err(error) = crate::ink_bridge::poll(&self.android_app, None, 1.0) {
                        log::error!("Mneme ink bridge disable: {error}");
                    }
                }
                self.ink_bridge_enabled = false;
                self.ink_failed_session = None;
            }
            _ => {}
        }
        if self.data.is_some() && now >= self.next_media_poll {
            self.next_media_poll = now + std::time::Duration::from_millis(250);
            let effect = match crate::platform::media_poll(&self.android_app) {
                Ok(events) => self.state.update(Message::NativeEvents(events)),
                Err(error) => self.state.update(Message::PlatformFailed(error)),
            };
            apply_effect(&mut self.state, &self.android_app, effect);
            let effect = self.state.update(Message::Tick);
            apply_effect(&mut self.state, &self.android_app, effect);
            if let Some(data) = &self.data { data.window.request_redraw(); }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.data.is_none() {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        let media_deadline = self.next_media_poll;
        let deadline = if self.state.ink_surface().is_some() {
            let ink_deadline = Instant::now() + std::time::Duration::from_millis(16);
            if ink_deadline < media_deadline { ink_deadline } else { media_deadline }
        } else {
            media_deadline
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.state.suspend_ink();
        if let Err(error) = crate::ink_bridge::poll(&self.android_app, None, 1.0) {
            log::error!("Mneme ink suspend: {error}");
        }
        self.ink_bridge_enabled = false;
        self.ink_failed_session = None;
        let effect = self.state.update(Message::Suspended);
        apply_effect(&mut self.state, &self.android_app, effect);
        self.data = None;
        self.gesture = Gesture::default();
        self.cursor = mouse::Cursor::Unavailable;
        self.next_media_poll = Instant::now() + std::time::Duration::from_millis(250);
    }
}

impl Runner {
    fn resize(&mut self, event_loop: &ActiveEventLoop, width: u32, height: u32) {
        self.state.suspend_ink();
        let Some(data) = &mut self.data else {
            return;
        };
        if let Err(error) = data.resize(width, height) {
            log::error!("Mneme Android renderer resize failed: {error}");
            event_loop.exit();
        }
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.draw() {
            log::error!("Mneme Android frame failed: {error}");
            event_loop.exit();
        }
    }
}

pub(crate) fn run(android_app: AndroidApp) -> Result<(), String> {
    let state = AppState::open(&android_app);
    let event_loop = EventLoop::with_user_event()
        .with_android_app(android_app.clone())
        .build()
        .map_err(|error| format!("create Android event loop: {error}"))?;
    event_loop
        .run_app(&mut Runner::new(state, android_app))
        .map_err(|error| format!("run Android event loop: {error}"))
}

fn apply_effect(state: &mut AppState, android_app: &AndroidApp, effect: Effect) {
    match effect {
        Effect::None => {},
        Effect::OpenAllFilesSettings => if let Err(error) = crate::platform::open_all_files_access(android_app) {
            state.update(Message::StorageSettingsFailed(error));
        },
        Effect::NativeMedia(requests) => for request in requests {
            if let Err(error) = crate::platform::media_request(android_app, &request) {
                state.update(Message::PlatformFailed(error));
            }
        },
    }
}


fn is_system_back(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::KeyboardInput { event, .. }
            if event.state == ElementState::Pressed
                && matches!(
                    event.logical_key,
                    Key::Named(NamedKey::BrowserBack | NamedKey::Escape)
                )
    )
}

fn create_surface(
    window: &Arc<Window>,
) -> Result<
    (
        wgpu::Surface<'static>,
        wgpu::Device,
        wgpu::Queue,
        wgpu::TextureFormat,
    ),
    String,
> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
        ..Default::default()
    });
    let surface = instance
        .create_surface(window.clone())
        .map_err(|error| format!("create Android GPU surface: {error}"))?;
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: Some(&surface),
        force_fallback_adapter: false,
    }))
    .map_err(|error| format!("request Android GPU adapter: {error}"))?;
    let format = surface_format(&surface, &adapter)?;
    let (device, queue) = request_device(&adapter)?;
    Ok((surface, device, queue, format))
}

fn surface_format(
    surface: &wgpu::Surface<'_>,
    adapter: &wgpu::Adapter,
) -> Result<wgpu::TextureFormat, String> {
    let formats = surface.get_capabilities(adapter).formats;
    formats
        .iter()
        .copied()
        .find(wgpu::TextureFormat::is_srgb)
        .or_else(|| formats.first().copied())
        .ok_or_else(|| "Android GPU surface exposes no formats".to_owned())
}

fn request_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), String> {
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("mneme-android"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
    }))
    .map_err(|error| format!("create Android GPU device: {error}"))
}

fn configure_surface(
    surface: &wgpu::Surface<'_>,
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) {
    surface.configure(
        device,
        &wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        },
    );
}

fn create_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
) -> (wgpu::Sampler, wgpu::BindGroupLayout, wgpu::RenderPipeline) {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mneme-android-blit"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("mneme-android-sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let layout = create_bind_group_layout(device);
    let pipeline = create_render_pipeline(device, &shader, &layout, format);
    (sampler, layout, pipeline)
}

fn create_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("mneme-android-bind-group-layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

fn create_render_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("mneme-android-pipeline-layout"),
        bind_group_layouts: &[layout],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mneme-android-blit-pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

fn create_texture(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::BindGroup) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mneme-android-target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let bind_group = create_bind_group(device, layout, sampler, &texture);
    (texture, bind_group)
}

fn create_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    texture: &wgpu::Texture,
) -> wgpu::BindGroup {
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mneme-android-bind-group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn draw_iced(state: &AppState, data: &mut AppData, cursor: mouse::Cursor) {
    let mut interface = UserInterface::build(
        state.view(),
        data.viewport.logical_size(),
        std::mem::take(&mut data.cache),
        &mut data.renderer,
    );
    let theme = design_theme();
    let mut messages = Vec::new();
    let (update_state, _) = interface.update(
        &[iced_winit::core::Event::Window(
            window::Event::RedrawRequested(Instant::now()),
        )],
        cursor,
        &mut data.renderer,
        &mut data.clipboard,
        &mut messages,
    );
    if let user_interface::State::Updated {
        mouse_interaction, ..
    } = update_state
        && let Some(icon) = conversion::mouse_interaction(mouse_interaction)
    {
        data.window.set_cursor(icon);
        data.window.set_cursor_visible(true);
    }
    interface.draw(
        &mut data.renderer,
        &theme,
        &renderer::Style {
            text_color: theme.palette().text,
        },
        cursor,
    );
    data.cache = interface.into_cache();
    let logical = data.viewport.logical_size();
    let mut pixels = data.pixmap.as_mut();
    data.renderer.draw(
        &mut pixels,
        &mut data.mask,
        &data.viewport,
        &[Rectangle::with_size(logical)],
        Color::BLACK,
    );
}

fn design_theme() -> iced::Theme {
    mneme_desktop::design::theme(mneme_desktop::design::ThemeMode::Dark)
}

fn upload_size(width: u32, height: u32) -> Result<usize, String> {
    let row = usize::try_from(width)
        .ok()
        .and_then(|width| width.checked_mul(4))
        .ok_or_else(|| "Android surface row size overflow".to_owned())?;
    let padded = row
        .checked_add(255)
        .map(|bytes| bytes & !255)
        .ok_or_else(|| "Android padded row size overflow".to_owned())?;
    padded
        .checked_mul(
            usize::try_from(height)
                .map_err(|_| "Android surface height is too large".to_owned())?,
        )
        .ok_or_else(|| "Android upload buffer size overflow".to_owned())
}

fn upload_pixmap(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    data: &[u8],
    upload: &mut Vec<u8>,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let unpadded = usize::try_from(width)
        .ok()
        .and_then(|width| width.checked_mul(4))
        .ok_or_else(|| "Android source row size overflow".to_owned())?;
    let padded = unpadded
        .checked_add(255)
        .map(|bytes| bytes & !255)
        .ok_or_else(|| "Android target row size overflow".to_owned())?;
    let required = upload_size(width, height)?;
    if upload.len() != required {
        upload.resize(required, 0);
    }
    for (source, target) in data
        .chunks_exact(unpadded)
        .zip(upload.chunks_exact_mut(padded))
    {
        target[..unpadded].copy_from_slice(source);
        target[unpadded..].fill(0);
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        upload,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(
                u32::try_from(padded).map_err(|_| "Android padded row is too large".to_owned())?,
            ),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    Ok(())
}

fn blit(data: &AppData, frame_view: &wgpu::TextureView) {
    let mut encoder = data
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("mneme-android-encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mneme-android-blit-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: frame_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&data.pipeline);
        pass.set_bind_group(0, &data.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
    data.queue.submit([encoder.finish()]);
}

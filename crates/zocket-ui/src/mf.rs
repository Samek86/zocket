//! In-app video playback through Windows Media Foundation.
//!
//! The engine is `IMFMediaEngine` in windowless mode: it gets a Direct3D 11
//! device (through an `IMFDXGIDeviceManager`) and a BGRA output format
//! instead of a window handle, decodes audio+video in sync, and hands each
//! due frame over with `OnVideoStreamTick` + `TransferVideoFrame` into our
//! own texture. The texture is copied to a staging texture, mapped, and
//! converted BGRA -> RGBA for Slint's `SharedPixelBuffer`.
//!
//! All COM objects live on one worker thread per player; the UI thread only
//! exchanges commands and snapshots through channels, so a slow UI drops
//! frames instead of stalling the decoder. Codec/container failures surface
//! as `Snapshot::error`, and the caller falls back to the default external
//! player. On non-Windows every entry point reports unsupported and the
//! caller keeps the old external-player/ffmpeg behaviour.

use std::path::{Path, PathBuf};

/// One decoded video frame, RGBA8 row-major top-down, alpha 255.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Point-in-time player state. `frame` is the newest frame since the last
/// snapshot (taken, so each frame is delivered once).
pub struct Snapshot {
    pub frame: Option<Frame>,
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    pub ended: bool,
    pub error: Option<String>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Snapshot {
            frame: None,
            position: 0.0,
            duration: 0.0,
            playing: false,
            ended: false,
            error: None,
        }
    }
}

/// Whether in-app playback exists on this platform.
pub fn supported() -> bool {
    cfg!(windows)
}

/// An in-app video session. Dropping it shuts the engine down.
pub struct Player {
    inner: imp::Inner,
}

impl Player {
    /// Open `path` and start playing at `volume` (0.0..=1.0). Returns Err
    /// only for immediate setup failure; an unsupported codec loads far
    /// enough to fail asynchronously and is reported via `snapshot`.
    /// Blocks briefly while the worker creates the engine, so call it from
    /// a background thread.
    pub fn open(path: PathBuf, volume: f64) -> Result<Player, String> {
        imp::Inner::open(path, volume).map(|inner| Player { inner })
    }

    pub fn play(&self) {
        self.inner.play();
    }

    pub fn pause(&self) {
        self.inner.pause();
    }

    pub fn seek(&self, seconds: f64) {
        self.inner.seek(seconds);
    }

    pub fn set_volume(&self, volume: f64) {
        self.inner.set_volume(volume);
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner.snapshot()
    }

    pub fn stop(self) {
        self.inner.stop();
    }
}

/// First frame of a video via Media Foundation, fit within 480x270.
/// Blocks up to ~6s; call from a background thread only.
pub fn poster(path: &Path) -> Option<Frame> {
    imp::poster(path)
}

#[cfg(not(windows))]
mod imp {
    use super::{Frame, Snapshot};
    use std::path::{Path, PathBuf};

    pub struct Inner;

    impl Inner {
        pub fn open(_path: PathBuf, _volume: f64) -> Result<Inner, String> {
            Err("in-app video playback is Windows-only".into())
        }
        pub fn play(&self) {}
        pub fn pause(&self) {}
        pub fn seek(&self, _seconds: f64) {}
        pub fn set_volume(&self, _volume: f64) {}
        pub fn snapshot(&self) -> Snapshot {
            Snapshot::default()
        }
        pub fn stop(self) {}
    }

    pub fn poster(_path: &Path) -> Option<Frame> {
        None
    }
}

#[cfg(windows)]
mod imp {
    use super::{Frame, Snapshot};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use windows::core::{IUnknown, Interface, BSTR};
    use windows::Win32::Foundation::{HMODULE, RECT};
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
    use windows::Win32::Media::MediaFoundation::{
        CLSID_MFMediaEngineClassFactory, IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory,
        IMFMediaEngineNotify, IMFMediaEngineNotify_Impl, MFCreateAttributes,
        MFCreateDXGIDeviceManager, MFShutdown, MFStartup, MFVideoNormalizedRect, MFARGB,
        MFSTARTUP_FULL, MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_DXGI_MANAGER,
        MF_MEDIA_ENGINE_EVENT_CANPLAY, MF_MEDIA_ENGINE_EVENT_ENDED, MF_MEDIA_ENGINE_EVENT_ERROR,
        MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY, MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA,
        MF_MEDIA_ENGINE_EVENT_PAUSE, MF_MEDIA_ENGINE_EVENT_PLAYING,
        MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_VERSION,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };

    /// Frames are capped to the inline box (480x270 at 2x for HiDPI);
    /// `TransferVideoFrame` scales, so 4K sources never reach the CPU at
    /// full size.
    const MAX_FRAME_W: u32 = 960;
    const MAX_FRAME_H: u32 = 540;
    const POSTER_W: u32 = 480;
    const POSTER_H: u32 = 270;
    /// A container Media Foundation cannot demux usually errors at once;
    /// this is the backstop that still reaches the external fallback.
    const LOAD_TIMEOUT: Duration = Duration::from_secs(10);

    enum Cmd {
        Play,
        Pause,
        Seek(f64),
        Volume(f64),
        Stop,
    }

    #[derive(Default)]
    struct Shared {
        frame: Option<Frame>,
        position: f64,
        duration: f64,
        playing: bool,
        ended: bool,
        error: Option<String>,
        // Set by the notify callback on a Media Foundation thread.
        ready: bool,
        error_event: bool,
    }

    pub struct Inner {
        cmd: Sender<Cmd>,
        shared: Arc<Mutex<Shared>>,
        join: Option<std::thread::JoinHandle<()>>,
    }

    impl Inner {
        pub fn open(path: PathBuf, volume: f64) -> Result<Inner, String> {
            let (cmd_tx, cmd_rx) = channel::<Cmd>();
            let (init_tx, init_rx) = channel::<Result<(), String>>();
            let shared = Arc::new(Mutex::new(Shared::default()));
            let worker_shared = shared.clone();
            let join = std::thread::Builder::new()
                .name("zocket-mf-video".into())
                .spawn(move || worker(path, volume, cmd_rx, init_tx, worker_shared))
                .map_err(|err| err.to_string())?;
            // Engine creation is synchronous enough that a failure here
            // (no D3D device, MF missing) can still fall back cleanly.
            match init_rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Ok(())) => Ok(Inner {
                    cmd: cmd_tx,
                    shared,
                    join: Some(join),
                }),
                Ok(Err(err)) => {
                    let _ = join.join();
                    Err(err)
                }
                Err(_) => Err("Media Foundation did not start".into()),
            }
        }

        pub fn play(&self) {
            let _ = self.cmd.send(Cmd::Play);
        }

        pub fn pause(&self) {
            let _ = self.cmd.send(Cmd::Pause);
        }

        pub fn seek(&self, seconds: f64) {
            let _ = self.cmd.send(Cmd::Seek(seconds.max(0.0)));
        }

        pub fn set_volume(&self, volume: f64) {
            let _ = self.cmd.send(Cmd::Volume(volume.clamp(0.0, 1.0)));
        }

        pub fn snapshot(&self) -> Snapshot {
            let mut shared = self.shared.lock().unwrap_or_else(|err| err.into_inner());
            Snapshot {
                frame: shared.frame.take(),
                position: shared.position,
                duration: shared.duration,
                playing: shared.playing,
                ended: shared.ended,
                error: shared.error.clone(),
            }
        }

        pub fn stop(mut self) {
            self.shutdown();
        }

        fn shutdown(&mut self) {
            let _ = self.cmd.send(Cmd::Stop);
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    impl Drop for Inner {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    /// `IMFMediaEngineNotify`: events arrive on a Media Foundation thread,
    /// so this only records flags; the worker thread reads engine state.
    #[windows::core::implement(IMFMediaEngineNotify)]
    struct Notify {
        shared: Arc<Mutex<Shared>>,
    }

    impl IMFMediaEngineNotify_Impl for Notify_Impl {
        fn EventNotify(
            &self,
            event: u32,
            _param1: usize,
            _param2: u32,
        ) -> windows::core::Result<()> {
            let mut shared = self.shared.lock().unwrap_or_else(|err| err.into_inner());
            if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
                shared.error_event = true;
            } else if event == MF_MEDIA_ENGINE_EVENT_ENDED.0 as u32 {
                shared.ended = true;
                shared.playing = false;
            } else if event == MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA.0 as u32
                || event == MF_MEDIA_ENGINE_EVENT_CANPLAY.0 as u32
                || event == MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY.0 as u32
            {
                shared.ready = true;
            } else if event == MF_MEDIA_ENGINE_EVENT_PLAYING.0 as u32 {
                shared.playing = true;
            } else if event == MF_MEDIA_ENGINE_EVENT_PAUSE.0 as u32 {
                shared.playing = false;
            }
            Ok(())
        }
    }

    /// The engine plus the D3D11 objects its frames land in. Owned by one
    /// thread; COM is initialized there and torn down on drop.
    struct Engine {
        // ManuallyDrop so Drop releases every COM interface before
        // MFShutdown/CoUninitialize on this thread.
        engine: std::mem::ManuallyDrop<IMFMediaEngine>,
        device: std::mem::ManuallyDrop<ID3D11Device>,
        context: std::mem::ManuallyDrop<ID3D11DeviceContext>,
        // Kept alive for the engine's lifetime.
        _manager:
            std::mem::ManuallyDrop<windows::Win32::Media::MediaFoundation::IMFDXGIDeviceManager>,
        _notify: std::mem::ManuallyDrop<IMFMediaEngineNotify>,
        target: Option<(u32, u32, ID3D11Texture2D, ID3D11Texture2D)>,
        com: bool,
        mf: bool,
    }

    impl Engine {
        fn create(shared: Arc<Mutex<Shared>>) -> Result<Engine, String> {
            unsafe {
                // S_FALSE (already initialized) and RPC_E_CHANGED_MODE both
                // leave a usable apartment for in-proc MF objects.
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                let com = hr.is_ok();
                MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|err| {
                    if com {
                        CoUninitialize();
                    }
                    format!("MFStartup failed: {err}")
                })?;
                match Self::create_inner(shared) {
                    Ok(mut engine) => {
                        engine.com = com;
                        engine.mf = true;
                        Ok(engine)
                    }
                    Err(err) => {
                        let _ = MFShutdown();
                        if com {
                            CoUninitialize();
                        }
                        Err(err)
                    }
                }
            }
        }

        unsafe fn create_inner(shared: Arc<Mutex<Shared>>) -> Result<Engine, String> {
            let (device, context) = create_device()?;
            // The engine renders on its own threads through this device.
            if let Ok(multithread) = context.cast::<ID3D11Multithread>() {
                let _ = multithread.SetMultithreadProtected(true);
            }
            let mut token = 0u32;
            let mut manager = None;
            MFCreateDXGIDeviceManager(&mut token, &mut manager)
                .map_err(|err| format!("MFCreateDXGIDeviceManager failed: {err}"))?;
            let manager = manager.ok_or("MFCreateDXGIDeviceManager returned no manager")?;
            manager
                .ResetDevice(&device, token)
                .map_err(|err| format!("ResetDevice failed: {err}"))?;

            let notify: IMFMediaEngineNotify = Notify { shared }.into();
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 3)
                .map_err(|err| format!("MFCreateAttributes failed: {err}"))?;
            let attrs = attrs.ok_or("MFCreateAttributes returned no attributes")?;
            attrs
                .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)
                .map_err(|err| err.to_string())?;
            // Windowless mode: DXGI manager + output format, no HWND.
            attrs
                .SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)
                .map_err(|err| err.to_string())?;
            attrs
                .SetUINT32(
                    &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
                    DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
                )
                .map_err(|err| err.to_string())?;

            let factory: IMFMediaEngineClassFactory = CoCreateInstance(
                &CLSID_MFMediaEngineClassFactory,
                None::<&IUnknown>,
                CLSCTX_INPROC_SERVER,
            )
            .map_err(|err| format!("MFMediaEngineClassFactory unavailable: {err}"))?;
            let engine = factory
                .CreateInstance(0, &attrs)
                .map_err(|err| format!("IMFMediaEngine creation failed: {err}"))?;
            Ok(Engine {
                engine: std::mem::ManuallyDrop::new(engine),
                device: std::mem::ManuallyDrop::new(device),
                context: std::mem::ManuallyDrop::new(context),
                _manager: std::mem::ManuallyDrop::new(manager),
                _notify: std::mem::ManuallyDrop::new(notify),
                target: None,
                com: false,
                mf: false,
            })
        }

        unsafe fn load(&self, path: &Path) -> Result<(), String> {
            self.engine
                .SetSource(&BSTR::from(file_url(path)))
                .map_err(|err| format!("SetSource failed: {err}"))?;
            self.engine
                .Load()
                .map_err(|err| format!("Load failed: {err}"))
        }

        /// Grab the current frame if one is due (or `force` after a seek /
        /// for the poster). Returns the frame when one was transferred.
        unsafe fn grab(&mut self, max_w: u32, max_h: u32, force: bool) -> Option<Frame> {
            if self.engine.OnVideoStreamTick().is_err() && !force {
                return None;
            }
            let (mut native_w, mut native_h) = (0u32, 0u32);
            self.engine
                .GetNativeVideoSize(Some(&mut native_w), Some(&mut native_h))
                .ok()?;
            if native_w == 0 || native_h == 0 {
                return None;
            }
            let (w, h) = fit(native_w, native_h, max_w, max_h);
            if self.target.as_ref().map(|t| (t.0, t.1)) != Some((w, h)) {
                self.target = Some((w, h, self.texture(w, h, false)?, self.texture(w, h, true)?));
            }
            let (_, _, render, staging) = self.target.as_ref().unwrap();
            let src = MFVideoNormalizedRect {
                left: 0.0,
                top: 0.0,
                right: 1.0,
                bottom: 1.0,
            };
            let dst = RECT {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            };
            let border = MFARGB {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbAlpha: 255,
            };
            self.engine
                .TransferVideoFrame(render, Some(&src), &dst, Some(&border))
                .ok()?;
            self.context.CopyResource(staging, render);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .ok()?;
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            let pitch = mapped.RowPitch as usize;
            let row_bytes = (w * 4) as usize;
            for y in 0..h as usize {
                let src_row = std::slice::from_raw_parts(
                    (mapped.pData as *const u8).add(y * pitch),
                    row_bytes,
                );
                let dst_row = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                for (src_px, dst_px) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
                    dst_px[0] = src_px[2];
                    dst_px[1] = src_px[1];
                    dst_px[2] = src_px[0];
                    dst_px[3] = 255;
                }
            }
            self.context.Unmap(staging, 0);
            Some(Frame {
                width: w,
                height: h,
                rgba,
            })
        }

        unsafe fn texture(&self, w: u32, h: u32, staging: bool) -> Option<ID3D11Texture2D> {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: if staging {
                    D3D11_USAGE_STAGING
                } else {
                    D3D11_USAGE_DEFAULT
                },
                BindFlags: if staging {
                    0
                } else {
                    (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32
                },
                CPUAccessFlags: if staging {
                    D3D11_CPU_ACCESS_READ.0 as u32
                } else {
                    0
                },
                MiscFlags: 0,
            };
            let mut texture = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut texture))
                .ok()?;
            texture
        }
    }

    impl Drop for Engine {
        fn drop(&mut self) {
            unsafe {
                let _ = self.engine.Shutdown();
                self.target = None;
                std::mem::ManuallyDrop::drop(&mut self.engine);
                std::mem::ManuallyDrop::drop(&mut self._notify);
                std::mem::ManuallyDrop::drop(&mut self._manager);
                std::mem::ManuallyDrop::drop(&mut self.context);
                std::mem::ManuallyDrop::drop(&mut self.device);
                if self.mf {
                    let _ = MFShutdown();
                }
                if self.com {
                    CoUninitialize();
                }
            }
        }
    }

    unsafe fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext), String> {
        // WARP fallback keeps playback (and posters) working on machines
        // without a usable GPU/driver.
        for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            let mut device = None;
            let mut context = None;
            let result = D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            );
            if result.is_ok() {
                if let (Some(device), Some(context)) = (device, context) {
                    return Ok((device, context));
                }
            }
        }
        Err("Direct3D 11 device creation failed".into())
    }

    fn worker(
        path: PathBuf,
        volume: f64,
        cmd_rx: Receiver<Cmd>,
        init_tx: Sender<Result<(), String>>,
        shared: Arc<Mutex<Shared>>,
    ) {
        let mut engine = match Engine::create(shared.clone()) {
            Ok(engine) => engine,
            Err(err) => {
                let _ = init_tx.send(Err(err));
                return;
            }
        };
        let started = unsafe {
            let _ = engine.engine.SetVolume(volume.clamp(0.0, 1.0));
            engine.load(&path)
        };
        if let Err(err) = started {
            let _ = init_tx.send(Err(err));
            return;
        }
        let _ = init_tx.send(Ok(()));

        let load_deadline = Instant::now() + LOAD_TIMEOUT;
        let mut want_playing = true;
        let mut play_retried = false;
        let mut seek_frame = false;
        let mut last_force = Instant::now() - Duration::from_millis(200);
        unsafe {
            let _ = engine.engine.Play();
        }
        loop {
            match cmd_rx.recv_timeout(Duration::from_millis(8)) {
                Ok(Cmd::Play) => {
                    want_playing = true;
                    shared.lock().unwrap_or_else(|err| err.into_inner()).ended = false;
                    unsafe {
                        let _ = engine.engine.Play();
                    }
                }
                Ok(Cmd::Pause) => {
                    want_playing = false;
                    unsafe {
                        let _ = engine.engine.Pause();
                    }
                }
                Ok(Cmd::Seek(seconds)) => {
                    seek_frame = true;
                    shared.lock().unwrap_or_else(|err| err.into_inner()).ended = false;
                    unsafe {
                        let _ = engine.engine.SetCurrentTime(seconds);
                    }
                }
                Ok(Cmd::Volume(volume)) => unsafe {
                    let _ = engine.engine.SetVolume(volume);
                },
                Ok(Cmd::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }

            let (ready, error_event, ended) = {
                let shared = shared.lock().unwrap_or_else(|err| err.into_inner());
                (shared.ready, shared.error_event, shared.ended)
            };
            if error_event {
                let message = unsafe { engine_error(&engine.engine) };
                let mut shared = shared.lock().unwrap_or_else(|err| err.into_inner());
                if shared.error.is_none() {
                    shared.error = Some(message);
                    shared.playing = false;
                }
                // Keep draining commands so Stop still lands promptly;
                // the caller falls back to the external player.
                continue;
            }
            if !ready && Instant::now() > load_deadline {
                let mut shared = shared.lock().unwrap_or_else(|err| err.into_inner());
                if shared.error.is_none() {
                    shared.error = Some("video did not load (unsupported format?)".into());
                    shared.playing = false;
                }
                continue;
            }
            // Play() before metadata can be dropped by the engine; retry
            // once when the stream reports ready.
            if ready && want_playing && !play_retried {
                play_retried = true;
                unsafe {
                    if engine.engine.IsPaused().as_bool() && !ended {
                        let _ = engine.engine.Play();
                    }
                }
            }

            // While paused, a seek still owes the UI one frame; force the
            // transfer at most every 100ms (it can fail mid-seek).
            let force = seek_frame && last_force.elapsed() >= Duration::from_millis(100);
            if want_playing || force {
                let frame = unsafe { engine.grab(MAX_FRAME_W, MAX_FRAME_H, force) };
                if let Some(frame) = frame {
                    seek_frame = false;
                    last_force = Instant::now();
                    shared.lock().unwrap_or_else(|err| err.into_inner()).frame = Some(frame);
                } else if force {
                    last_force = Instant::now();
                }
            }
            unsafe {
                let position = engine.engine.GetCurrentTime();
                let duration = engine.engine.GetDuration();
                let mut shared = shared.lock().unwrap_or_else(|err| err.into_inner());
                shared.position = sanitize(position);
                shared.duration = sanitize(duration);
                shared.playing = want_playing
                    && !engine.engine.IsPaused().as_bool()
                    && !engine.engine.IsEnded().as_bool();
                if engine.engine.IsEnded().as_bool() {
                    shared.ended = true;
                    shared.playing = false;
                }
            }
        }
        // Engine::drop shuts the engine, MF, and COM down on this thread.
    }

    pub fn poster(path: &Path) -> Option<Frame> {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut engine = Engine::create(shared.clone()).ok()?;
        unsafe {
            let _ = engine.engine.SetMuted(true);
            engine.load(path).ok()?;
            let _ = engine.engine.Play();
        }
        // Many real videos start on a black/fade-in frame; a poster grabbed
        // at t=0 is a black box. Seek through a few timestamps and keep
        // the first frame that is not near-black (fallback: brightest seen).
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut best: Option<(f64, Frame)> = None;
        let mut seeks = [0.5f64, 1.0, 2.0, 4.0, 8.0].into_iter();
        let mut next_seek = Instant::now() + Duration::from_millis(400);
        while Instant::now() < deadline {
            if shared.lock().unwrap_or_else(|e| e.into_inner()).error_event {
                break;
            }
            let ready = shared.lock().unwrap_or_else(|e| e.into_inner()).ready;
            if ready && Instant::now() >= next_seek {
                let duration = unsafe { engine.engine.GetDuration() };
                if let Some(at) = seeks.next() {
                    let at = if duration.is_finite() && duration > 0.0 {
                        at.min((duration * 0.25).max(0.1))
                    } else {
                        at
                    };
                    unsafe {
                        let _ = engine.engine.SetCurrentTime(at);
                        let _ = engine.engine.Play();
                    }
                    next_seek = Instant::now() + Duration::from_millis(700);
                } else if best.is_some() {
                    break;
                }
            }
            if let Some(grabbed) = unsafe { engine.grab(POSTER_W, POSTER_H, ready) } {
                let mean = grabbed
                    .rgba
                    .chunks_exact(4)
                    .step_by(97)
                    .map(|px| (px[0] as f64 + px[1] as f64 + px[2] as f64) / 3.0)
                    .sum::<f64>()
                    / (grabbed.rgba.len() / 4 / 97).max(1) as f64;
                if mean > 16.0 {
                    return Some(grabbed);
                }
                if best.as_ref().map(|(m, _)| mean > *m).unwrap_or(true) {
                    best = Some((mean, grabbed));
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        best.map(|(_, frame)| frame)
    }

    unsafe fn engine_error(engine: &IMFMediaEngine) -> String {
        let code = engine
            .GetError()
            .map(|error| error.GetErrorCode())
            .unwrap_or(0);
        let what = match code {
            1 => "playback aborted",
            2 => "network error",
            3 => "decode error (unsupported codec?)",
            4 => "source not supported",
            5 => "encrypted content",
            _ => "Media Foundation error",
        };
        format!("{what} (MF error {code})")
    }

    fn sanitize(seconds: f64) -> f64 {
        if seconds.is_finite() && seconds > 0.0 {
            seconds
        } else {
            0.0
        }
    }

    /// Fit `w`x`h` inside the box without upscaling; even dimensions keep
    /// the video processor happy.
    fn fit(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
        let scale = (max_w as f64 / w as f64)
            .min(max_h as f64 / h as f64)
            .min(1.0);
        let w = ((w as f64 * scale) as u32).max(2) & !1;
        let h = ((h as f64 * scale) as u32).max(2) & !1;
        (w.max(2), h.max(2))
    }

    /// `SetSource` takes a URL; a plain path breaks on spaces/unicode.
    fn file_url(path: &Path) -> String {
        let text = path.to_string_lossy().replace('\\', "/");
        let mut url = String::from("file:///");
        for (index, byte) in text.bytes().enumerate() {
            let keep = byte.is_ascii_alphanumeric()
                || matches!(byte, b'/' | b'.' | b'_' | b'~' | b'-')
                || (byte == b':' && index == 1);
            if keep {
                url.push(byte as char);
            } else {
                url.push_str(&format!("%{byte:02X}"));
            }
        }
        url
    }
}

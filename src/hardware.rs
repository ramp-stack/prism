use futures::FutureExt;
use futures::future::{LocalBoxFuture, Shared};
pub use media::{
    Audio, AudioFrame, MediaFrame, Cursor, Decoder, Encoder, Format, Frame, Image, ImageFormat,
    Media, Pixel, PlaybackMode, Sample, Sound, Tracks, Video, VideoFrame,
};

use std::path::PathBuf;
use std::fmt::{Debug, Formatter};
use std::time::Duration;

use crate::traits;

pub type PickResult<T> = Result<T, Cancelled>;

#[derive(Clone, Debug)]
pub enum Data {Text(String), Image(Image), Media(Media), File(PathBuf)}

impl TryFrom<Data> for String {
    type Error = Data;
    fn try_from(data: Data) -> Result<String, Data> {
        match data {Data::Text(value) => Ok(value), other => Err(other)}
    }
}

impl Data {
    /// Preserve encoded media, including animation and audio, for native sharing.
    pub fn encoded_media(bytes: &[u8]) -> Result<Data, String> {
        let extension = if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {"gif"}
            else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {"png"}
            else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {"jpg"}
            else if bytes.get(4..8) == Some(b"ftyp") {"mp4"}
            else {return Err("This media format cannot be shared.".into());};
        // Share sheets may read after the initiating page closes. Keep the file
        // in the system temporary directory rather than tying it to that page.
        let path = std::env::temp_dir().join(format!("media-{:032x}.{extension}", fastrand::u128(..)));
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)
            .map_err(|error| error.to_string())?;
        std::io::Write::write_all(&mut file, bytes).map_err(|error| error.to_string())?;
        Ok(Data::File(path))
    }
}


#[derive(Clone, Debug)]
pub struct DeviceContact {
    pub identifier: String,
    pub name: String,
    pub image: Option<Image>,
    pub phones: Vec<(String, String)>,
    pub emails: Vec<(String, String)>,
    pub addresses: Vec<(String, String)>,
    /// Day and month, without a year.
    pub birthday: Option<(u8, u8)>,
    pub details: Vec<(String, String)>,
}

/// Video selections retain both tracks; typed `Video` selections contain only images.
#[derive(Clone, Debug)]
pub enum Visual {Image(Image), Video(Media)}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled;
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Selection cancelled")
    }
}
impl std::error::Error for Cancelled {}

pub trait Pickable: Clone + 'static {
    fn pick(hardware: &Hardware) -> Picked<Self>;
}
macro_rules! pickable {
    (@item $item:ty) => {
        impl Pickable for $item {
            fn pick(hardware: &Hardware) -> Picked<Self> {
                let mut picked = traits::DynPicker::<Self>::pick(&*hardware.0);
                Picked {
                    result: async move {picked.get().await}.boxed_local().shared(), delivered: false,
                }
            }
        }
    };
    ($($item:ty),* $(,)?) => {$(
        pickable!(@item $item);
        pickable!(@item Vec<$item>);
    )*};
}
pickable!(Data, Image, Media, Visual, Video, Audio, PathBuf, DeviceContact);

#[derive(Clone)]
pub struct Hardware(Box<dyn traits::DynHardware>);
impl Hardware {
    pub fn new<H: traits::Hardware>(hardware: H) -> Self {Self(Box::new(hardware))}
    pub fn downcast_ref<H: traits::Hardware>(&self) -> Option<&H> {
        (self.0.as_ref() as &dyn std::any::Any).downcast_ref()
    }
    pub fn contacts_available(&self) -> bool {self.0.contacts_available()}
    /// Reads all contacts the user has allowed this app to access.
    pub async fn all_contacts(&self) -> Result<Vec<DeviceContact>, String> {
        self.0.all_contacts().await
    }
    pub fn pick<T: Pickable>(&self) -> Picked<T> {T::pick(self)}
    /// Returns the shared native keyboard capability without showing it.
    pub fn keyboard(&self) -> Keyboard {self.0.keyboard()}
    /// Optional native inference. Loading and predictions belong on a worker.
    pub fn model_loader(&self) -> Option<ModelLoader> {self.0.model_loader()}
    pub fn player(&self, player: media::Player) -> Result<Player, String> {self.0.player(player)}
    pub fn start_camera(&self) -> Result<Camera, String> {self.0.start_camera()}
    pub fn start_microphone(&self) -> Result<Microphone, String> {self.0.start_microphone()}
    pub fn start_capture(&self) -> Result<Capture, String> {self.0.start_capture()}
    pub fn share(&self, data: &Data) {self.0.share(data)}
    pub fn set_clipboard(&self, data: &Data) {self.0.set_clipboard(data)}
    pub fn get_clipboard(&self) -> Option<Data> {self.0.get_clipboard()}
    /// Copy a standard representation together with an application-defined format.
    pub fn set_clipboard_with_format(&self, data: &Data, format: &str, bytes: &[u8]) {
        self.0.set_clipboard_with_format(data, format, bytes)
    }
    pub fn clipboard_format(&self, format: &str) -> Option<Vec<u8>> {self.0.clipboard_format(format)}
    pub fn set_cache(&self, key: &str, data: &Data) -> Result<(), String> {self.0.set_cache(key, data)}
    pub fn get_cache(&self, key: &str) -> Option<Data> {self.0.get_cache(key)}
    pub fn trigger_haptic(&self) {self.0.trigger_haptic()}
    /// Attach the application's URL receiver, or return false when unavailable.
    pub fn listen_app_links(&self, receive: impl Fn(&str) -> bool + 'static) -> bool {
        self.0.listen_app_links(std::rc::Rc::new(receive))
    }
}

/// Thread-safe native model factory. Files are relative to the named package;
/// for a single model, supply a file with the same name as `source`.
#[derive(Clone)]
pub struct ModelLoader(std::sync::Arc<dyn traits::ModelLoader>);
impl ModelLoader {
    pub fn new<L: traits::ModelLoader>(loader: L) -> Self {Self(std::sync::Arc::new(loader))}
    pub fn load(&self, source: &str, files: Vec<(String, std::sync::Arc<[u8]>)>) -> Result<Model, String> {
        self.0.load(source, files)
    }
}

/// A reusable native model. Each call supplies one named float tensor and reads
/// one named float output; native implementations own their synchronization.
#[derive(Clone)]
pub struct Model(std::sync::Arc<dyn traits::Model>);
impl Model {
    pub fn new<M: traits::Model>(model: M) -> Self {Self(std::sync::Arc::new(model))}
    pub fn predict(&self, input: &str, shape: &[usize], values: &[f32], output: &str) -> Result<Vec<f32>, String> {
        self.0.predict(input, shape, values, output)
    }
}

/// Shared native keyboard control. Visibility follows the OS, independently of handle lifetime.
#[derive(Clone)]
pub struct Keyboard {
    keyboard: Box<dyn traits::Keyboard>,
}
impl Keyboard {
    pub fn new<K: traits::Keyboard>(keyboard: K) -> Self {Self {keyboard: Box::new(keyboard)}}
    /// Show the keyboard with a swipe-dismiss region extending this many logical pixels above it.
    pub fn show(&self, dismiss_padding: f32) {self.keyboard.show(dismiss_padding);}
    pub fn hide(&self) {self.keyboard.hide();}
    /// True while any part is visible, including transitions and floating keyboards.
    pub fn visible(&self) -> bool {self.keyboard.visible()}
}
impl Debug for Keyboard {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {f.write_str("Keyboard")}
}

#[derive(Clone)]
pub struct Camera {
    capture: Box<dyn traits::Capture<VideoFrame>>,
}
impl Camera {
    pub fn new<C: traits::Capture<VideoFrame>>(capture: C) -> Self {Self {capture: Box::new(capture)}}
    pub async fn next(&mut self) -> Option<VideoFrame> {self.capture.next().await}
    pub async fn latest(&mut self) -> Option<VideoFrame> {
        let mut frame = self.next().await?;
        for _ in 0..8 {
            match crate::events::ChangeHandler::ready(self.next()) {
                Some(Some(next)) => frame = next, _ => break,
            }
        }
        Some(frame)
    }
    pub fn error(&self) -> Option<String> {self.capture.error()}
}
impl Debug for Camera {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {f.write_str("Camera")}
}

#[derive(Clone)]
pub struct Microphone {
    capture: Box<dyn traits::Capture<AudioFrame>>,
}
impl Microphone {
    pub fn new<C: traits::Capture<AudioFrame>>(capture: C) -> Self {Self {capture: Box::new(capture)}}
    pub async fn next(&mut self) -> Option<AudioFrame> {self.capture.next().await}
    pub fn error(&self) -> Option<String> {self.capture.error()}
}
impl Debug for Microphone {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {f.write_str("Microphone")}
}

#[derive(Clone)]
pub struct Capture {
    capture: Box<dyn traits::Capture<MediaFrame>>,
}
impl Capture {
    pub fn new<C: traits::Capture<MediaFrame>>(capture: C) -> Self {Self {capture: Box::new(capture)}}
    pub async fn next(&mut self) -> Option<MediaFrame> {self.capture.next().await}
    pub fn error(&self) -> Option<String> {self.capture.error()}
}
impl Debug for Capture {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {f.write_str("Capture")}
}

pub struct Picked<T: Pickable> {
    result: Shared<LocalBoxFuture<'static, PickResult<T>>>,
    delivered: bool,
}
impl<T: Pickable> Picked<T> {
    pub async fn get(&mut self) -> PickResult<T> {self.result.clone().await}
    pub fn try_get(&mut self) -> Option<PickResult<T>> {self.result.clone().now_or_never()}
    /// Deliver this handle's result once; later waits stay pending.
    pub async fn next(&mut self) -> PickResult<T> {
        if self.delivered {return std::future::pending().await}
        let item = self.get().await;
        self.delivered = true;
        item
    }
}
impl<T: Pickable> Clone for Picked<T> {
    fn clone(&self) -> Self {Self {result: self.result.clone(), delivered: false}}
}

#[derive(Clone, Debug)]
pub struct Player {
    playback: Box<dyn traits::Player>,
    observed: Option<Frame>,
}
impl Player {
    pub fn new<P: traits::Player>(playback: P) -> Self {
        Player {playback: Box::new(playback), observed: None}
    }
    pub fn has_video(&self) -> bool {self.playback.has_video()}
    pub fn set_mode(&self, mode: PlaybackMode) {self.playback.set_mode(mode)}
    pub fn mode(&self) -> PlaybackMode {self.playback.mode()}
    pub fn start(&self) {self.playback.start()}
    pub fn stop(&self) {self.playback.stop()}
    pub fn set_speed(&self, speed: f64) {self.playback.set_speed(speed)}
    pub fn speed(&self) -> f64 {self.playback.speed()}
    pub fn set_volume(&self, volume: f64) {self.playback.set_volume(volume)}
    pub fn volume(&self) -> f64 {self.playback.volume()}
    pub fn seek(&self, position: Duration) {self.playback.seek(position)}
    pub fn position(&self) -> Duration {self.playback.position()}
    pub fn duration(&self) -> Option<Duration> {self.playback.duration()}
    pub fn is_playing(&self) -> bool {self.playback.is_playing()}
    pub fn error(&self) -> Option<String> {self.playback.error()}
    /// Load the current snapshot and discard this handle's older unread updates.
    pub fn frame(&self) -> Frame {self.playback.frame()}
    /// Wait for the next queued update without loading or resetting the snapshot baseline.
    pub async fn next(&mut self) -> Frame {self.playback.next().await}
    pub async fn next_frame(&mut self) -> Frame {
        let mut frame = if self.observed.is_none() {self.frame()} else {self.next().await};
        while self.observed.as_ref().is_some_and(|shown| {
            shown.video.as_ref().map(std::sync::Arc::as_ptr) == frame.video.as_ref().map(std::sync::Arc::as_ptr)
                && shown.position == frame.position && shown.duration == frame.duration
                && shown.playing == frame.playing && shown.speed == frame.speed && shown.volume == frame.volume
        }) {
            frame = self.next().await;
        }
        self.observed = Some(frame.clone());
        frame
    }
}

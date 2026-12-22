use dyn_clone::{DynClone, clone_trait_object};
pub use futures::future::BoxFuture;
use futures::future::LocalBoxFuture;

use std::fmt::Debug;
use std::path::PathBuf;
use std::time::Duration;

use crate::hardware::{
    Audio, Camera, Capture as CaptureData, Data, DeviceContact, Frame, Image as ImageData,
    Media as MediaData, Microphone, PickResult, PlaybackMode, Player as PlayerData, Video, Visual,
};

pub use air::live::traits::{
    Air, ContractUpdate, DynAir, DynContract, DynInstance, DynInstances, DynPending,
    DynRef, DynService, Resolver, Update,
};

pub trait Keyboard: DynClone + 'static {
    fn show(&self, dismiss_padding: f32);
    fn hide(&self);
    fn visible(&self) -> bool;
}
clone_trait_object!(Keyboard);

pub trait Capture<T>: DynClone + 'static {
    fn next(&mut self) -> LocalBoxFuture<'_, Option<T>>;
    fn error(&self) -> Option<String>;
}
clone_trait_object!(<T> Capture<T>);

pub trait Player: DynClone + Debug + Send + Sync + 'static {
    fn has_video(&self) -> bool;
    fn set_mode(&self, mode: PlaybackMode);
    fn mode(&self) -> PlaybackMode;
    fn start(&self);
    fn stop(&self);
    fn set_speed(&self, speed: f64);
    fn speed(&self) -> f64;
    fn set_volume(&self, volume: f64);
    fn volume(&self) -> f64;
    fn seek(&self, position: Duration);
    fn position(&self) -> Duration;
    fn duration(&self) -> Option<Duration>;
    fn is_playing(&self) -> bool;
    fn error(&self) -> Option<String>;
    fn frame(&self) -> Frame;
    fn next(&mut self) -> BoxFuture<'_, Frame>;
}
clone_trait_object!(Player);

pub trait DynPicker<T: Clone + 'static> {
    fn pick(&self) -> Box<dyn DynPicked<T>>;
}

pub trait DynPicked<T: Clone + 'static> {
    fn get(&mut self) -> LocalBoxFuture<'_, PickResult<T>>;
}

pub trait ModelLoader: Send + Sync + 'static {
    fn load(&self, source: &str, files: Vec<(String, std::sync::Arc<[u8]>)>) -> Result<crate::hardware::Model, String>;
}

pub trait Model: Send + Sync + 'static {
    fn predict(&self, input: &str, shape: &[usize], values: &[f32], output: &str) -> Result<Vec<f32>, String>;
}

pub trait DynHardware: std::any::Any + DynClone + DynPicker<Data> + DynPicker<ImageData> + DynPicker<MediaData>
    + DynPicker<Visual> + DynPicker<Video> + DynPicker<Audio> + DynPicker<PathBuf> + DynPicker<DeviceContact>
    + DynPicker<Vec<Data>> + DynPicker<Vec<ImageData>> + DynPicker<Vec<MediaData>>
    + DynPicker<Vec<Visual>> + DynPicker<Vec<Video>> + DynPicker<Vec<Audio>> + DynPicker<Vec<PathBuf>>
    + DynPicker<Vec<DeviceContact>> {
    fn contacts_available(&self) -> bool;
    fn all_contacts(&self) -> LocalBoxFuture<'_, Result<Vec<DeviceContact>, String>>;
    fn keyboard(&self) -> crate::hardware::Keyboard;
    fn model_loader(&self) -> Option<crate::hardware::ModelLoader> {None}
    fn player(&self, player: media::Player) -> Result<PlayerData, String>;
    fn start_camera(&self) -> Result<Camera, String>;
    fn start_microphone(&self) -> Result<Microphone, String>;
    fn start_capture(&self) -> Result<CaptureData, String>;
    fn share(&self, data: &Data);
    fn set_clipboard(&self, data: &Data);
    fn get_clipboard(&self) -> Option<Data>;
    fn set_clipboard_with_format(&self, data: &Data, _format: &str, _bytes: &[u8]) {self.set_clipboard(data)}
    fn clipboard_format(&self, _format: &str) -> Option<Vec<u8>> {None}
    fn set_cache(&self, key: &str, data: &Data) -> Result<(), String>;
    fn get_cache(&self, key: &str) -> Option<Data>;
    fn trigger_haptic(&self);
    fn listen_app_links(&self, receive: std::rc::Rc<dyn Fn(&str) -> bool>) -> bool;
}
clone_trait_object!(DynHardware);

pub trait Picker<T: Clone + 'static> {
    type Picked: Picked<T>;
    fn pick(&self) -> Self::Picked;
}
impl<T: Clone + 'static, H: Picker<T>> DynPicker<T> for H {
    fn pick(&self) -> Box<dyn DynPicked<T>> {Box::new(Picker::pick(self))}
}

pub trait Picked<T: Clone + 'static>: 'static {
    fn get(&mut self) -> impl Future<Output = PickResult<T>>;
}
impl<T: Clone + 'static, P: Picked<T>> DynPicked<T> for P {
    fn get(&mut self) -> LocalBoxFuture<'_, PickResult<T>> {Box::pin(Picked::get(self))}
}

pub trait Hardware: Clone + 'static + Picker<Data> + Picker<ImageData> + Picker<MediaData>
    + Picker<Visual> + Picker<Video> + Picker<Audio> + Picker<PathBuf> + Picker<DeviceContact>
    + Picker<Vec<Data>> + Picker<Vec<ImageData>> + Picker<Vec<MediaData>>
    + Picker<Vec<Visual>> + Picker<Vec<Video>> + Picker<Vec<Audio>> + Picker<Vec<PathBuf>>
    + Picker<Vec<DeviceContact>> {
    fn contacts_available(&self) -> bool;
    fn all_contacts(&self) -> impl Future<Output = Result<Vec<DeviceContact>, String>>;
    fn keyboard(&self) -> crate::hardware::Keyboard;
    fn model_loader(&self) -> Option<crate::hardware::ModelLoader> {None}
    fn player(&self, player: media::Player) -> Result<PlayerData, String>;
    fn start_camera(&self) -> Result<Camera, String>;
    fn start_microphone(&self) -> Result<Microphone, String>;
    fn start_capture(&self) -> Result<CaptureData, String>;
    fn share(&self, data: &Data);
    fn set_clipboard(&self, data: &Data);
    fn get_clipboard(&self) -> Option<Data>;
    fn set_clipboard_with_format(&self, data: &Data, _format: &str, _bytes: &[u8]) {self.set_clipboard(data)}
    fn clipboard_format(&self, _format: &str) -> Option<Vec<u8>> {None}
    fn set_cache(&self, key: &str, data: &Data) -> Result<(), String>;
    fn get_cache(&self, key: &str) -> Option<Data>;
    fn trigger_haptic(&self);
    /// Returns false when this backend does not support incoming app links.
    fn listen_app_links(&self, _receive: std::rc::Rc<dyn Fn(&str) -> bool>) -> bool {false}
}
impl<H: Hardware> DynHardware for H {
    fn contacts_available(&self) -> bool {Hardware::contacts_available(self)}
    fn all_contacts(&self) -> LocalBoxFuture<'_, Result<Vec<DeviceContact>, String>> {
        Box::pin(Hardware::all_contacts(self))
    }
    fn keyboard(&self) -> crate::hardware::Keyboard {Hardware::keyboard(self)}
    fn model_loader(&self) -> Option<crate::hardware::ModelLoader> {Hardware::model_loader(self)}
    fn player(&self, player: media::Player) -> Result<PlayerData, String> {Hardware::player(self, player)}
    fn start_camera(&self) -> Result<Camera, String> {Hardware::start_camera(self)}
    fn start_microphone(&self) -> Result<Microphone, String> {Hardware::start_microphone(self)}
    fn start_capture(&self) -> Result<CaptureData, String> {Hardware::start_capture(self)}
    fn share(&self, data: &Data) {Hardware::share(self, data)}
    fn set_clipboard(&self, data: &Data) {Hardware::set_clipboard(self, data)}
    fn get_clipboard(&self) -> Option<Data> {Hardware::get_clipboard(self)}
    fn set_clipboard_with_format(&self, data: &Data, format: &str, bytes: &[u8]) {
        Hardware::set_clipboard_with_format(self, data, format, bytes)
    }
    fn clipboard_format(&self, format: &str) -> Option<Vec<u8>> {Hardware::clipboard_format(self, format)}
    fn set_cache(&self, key: &str, data: &Data) -> Result<(), String> {Hardware::set_cache(self, key, data)}
    fn get_cache(&self, key: &str) -> Option<Data> {Hardware::get_cache(self, key)}
    fn trigger_haptic(&self) {Hardware::trigger_haptic(self)}
    fn listen_app_links(&self, receive: std::rc::Rc<dyn Fn(&str) -> bool>) -> bool {
        Hardware::listen_app_links(self, receive)
    }
}

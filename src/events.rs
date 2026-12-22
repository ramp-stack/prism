use downcast_rs::{Downcast, impl_downcast};
use futures::StreamExt;
use futures::future::LocalBoxFuture;
use futures::stream::FuturesUnordered;
use futures_timer::Delay;
pub use inventory;
pub use prism_proc::{on_change, on_event};

use std::any::{Any, TypeId};
use std::fmt::Debug;
use std::future::{Future, poll_fn};
use std::path::PathBuf;
use std::pin::Pin;
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use crate::{Context, Window};
use crate::drawable::{Area, Component, Drawable};

pub type Events = std::collections::VecDeque<Box<dyn DynEvent>>;
pub type ListenCallback<T = dyn Any> = Box<dyn FnOnce(&mut T, &mut Context)>;
pub type ListenFuture<'a, T = dyn Any> = LocalBoxFuture<'a, ListenCallback<T>>;
pub type EventCallback = fn(&mut dyn Any, &mut Context, Box<dyn DynEvent>) -> Vec<Box<dyn DynEvent>>;

pub struct ChildEvent<'a, E> {
    pub area: &'a Area,
    pub event: &'a mut Option<E>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub supermeta: bool,
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Escape, Enter, Tab, Space, Up, Down, Left, Right,
    Delete, Backspace, Home, End, Shift, Control, Alt, SuperMeta,
    CapsLock, NumLock, ScrollLock, Character(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardState { Pressed, Repeated, Released }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton { Left, Right, Middle }

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MouseState {
    Pressed(MouseButton), Released(MouseButton), Scroll(f32, f32), Moved,
    /// Inertial movement after a touch drag has ended.
    ScrollMomentum(f32, f32),
    /// A native scroll recognizer has already distinguished this gesture from a tap.
    ScrollStarted,
    ScrollEnded,
    ZoomStarted,
    /// Multiplicative change from the preceding gesture update.
    Zoom(f32),
    ZoomEnded,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MouseEvent {
    pub position: Option<(f32, f32)>,
    pub state: MouseState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardEvent {
    pub key: Key,
    pub state: KeyboardState,
    pub modifiers: Modifiers,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub header: String,
    pub body: String,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowEvent {Resized(Window), Focused(bool), Moved(i32, i32)}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileEvent {Dropped(PathBuf), Hovered(PathBuf), Cancelled}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorEvent {
    pub device: u64,
    pub entered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaEvent {Play, Pause, Toggle, VolumeUp, VolumeDown}

/// Implemented by `#[on_event]` expansions in the component's crate.
#[diagnostic::on_unimplemented(
    message = "add #[on_event] to this OnEvent implementation",
    label = "add #[on_event] to this implementation"
)]
pub trait EventRegistration<E: Event> {}

/// Compile-time attribute guard implemented by `#[on_change]` in the component's crate.
#[diagnostic::on_unimplemented(
    message = "add #[on_change(source)] to this OnChange implementation",
    label = "add #[on_change(source)] to this implementation"
)]
pub trait ChangeRegistration<U, Tag> {}

pub trait OnEvent<E: Event>: Drawable + EventRegistration<E> {
    fn on(&mut self, ctx: &mut Context, event: E) -> Vec<Box<dyn DynEvent>>;
}

pub trait OnChange<U, Tag = ()>: Component + ChangeRegistration<U, Tag> {
    fn on_change(&mut self, ctx: &mut Context, update: U);
}

pub trait Event: Debug + Sized + 'static {
    fn pass(&self, ctx: &mut Context, children: &mut [ChildEvent<'_, Self>]);
}

impl Event for Notification {
    fn pass(&self, _ctx: &mut Context, children: &mut [ChildEvent<'_, Self>]) {
        for child in children {*child.event = Some(self.clone());}
    }
}

impl Event for MouseEvent {
    fn pass(&self, _ctx: &mut Context, children: &mut [ChildEvent<'_, Self>]) {
        let mut passed = false;
        for child in children.iter_mut().rev() {
            let offset = child.area.offset;
            let size = child.area.size;
            let position = self.position.and_then(|position| {
                (!passed).then(|| {
                    (position.0 >= offset.0 && position.0 < offset.0 + size.0 &&
                     position.1 >= offset.1 && position.1 < offset.1 + size.1).then(|| {
                        passed = true;
                        (position.0 - offset.0, position.1 - offset.1)
                    })
                }).flatten()
            });
            *child.event = Some(MouseEvent {position, state: self.state});
        }
    }
}

impl Event for KeyboardEvent {
    fn pass(&self, _ctx: &mut Context, children: &mut [ChildEvent<'_, Self>]) {
        for child in children {*child.event = Some(self.clone());}
    }
}

impl Event for WindowEvent {
    fn pass(&self, _ctx: &mut Context, children: &mut [ChildEvent<'_, Self>]) {
        for child in children {*child.event = Some(*self);}
    }
}

impl Event for FileEvent {
    fn pass(&self, _ctx: &mut Context, children: &mut [ChildEvent<'_, Self>]) {
        for child in children {*child.event = Some(self.clone());}
    }
}

impl Event for CursorEvent {
    fn pass(&self, _ctx: &mut Context, children: &mut [ChildEvent<'_, Self>]) {
        for child in children {*child.event = Some(*self);}
    }
}

impl Event for MediaEvent {
    fn pass(&self, _ctx: &mut Context, children: &mut [ChildEvent<'_, Self>]) {
        for child in children {*child.event = Some(*self);}
    }
}

pub trait DynEvent: Debug + Downcast {
    fn pass_dyn(&self, ctx: &mut Context, children: &mut [ChildEvent<'_, Box<dyn DynEvent>>]);
}
impl_downcast!(DynEvent);

impl<E: Event> DynEvent for E {
    fn pass_dyn(&self, ctx: &mut Context, children: &mut [ChildEvent<'_, Box<dyn DynEvent>>]) {
        let mut events: Vec<Option<E>> = children.iter().map(|_| None).collect();
        let mut slots: Vec<_> = children.iter().zip(&mut events)
            .map(|(child, event)| ChildEvent {area: child.area, event}).collect();
        self.pass(ctx, &mut slots);
        for (child, event) in children.iter_mut().zip(events) {
            *child.event = event.map(|event| Box::new(event) as Box<dyn DynEvent>);
        }
    }
}

#[macro_export]
macro_rules! events {
    ( $( $x:expr ),* $(,)? ) => {
        vec![ $(Box::new($x) as Box<dyn $crate::events::DynEvent>),* ]
    };
}

pub struct EventHandler {
    pub types: fn() -> (TypeId, TypeId),
    pub call: EventCallback,
}
impl EventHandler {
    pub fn dispatch(target: &mut dyn Any, ctx: &mut Context, event: Box<dyn DynEvent>) -> Vec<Box<dyn DynEvent>> {
        let types = ((*target).type_id(), (*event).type_id());
        match inventory::iter::<Self>.into_iter().find(|handler| (handler.types)() == types) {
            Some(handler) => (handler.call)(target, ctx, event),
            None => vec![event],
        }
    }
}
inventory::collect!(EventHandler);

pub struct ChangeHandler;
impl ChangeHandler {
    pub async fn wait<T, F: Future<Output = T> + Unpin>(pending: &mut Vec<F>) -> Option<T> {
        poll_fn(|ctx| {
            if pending.is_empty() {return Poll::Ready(None);}
            for index in 0..pending.len() {
                if let Poll::Ready(result) = Pin::new(&mut pending[index]).poll(ctx) {
                    drop(pending.swap_remove(index));
                    return Poll::Ready(Some(result));
                }
            }
            Poll::Pending
        }).await
    }

    pub fn ready<T>(future: impl Future<Output = T>) -> Option<T> {
        match std::pin::pin!(future).poll(&mut std::task::Context::from_waker(Waker::noop())) {
            Poll::Ready(result) => Some(result), Poll::Pending => None,
        }
    }

    pub async fn select<T: ?Sized>(mut listeners: Vec<ListenFuture<'_, T>>) -> ListenCallback<T> {
        match listeners.len() {
            0 => return std::future::pending().await,
            1 => return listeners.pop().unwrap().await,
            _ => {},
        }
        fastrand::shuffle(&mut listeners);
        let mut waits: FuturesUnordered<_> = listeners.into_iter().collect();
        waits.next().await.unwrap()
    }
}

/// A cancelable one-shot timer, inactive by default.
/// Consuming an update disarms the timer; only an explicit reset schedules another.
/// Clones keep the deadline but can be awaited, reset, and canceled independently.
#[derive(Debug, Default)]
pub struct Timer {
    pending: Option<(Instant, Delay)>,
}
impl Timer {
    pub fn new(duration: Duration) -> Self {
        let mut timer = Self::default();
        timer.reset(duration);
        timer
    }

    pub fn reset(&mut self, duration: Duration) {
        self.pending = Some((Instant::now() + duration, Delay::new(duration)));
    }

    /// Wait for the armed deadline; disarmed timers stay pending.
    pub async fn next(&mut self) {
        let Some((_, delay)) = &mut self.pending else {return std::future::pending().await};
        delay.await;
        self.pending = None;
    }

    pub fn cancel(&mut self) {self.pending = None;}
    pub fn is_active(&self) -> bool {self.pending.is_some()}
}
impl Clone for Timer {
    fn clone(&self) -> Self {
        Self {
            pending: self.pending.as_ref().map(|(at, _)| {
                (*at, Delay::new(at.saturating_duration_since(Instant::now())))
            }),
        }
    }
}

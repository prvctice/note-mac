//! Shared panel/menu orchestration. Hosts own surfaces, containment and focus;
//! this controller owns registration, stack order, batching and dismissal policy.
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerId(pub u32);
/// UTF-16 preserves browser panel names losslessly; native hosts normally use
/// `PanelName::from("sound")`. No host object or callback lives in this value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelName(pub Vec<u16>);
impl From<&str> for PanelName {
    fn from(value: &str) -> Self {
        Self(value.encode_utf16().collect())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Register,
    Changed(LayerId),
    Sync,
    OpenLayers,
    Escape,
    Outside,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Exclusive,
    Escape,
    HasPanel,
    HasInside,
    HasOutside,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Bind the just-registered identity to the descriptor supplied by the caller.
    Registered(LayerId),
    Open(LayerId),
    Flag {
        layer: LayerId,
        flag: Flag,
    },
    Close {
        layer: LayerId,
        back: bool,
    },
    Panel(LayerId),
    Contains(LayerId),
    Outside(LayerId),
    Schedule,
    Publish(Option<PanelName>),
    IsEscape,
    DefaultPrevented,
    PreventDefault,
    StopPropagation,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    None,
    Bool(bool),
    Panel(Option<PanelName>),
    Thrown(u32),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Disposed,
    InvalidReply,
    UnknownLayer,
    MissingLayer,
    Exhausted,
    Host(u32),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Registered(LayerId),
    Layers(Vec<LayerId>),
}
#[derive(Default)]
struct State {
    next: u32,
    all: Vec<LayerId>,
    stack: Vec<LayerId>,
    pending: Vec<LayerId>,
    scheduled: bool,
    panel: Option<PanelName>,
    disposed: bool,
}
#[derive(Clone, Default)]
pub struct Layers {
    state: Rc<RefCell<State>>,
}
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
impl Layers {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn panel(&self) -> Option<PanelName> {
        self.state.borrow().panel.clone()
    }
    pub fn start(&self, command: Command) -> Operation {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            state: self.state.clone(),
            mailbox: mailbox.clone(),
        };
        Operation {
            mailbox,
            complete: false,
            future: Box::pin(async move { worker.execute(command).await }),
        }
    }
    pub fn run(&self, command: Command, host: &mut impl Host) -> Result<Outcome, Failure> {
        let mut operation = self.start(command);
        let mut reply = None;
        loop {
            match operation.advance(reply.take()) {
                Advance::Effect(effect) => reply = Some(host.effect(effect)),
                Advance::Complete(out) => return Ok(out),
                Advance::Failed(error) => return Err(error),
                Advance::Waiting => return Err(Failure::InvalidReply),
            }
        }
    }
    /// Terminal model cleanup only. The host removes listeners; this does not
    /// close surfaces, change focus or publish a new session value during teardown.
    pub fn dispose(&self) {
        let mut s = self.state.borrow_mut();
        s.disposed = true;
        s.all.clear();
        s.stack.clear();
        s.pending.clear();
        s.scheduled = false;
        s.panel = None;
    }
}
#[derive(Default)]
struct Mailbox {
    effect: Option<Effect>,
    reply: Option<Reply>,
}
struct Yield {
    mailbox: Rc<RefCell<Mailbox>>,
    effect: Option<Effect>,
}
impl Future for Yield {
    type Output = Reply;
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Reply> {
        if let Some(effect) = self.effect.take() {
            self.mailbox.borrow_mut().effect = Some(effect);
            return Poll::Pending;
        }
        self.mailbox
            .borrow_mut()
            .reply
            .take()
            .map(Poll::Ready)
            .unwrap_or(Poll::Pending)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Advance {
    Effect(Effect),
    Complete(Outcome),
    Failed(Failure),
    Waiting,
}
pub struct Operation {
    mailbox: Rc<RefCell<Mailbox>>,
    future: Pin<Box<dyn Future<Output = Result<Outcome, Failure>>>>,
    complete: bool,
}
impl Operation {
    pub fn advance(&mut self, reply: Option<Reply>) -> Advance {
        if self.complete {
            return Advance::Waiting;
        }
        if let Some(reply) = reply {
            self.mailbox.borrow_mut().reply = Some(reply);
        }
        match self
            .future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Ready(result) => {
                self.complete = true;
                match result {
                    Ok(out) => Advance::Complete(out),
                    Err(e) => Advance::Failed(e),
                }
            }
            Poll::Pending => self
                .mailbox
                .borrow_mut()
                .effect
                .take()
                .map(Advance::Effect)
                .unwrap_or(Advance::Waiting),
        }
    }
}
struct Worker {
    state: Rc<RefCell<State>>,
    mailbox: Rc<RefCell<Mailbox>>,
}
impl Worker {
    fn check(&self) -> Result<(), Failure> {
        if self.state.borrow().disposed {
            Err(Failure::Disposed)
        } else {
            Ok(())
        }
    }
    async fn ask(&self, effect: Effect) -> Result<Reply, Failure> {
        self.check()?;
        let reply = Yield {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        }
        .await;
        self.check()?;
        match reply {
            Reply::Thrown(id) => Err(Failure::Host(id)),
            other => Ok(other),
        }
    }
    async fn boolean(&self, effect: Effect) -> Result<bool, Failure> {
        match self.ask(effect).await? {
            Reply::Bool(value) => Ok(value),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn action(&self, effect: Effect) -> Result<(), Failure> {
        match self.ask(effect).await? {
            Reply::None => Ok(()),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn flag(&self, layer: LayerId, flag: Flag) -> Result<bool, Failure> {
        self.boolean(Effect::Flag { layer, flag }).await
    }
    async fn changed(&self, layer: LayerId) -> Result<(), Failure> {
        let schedule = {
            let mut s = self.state.borrow_mut();
            if !s.all.contains(&layer) {
                return Err(Failure::UnknownLayer);
            }
            if !s.pending.contains(&layer) {
                s.pending.push(layer);
            }
            let schedule = !s.scheduled;
            s.scheduled = true;
            schedule
        };
        if schedule {
            if let Err(error) = self.action(Effect::Schedule).await {
                // Nothing was queued: the next change schedules again
                // (rust-recording #13), instead of every later one waiting
                // on a sync that will never run.
                if !self.state.borrow().disposed {
                    self.state.borrow_mut().scheduled = false;
                }
                return Err(error);
            }
        }
        Ok(())
    }
    async fn sync_one(&self, layer: LayerId) -> Result<(), Failure> {
        let open = self.boolean(Effect::Open(layer)).await?;
        // The index is read AFTER isOpen, which can reenter this controller.
        let at = self.state.borrow().stack.iter().position(|id| *id == layer);
        if open && at.is_none() {
            self.state.borrow_mut().stack.push(layer);
            if self.flag(layer, Flag::Exclusive).await? {
                let mut index = 0;
                loop {
                    let other = self.state.borrow().all.get(index).copied();
                    let Some(other) = other else {
                        break;
                    };
                    index += 1;
                    if other != layer
                        && self.flag(other, Flag::Exclusive).await?
                        && self.boolean(Effect::Open(other)).await?
                    {
                        self.action(Effect::Close {
                            layer: other,
                            back: false,
                        })
                        .await?;
                    }
                }
            }
        } else if !open {
            if let Some(at) = at {
                self.state.borrow_mut().stack.remove(at);
            }
        }
        Ok(())
    }
    fn stack_at(&self, index: usize) -> Result<LayerId, Failure> {
        self.state
            .borrow()
            .stack
            .get(index)
            .copied()
            .ok_or(Failure::MissingLayer)
    }
    async fn publish(&self) -> Result<(), Failure> {
        let mut index = self.state.borrow().stack.len();
        let mut next = None;
        while index > 0 {
            index -= 1;
            let layer = self.stack_at(index)?;
            if self.boolean(Effect::Open(layer)).await? {
                // The original re-reads stack[i] before each panel lookup.
                let layer = self.stack_at(index)?;
                if self.flag(layer, Flag::HasPanel).await? {
                    let layer = self.stack_at(index)?;
                    match self.ask(Effect::Panel(layer)).await? {
                        Reply::Panel(Some(name)) if !name.0.is_empty() => {
                            next = Some(name);
                            break;
                        }
                        Reply::Panel(_) => (),
                        _ => return Err(Failure::InvalidReply),
                    }
                }
            }
        }
        self.state.borrow_mut().panel = next.clone();
        self.action(Effect::Publish(next)).await
    }
    async fn sync(&self) -> Result<(), Failure> {
        self.state.borrow_mut().scheduled = false;
        loop {
            let layer = {
                let mut s = self.state.borrow_mut();
                if s.pending.is_empty() {
                    None
                } else {
                    Some(s.pending.remove(0))
                }
            };
            let Some(layer) = layer else {
                break;
            };
            self.sync_one(layer).await?;
        }
        let snapshot = self.state.borrow().stack.clone();
        for layer in snapshot {
            if !self.boolean(Effect::Open(layer)).await? {
                let mut s = self.state.borrow_mut();
                // A reentrant callback may already have removed it: then
                // nothing else goes (the old splice(-1) dropped the top layer).
                if let Some(at) = s.stack.iter().position(|id| *id == layer) {
                    s.stack.remove(at);
                }
            }
        }
        self.publish().await
    }
    async fn execute(&self, command: Command) -> Result<Outcome, Failure> {
        self.check()?;
        match command {
            Command::Register => {
                let layer = {
                    let mut s = self.state.borrow_mut();
                    s.next = s.next.checked_add(1).ok_or(Failure::Exhausted)?;
                    let layer = LayerId(s.next);
                    s.all.push(layer);
                    layer
                };
                self.action(Effect::Registered(layer)).await?;
                if self.boolean(Effect::Open(layer)).await? {
                    self.changed(layer).await?;
                }
                return Ok(Outcome::Registered(layer));
            }
            Command::Changed(layer) => self.changed(layer).await?,
            Command::Sync => self.sync().await?,
            Command::OpenLayers => {
                let length = self.state.borrow().stack.len();
                let mut result = Vec::new();
                // Array.filter captures length but reads each still-existing
                // index at its turn; its selected value precedes the callback.
                for index in 0..length {
                    let layer = self.state.borrow().stack.get(index).copied();
                    if let Some(layer) = layer {
                        if self.boolean(Effect::Open(layer)).await? {
                            result.push(layer);
                        }
                    }
                }
                return Ok(Outcome::Layers(result));
            }
            Command::Escape => {
                if !self.boolean(Effect::IsEscape).await?
                    || self.boolean(Effect::DefaultPrevented).await?
                {
                    return Ok(Outcome::None);
                }
                let stack = self.state.borrow().stack.clone();
                for layer in stack.into_iter().rev() {
                    if self.flag(layer, Flag::Escape).await?
                        && self.boolean(Effect::Open(layer)).await?
                    {
                        self.action(Effect::PreventDefault).await?;
                        self.action(Effect::StopPropagation).await?;
                        self.action(Effect::Close { layer, back: true }).await?;
                        break;
                    }
                }
            }
            Command::Outside => {
                let mut index = 0;
                loop {
                    let layer = self.state.borrow().all.get(index).copied();
                    let Some(layer) = layer else {
                        break;
                    };
                    index += 1;
                    if !self.flag(layer, Flag::HasInside).await?
                        || !self.boolean(Effect::Open(layer)).await?
                        || self.boolean(Effect::Contains(layer)).await?
                    {
                        continue;
                    }
                    if self.flag(layer, Flag::HasOutside).await? {
                        self.action(Effect::Outside(layer)).await?;
                    } else {
                        self.action(Effect::Close { layer, back: false }).await?;
                    }
                }
            }
        }
        Ok(Outcome::None)
    }
}

// Scalar marshalling is only the WASM boundary; native hosts use the API above.
struct Buffer {
    owner: u32,
    operation: Operation,
    started: bool,
    values: Vec<f64>,
    text: Vec<u16>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    owners: BTreeMap<u32, Layers>,
    operations: BTreeMap<u32, Buffer>,
}
impl Registry {
    fn allocate(&mut self) -> Option<u32> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
}
thread_local! {static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());}
fn pack(effect: Effect, out: &mut Vec<f64>) -> i32 {
    match effect {
        Effect::Registered(id) => {
            out.push(f64::from(id.0));
            1
        }
        Effect::Open(id) => {
            out.push(f64::from(id.0));
            2
        }
        Effect::Flag { layer, flag } => {
            out.extend([
                f64::from(layer.0),
                match flag {
                    Flag::Exclusive => 0.0,
                    Flag::Escape => 1.0,
                    Flag::HasPanel => 2.0,
                    Flag::HasInside => 3.0,
                    Flag::HasOutside => 4.0,
                },
            ]);
            3
        }
        Effect::Close { layer, back } => {
            out.extend([f64::from(layer.0), f64::from(u8::from(back))]);
            4
        }
        Effect::Panel(id) => {
            out.push(f64::from(id.0));
            5
        }
        Effect::Contains(id) => {
            out.push(f64::from(id.0));
            6
        }
        Effect::Outside(id) => {
            out.push(f64::from(id.0));
            7
        }
        Effect::Schedule => 8,
        Effect::Publish(panel) => {
            out.push(f64::from(u8::from(panel.is_some())));
            if let Some(panel) = panel {
                out.extend(panel.0.into_iter().map(f64::from));
            }
            9
        }
        Effect::IsEscape => 10,
        Effect::DefaultPrevented => 11,
        Effect::PreventDefault => 12,
        Effect::StopPropagation => 13,
    }
}
#[no_mangle]
pub extern "C" fn note_layers_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_layers_new() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.allocate() else {
            return 0;
        };
        r.owners.insert(id, Layers::new());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_layers_free(owner: u32) {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(layers) = r.owners.remove(&owner) {
            layers.dispose();
        }
        r.operations.retain(|_, op| op.owner != owner);
    });
}
#[no_mangle]
pub extern "C" fn note_layers_live(kind: u32) -> u32 {
    REGISTRY.with(|r| {
        let r = r.borrow();
        if kind == 0 {
            r.owners.len() as u32
        } else {
            r.operations.len() as u32
        }
    })
}
#[no_mangle]
pub extern "C" fn note_layers_operation(owner: u32, command: u32, layer: u32) -> u32 {
    let command = match command {
        0 => Command::Register,
        1 => Command::Changed(LayerId(layer)),
        2 => Command::Sync,
        3 => Command::OpenLayers,
        4 => Command::Escape,
        5 => Command::Outside,
        _ => return 0,
    };
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(layers) = r.owners.get(&owner) else {
            return 0;
        };
        let operation = layers.start(command);
        let Some(id) = r.allocate() else {
            return 0;
        };
        r.operations.insert(
            id,
            Buffer {
                owner,
                operation,
                started: false,
                values: Vec::new(),
                text: Vec::new(),
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_layers_text_push(id: u32, unit: u32) {
    REGISTRY.with(|r| {
        if let Some(op) = r.borrow_mut().operations.get_mut(&id) {
            op.text.push(unit as u16);
        }
    });
}
#[no_mangle]
pub extern "C" fn note_layers_advance(id: u32, kind: u32, value: u32) -> i32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(op) = r.operations.get_mut(&id) else {
            return -1;
        };
        op.values.clear();
        let reply = if !op.started {
            op.started = true;
            None
        } else {
            Some(match kind {
                0 => Reply::None,
                1 => Reply::Bool(value != 0),
                2 => Reply::Panel(if value != 0 {
                    Some(PanelName(std::mem::take(&mut op.text)))
                } else {
                    op.text.clear();
                    None
                }),
                3 => Reply::Thrown(value),
                _ => return -1,
            })
        };
        match op.operation.advance(reply) {
            Advance::Effect(e) => pack(e, &mut op.values),
            Advance::Complete(out) => {
                match out {
                    Outcome::None => (),
                    Outcome::Registered(id) => op.values.push(f64::from(id.0)),
                    Outcome::Layers(ids) => {
                        op.values.extend(ids.into_iter().map(|id| f64::from(id.0)))
                    }
                }
                0
            }
            Advance::Waiting => -1,
            Advance::Failed(e) => {
                op.values.push(match e {
                    Failure::Disposed => 1.0,
                    Failure::InvalidReply => 2.0,
                    Failure::UnknownLayer => 3.0,
                    Failure::MissingLayer => 4.0,
                    Failure::Exhausted => 5.0,
                    Failure::Host(_) => 6.0,
                });
                -1
            }
        }
    })
}
#[no_mangle]
pub extern "C" fn note_layers_value_len(id: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .map_or(0, |op| op.values.len() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_layers_value(id: u32, index: u32) -> f64 {
    REGISTRY.with(|r| {
        r.borrow()
            .operations
            .get(&id)
            .and_then(|op| op.values.get(index as usize))
            .copied()
            .unwrap_or(f64::NAN)
    })
}
#[no_mangle]
pub extern "C" fn note_layers_panel_len(owner: u32) -> i32 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&owner)
            .and_then(Layers::panel)
            .map_or(-1, |name| name.0.len() as i32)
    })
}
#[no_mangle]
pub extern "C" fn note_layers_panel_unit(owner: u32, index: u32) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .owners
            .get(&owner)
            .and_then(|owner| {
                owner
                    .state
                    .borrow()
                    .panel
                    .as_ref()
                    .and_then(|name| name.0.get(index as usize))
                    .copied()
            })
            .map_or(0, u32::from)
    })
}
#[no_mangle]
pub extern "C" fn note_layers_operation_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().operations.remove(&id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Clone)]
    struct Surface {
        open: bool,
        exclusive: bool,
        escape: bool,
        panel: Option<PanelName>,
        inside: bool,
        outside: bool,
    }
    impl Default for Surface {
        fn default() -> Self {
            Self {
                open: false,
                exclusive: true,
                escape: true,
                panel: None,
                inside: false,
                outside: false,
            }
        }
    }
    struct NativeHost {
        model: Layers,
        surfaces: Vec<Surface>,
        next: Surface,
        trace: Vec<Effect>,
        target: Option<LayerId>,
        escape: bool,
        prevented: bool,
        queue: usize,
        /// The next Schedule throws.
        refuse_schedule: bool,
    }
    impl NativeHost {
        fn new() -> Self {
            Self {
                model: Layers::new(),
                surfaces: Vec::new(),
                next: Surface::default(),
                trace: Vec::new(),
                target: None,
                escape: true,
                prevented: false,
                queue: 0,
                refuse_schedule: false,
            }
        }
        fn run(&mut self, c: Command) -> Result<Outcome, Failure> {
            self.model.clone().run(c, self)
        }
        fn register(&mut self, name: &str, exclusive: bool) -> LayerId {
            self.next = Surface {
                panel: Some(name.into()),
                exclusive,
                ..Surface::default()
            };
            match self.run(Command::Register).unwrap() {
                Outcome::Registered(id) => id,
                _ => panic!("register"),
            }
        }
        fn show(&mut self, id: LayerId) {
            self.surfaces[id.0 as usize - 1].open = true;
            self.run(Command::Changed(id)).unwrap();
        }
        fn flush(&mut self) {
            while self.queue > 0 {
                self.queue -= 1;
                self.run(Command::Sync).unwrap();
            }
        }
    }
    impl Host for NativeHost {
        fn effect(&mut self, e: Effect) -> Reply {
            self.trace.push(e.clone());
            match e {
                Effect::Registered(_) => {
                    self.surfaces.push(self.next.clone());
                    Reply::None
                }
                Effect::Open(id) => Reply::Bool(self.surfaces[id.0 as usize - 1].open),
                Effect::Flag { layer, flag } => {
                    let s = &self.surfaces[layer.0 as usize - 1];
                    Reply::Bool(match flag {
                        Flag::Exclusive => s.exclusive,
                        Flag::Escape => s.escape,
                        Flag::HasPanel => s.panel.is_some(),
                        Flag::HasInside => s.inside,
                        Flag::HasOutside => s.outside,
                    })
                }
                Effect::Panel(id) => Reply::Panel(self.surfaces[id.0 as usize - 1].panel.clone()),
                Effect::Close { layer, .. } | Effect::Outside(layer) => {
                    self.surfaces[layer.0 as usize - 1].open = false;
                    self.run(Command::Changed(layer)).unwrap();
                    Reply::None
                }
                Effect::Contains(layer) => Reply::Bool(self.target == Some(layer)),
                Effect::Schedule => {
                    if std::mem::take(&mut self.refuse_schedule) {
                        return Reply::Thrown(7);
                    }
                    self.queue += 1;
                    Reply::None
                }
                Effect::Publish(value) => {
                    assert_eq!(self.model.panel(), value);
                    Reply::None
                }
                Effect::IsEscape => Reply::Bool(self.escape),
                Effect::DefaultPrevented => Reply::Bool(self.prevented),
                Effect::PreventDefault => {
                    self.prevented = true;
                    Reply::None
                }
                Effect::StopPropagation => Reply::None,
            }
        }
    }
    #[test]
    fn exclusive_takeover_and_escape_focus_intent() {
        let mut h = NativeHost::new();
        let a = h.register("sound", true);
        let b = h.register("record", true);
        let menu = h.register("", false);
        h.show(a);
        assert_eq!(h.model.panel(), None);
        h.flush();
        h.show(b);
        h.flush();
        h.show(menu);
        h.flush();
        assert_eq!(h.model.panel(), Some("record".into()));
        assert!(h.trace.contains(&Effect::Close {
            layer: a,
            back: false
        }));
        h.run(Command::Escape).unwrap();
        h.flush();
        assert!(h.trace.contains(&Effect::Close {
            layer: menu,
            back: true
        }));
        assert!(h.surfaces[b.0 as usize - 1].open);
    }
    #[test]
    fn escape_snapshot_skips_modal_and_outside_closes_only_eligible() {
        let mut h = NativeHost::new();
        let tray = h.register("tray", false);
        let about = h.register("about", false);
        h.surfaces[0].inside = true;
        h.surfaces[1].escape = false;
        h.show(tray);
        h.show(about);
        assert_eq!(h.queue, 1);
        h.flush();
        h.run(Command::Escape).unwrap();
        h.flush();
        assert_eq!(h.model.panel(), Some("about".into()));
        h.show(tray);
        h.flush();
        h.target = Some(tray);
        h.run(Command::Outside).unwrap();
        assert!(h.surfaces[0].open);
        h.target = None;
        h.run(Command::Outside).unwrap();
        assert!(!h.surfaces[0].open);
        assert!(h.surfaces[1].open);
    }
    #[test]
    fn queue_failure_keeps_the_change_pending_and_schedules_again() {
        struct Throws;
        impl Host for Throws {
            fn effect(&mut self, e: Effect) -> Reply {
                match e {
                    Effect::Schedule => Reply::Thrown(17),
                    Effect::Registered(_) => Reply::None,
                    Effect::Open(_) => Reply::Bool(false),
                    _ => panic!("unexpected"),
                }
            }
        }
        let model = Layers::new();
        let mut h = Throws;
        let Outcome::Registered(id) = model.run(Command::Register, &mut h).unwrap() else {
            panic!()
        };
        assert_eq!(
            model.run(Command::Changed(id), &mut h),
            Err(Failure::Host(17))
        );
        // The change stays pending, and nothing claims a sync is queued: the
        // next change asks the host to schedule again.
        assert_eq!(
            model.run(Command::Changed(id), &mut h),
            Err(Failure::Host(17))
        );
        assert_eq!(model.state.borrow().pending, vec![id]);
        assert!(!model.state.borrow().scheduled);
    }
    #[test]
    fn open_callback_can_reenter_without_borrowing_or_duplicate_stack_entries() {
        let mut h = NativeHost::new();
        let id = h.register("play", false);
        h.show(id);
        let mut op = h.model.start(Command::Sync);
        assert_eq!(op.advance(None), Advance::Effect(Effect::Open(id)));
        h.run(Command::Changed(id)).unwrap();
        h.run(Command::Sync).unwrap();
        assert_eq!(
            op.advance(Some(Reply::Bool(true))),
            Advance::Effect(Effect::Open(id))
        );
        let mut reply = Some(Reply::Bool(true));
        loop {
            match op.advance(reply.take()) {
                Advance::Effect(e) => reply = Some(h.effect(e)),
                Advance::Complete(_) => break,
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(h.model.state.borrow().stack, vec![id]);
    }
    #[test]
    fn callback_error_keeps_prior_stack_commit() {
        let mut h = NativeHost::new();
        let id = h.register("sound", false);
        h.show(id);
        let mut op = h.model.start(Command::Sync);
        assert_eq!(op.advance(None), Advance::Effect(Effect::Open(id)));
        assert_eq!(
            op.advance(Some(Reply::Bool(true))),
            Advance::Effect(Effect::Flag {
                layer: id,
                flag: Flag::Exclusive
            })
        );
        assert_eq!(
            op.advance(Some(Reply::Thrown(9))),
            Advance::Failed(Failure::Host(9))
        );
        assert_eq!(h.model.state.borrow().stack, vec![id]);
        assert!(h.model.state.borrow().pending.is_empty());
    }
    #[test]
    fn terminal_disposal_invalidates_suspended_and_future_operations() {
        let mut h = NativeHost::new();
        let id = h.register("library", false);
        h.show(id);
        let mut op = h.model.start(Command::Sync);
        assert_eq!(op.advance(None), Advance::Effect(Effect::Open(id)));
        h.model.dispose();
        h.model.dispose();
        assert_eq!(
            op.advance(Some(Reply::Bool(true))),
            Advance::Failed(Failure::Disposed)
        );
        for c in [
            Command::Register,
            Command::Sync,
            Command::OpenLayers,
            Command::Escape,
            Command::Outside,
            Command::Changed(id),
        ] {
            assert_eq!(h.run(c), Err(Failure::Disposed));
        }
        assert_eq!(h.model.panel(), None);
        assert!(h.model.state.borrow().all.is_empty());
    }
    #[test]
    fn a_schedule_that_throws_leaves_the_next_change_free_to_schedule() {
        let mut h = NativeHost::new();
        let a = h.register("sound", true);
        h.surfaces[0].open = true;
        h.refuse_schedule = true;
        assert_eq!(h.run(Command::Changed(a)), Err(Failure::Host(7)));
        assert_eq!(h.queue, 0);
        // Before: `scheduled` stayed set and no change ever synced again.
        h.run(Command::Changed(a)).unwrap();
        assert_eq!(h.queue, 1);
        h.flush();
        assert_eq!(h.model.panel(), Some(PanelName::from("sound")));
    }
}

//! Shared scene catalog policy. The catalog's records remain host-owned and are
//! read lazily; comparison, clamp and ordered migration decisions live in Rust.
use crate::take::FieldValue;
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Command {
    Clamp {
        key: FieldValue,
        value: FieldValue,
    },
    ForSceneLooks {
        merged: FieldValue,
        id: FieldValue,
    },
    Migrate {
        merged: FieldValue,
        saved: FieldValue,
        defaults: FieldValue,
    },
    LookFor {
        scene: FieldValue,
        values: FieldValue,
    },
    SubjectFor {
        scene: FieldValue,
        values: FieldValue,
    },
    SubjectOption {
        scene: FieldValue,
        skip: FieldValue,
        option: FieldValue,
    },
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Effect {
    Spec(FieldValue),
    Scene(FieldValue),
    NewObject,
    Get {
        object: FieldValue,
        key: FieldValue,
    },
    Set {
        object: FieldValue,
        key: FieldValue,
        value: FieldValue,
    },
    Delete {
        object: FieldValue,
        key: FieldValue,
    },
    Assign {
        target: FieldValue,
        sources: Vec<FieldValue>,
    },
    Number(FieldValue),
    IndexOfValue {
        spec: FieldValue,
        value: FieldValue,
    },
    IndexOfField {
        spec: FieldValue,
        object: FieldValue,
        key: FieldValue,
    },
    IndexBeforeLength {
        index: u32,
        length: FieldValue,
    },
    ForIn(FieldValue),
    Next(FieldValue),
    HasOwn {
        object: FieldValue,
        key: FieldValue,
    },
    ForEachSubject {
        scene: FieldValue,
        skip: FieldValue,
    },
    InvokeLook(FieldValue),
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Reply {
    #[default]
    None,
    Value(FieldValue),
    Next(Option<FieldValue>),
    Bool(bool),
    Thrown(FieldValue),
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    None,
    Value(FieldValue),
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Failure {
    InvalidReply,
    Host(FieldValue),
}
#[derive(Default)]
struct Mailbox {
    effect: Option<Effect>,
    reply: Option<Reply>,
}
struct Await {
    mailbox: Rc<RefCell<Mailbox>>,
    effect: Option<Effect>,
}
impl Future for Await {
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
#[derive(Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Advance {
    Effect(Effect),
    Complete(Outcome),
    Failed(Failure),
    Waiting,
}
pub struct Operation {
    future: Pin<Box<dyn Future<Output = Result<Outcome, Failure>>>>,
    mailbox: Rc<RefCell<Mailbox>>,
    complete: bool,
}
impl Operation {
    pub fn new(command: Command) -> Self {
        let mailbox = Rc::new(RefCell::new(Mailbox::default()));
        let worker = Worker {
            mailbox: mailbox.clone(),
        };
        Self {
            future: Box::pin(async move { worker.execute(command).await }),
            mailbox,
            complete: false,
        }
    }
    pub fn advance(&mut self, reply: Option<Reply>) -> Advance {
        if self.complete {
            return Advance::Waiting;
        }
        if let Some(reply) = reply {
            self.mailbox.borrow_mut().reply = Some(reply);
        }
        let mut c = Context::from_waker(Waker::noop());
        match self.future.as_mut().poll(&mut c) {
            Poll::Ready(result) => {
                self.complete = true;
                match result {
                    Ok(value) => Advance::Complete(value),
                    Err(error) => Advance::Failed(error),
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
/// Native hosts own live records/iterators and implement platform object mechanics.
/// The same typed operations are used directly without a WASM/JSON boundary.
pub trait Host {
    fn effect(&mut self, effect: Effect) -> Reply;
}
pub fn run<H: Host>(command: Command, host: &mut H) -> Result<Outcome, Failure> {
    let mut op = Operation::new(command);
    let mut reply = None;
    loop {
        match op.advance(reply.take()) {
            Advance::Effect(effect) => reply = Some(host.effect(effect)),
            Advance::Complete(out) => return Ok(out),
            Advance::Failed(error) => return Err(error),
            Advance::Waiting => return Err(Failure::InvalidReply),
        }
    }
}
struct Worker {
    mailbox: Rc<RefCell<Mailbox>>,
}
impl Worker {
    async fn ask(&self, effect: Effect) -> Result<Reply, Failure> {
        match (Await {
            mailbox: self.mailbox.clone(),
            effect: Some(effect),
        })
        .await
        {
            Reply::Thrown(value) => Err(Failure::Host(value)),
            reply => Ok(reply),
        }
    }
    async fn unit(&self, effect: Effect) -> Result<(), Failure> {
        match self.ask(effect).await? {
            Reply::None => Ok(()),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn value(&self, effect: Effect) -> Result<FieldValue, Failure> {
        match self.ask(effect).await? {
            Reply::Value(value) => Ok(value),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn get(&self, object: FieldValue, key: FieldValue) -> Result<FieldValue, Failure> {
        self.value(Effect::Get { object, key }).await
    }
    async fn set(
        &self,
        object: FieldValue,
        key: FieldValue,
        value: FieldValue,
    ) -> Result<(), Failure> {
        self.unit(Effect::Set { object, key, value }).await
    }
    async fn assign(&self, target: FieldValue, sources: Vec<FieldValue>) -> Result<(), Failure> {
        self.unit(Effect::Assign { target, sources }).await
    }
    async fn delete(&self, object: FieldValue, key: &str) -> Result<(), Failure> {
        self.unit(Effect::Delete {
            object,
            key: text(key),
        })
        .await
    }
    async fn number(&self, value: FieldValue) -> Result<f64, Failure> {
        match self.value(Effect::Number(value)).await? {
            FieldValue::Number(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn index_before(&self, index: u32, length: FieldValue) -> Result<bool, Failure> {
        if let FieldValue::Number(v) = length {
            return Ok(f64::from(index) < v);
        }
        match self
            .ask(Effect::IndexBeforeLength { index, length })
            .await?
        {
            Reply::Bool(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn next(&self, iterator: &FieldValue) -> Result<Option<FieldValue>, Failure> {
        match self.ask(Effect::Next(iterator.clone())).await? {
            Reply::Next(key) => Ok(key),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn has_own(&self, object: FieldValue, key: FieldValue) -> Result<bool, Failure> {
        match self.ask(Effect::HasOwn { object, key }).await? {
            Reply::Bool(v) => Ok(v),
            _ => Err(Failure::InvalidReply),
        }
    }
    async fn looks(&self, merged: FieldValue, id: FieldValue) -> Result<Vec<FieldValue>, Failure> {
        let worlds = self.get(merged.clone(), text("worlds")).await?;
        let look = if worlds.truthy() {
            let worlds = self.get(merged.clone(), text("worlds")).await?;
            self.get(worlds, id).await?
        } else {
            worlds
        };
        Ok(vec![merged, look])
    }
    async fn retire(&self, merged: &FieldValue, defaults: &FieldValue) -> Result<(), Failure> {
        let ground = self.get(defaults.clone(), text("ground")).await?;
        self.set(merged.clone(), text("ground"), ground).await?;
        let world = self.get(defaults.clone(), text("world")).await?;
        self.set(merged.clone(), text("world"), world).await
    }
    async fn is(&self, object: &FieldValue, key: &str, value: &str) -> Result<bool, Failure> {
        Ok(text_is(&self.get(object.clone(), text(key)).await?, value))
    }
    async fn flag(&self, object: &FieldValue, key: &str) -> Result<bool, Failure> {
        Ok(self.get(object.clone(), text(key)).await?.truthy())
    }
    async fn set_text(&self, object: &FieldValue, key: &str, value: &str) -> Result<(), Failure> {
        self.set(object.clone(), text(key), text(value)).await
    }
    async fn option_valid(&self, key: &str, object: &FieldValue) -> Result<bool, Failure> {
        // SPECS[key].options.indexOf is captured before the value getter.
        let spec = self.value(Effect::Spec(text(key))).await?;
        let out = self
            .value(Effect::IndexOfField {
                spec,
                object: object.clone(),
                key: text(key),
            })
            .await?;
        Ok(!strict_equal(&out, &FieldValue::Number(-1.0)))
    }
    async fn fallback(&self, key: &str) -> Result<FieldValue, Failure> {
        let spec = self.value(Effect::Spec(text(key))).await?;
        self.get(spec, text("fallback")).await
    }
    async fn migrate(
        &self,
        m: FieldValue,
        s: FieldValue,
        d: FieldValue,
    ) -> Result<FieldValue, Failure> {
        // Append-only scene migrations, in the original eighteen-step order.
        for look in self.looks(m.clone(), text("signal")).await? {
            if look.truthy() && !self.is(&look, "signalSource", "portfolio").await? {
                self.set_text(&look, "signalSource", "portfolio").await?;
            }
        }
        if self.is(&m, "ground", "spectrum").await?
            || self.is(&m, "world", "spectrum").await?
            || self.is(&m, "ground", "liquid").await?
            || self.is(&m, "world", "liquid").await?
        {
            self.retire(&m, &d).await?;
        }
        if self.flag(&m, "worlds").await? {
            for key in ["spectrum", "liquid"] {
                let worlds = self.get(m.clone(), text("worlds")).await?;
                self.delete(worlds, key).await?;
            }
        }
        for key in [
            "liquidMotion",
            "liquidClarity",
            "liquidColor",
            "spectrumSpread",
            "spectrumAfterglow",
        ] {
            self.delete(m.clone(), key).await?;
        }
        if self.is(&m, "ground", "shapes").await? {
            self.set_text(&m, "ground", "overflow").await?;
            self.set_text(&m, "world", "overflow").await?;
            self.set_text(&m, "overflowContent", "balls").await?;
        }
        if self.is(&m, "ground", "paper").await? || self.is(&m, "world", "paper").await? {
            self.set_text(&m, "ground", "ink").await?;
            self.set_text(&m, "world", "ink").await?;
        }
        if self.is(&m, "ground", "sketch").await? || self.is(&m, "world", "sketch").await? {
            self.retire(&m, &d).await?;
        }
        if self.is(&m, "ground", "daydream").await? || self.is(&m, "world", "daydream").await? {
            self.retire(&m, &d).await?;
        }
        if self.flag(&m, "worlds").await? {
            let worlds = self.get(m.clone(), text("worlds")).await?;
            self.delete(worlds, "daydream").await?;
        }
        for key in [
            "daydreamStock",
            "daydreamWarmth",
            "daydreamBreeze",
            "daydreamExposure",
            "daydreamFilm",
            "daydreamDepth",
            "daydreamSpread",
        ] {
            self.delete(m.clone(), key).await?;
        }
        let content = if self.is(&m, "overflowContent", "balls").await? {
            "balls"
        } else {
            "tim"
        };
        self.set_text(&m, "overflowContent", content).await?;
        // Legacy repair. A scene switch used to write world, ground and walkMode one
        // at a time, so an interrupted one could leave them disagreeing. The switch
        // is now one transaction (app_settings `Selection`); these steps stay so
        // settings saved by older builds still load.
        let mode = if self.is(&m, "walkMode", "overflow").await? {
            "overflow"
        } else {
            "nature"
        };
        self.set_text(&m, "walkMode", mode).await?;
        if self.is(&m, "ground", "skate").await? && self.is(&m, "walkMode", "overflow").await? {
            self.set_text(&m, "ground", "overflow").await?;
            self.set_text(&m, "world", "overflow").await?;
        }
        if self.flag(&m, "worlds").await? {
            let worlds = self.get(m.clone(), text("worlds")).await?;
            if self.flag(&worlds, "skate").await? {
                let worlds = self.get(m.clone(), text("worlds")).await?;
                let skate = self.get(worlds, text("skate")).await?;
                if self.is(&skate, "walkMode", "overflow").await? {
                    let worlds = self.get(m.clone(), text("worlds")).await?;
                    if !self.flag(&worlds, "overflow").await? {
                        let target = self.get(m.clone(), text("worlds")).await?;
                        let next = self.value(Effect::NewObject).await?;
                        let worlds = self.get(m.clone(), text("worlds")).await?;
                        let skate = self.get(worlds, text("skate")).await?;
                        let ground = self.value(Effect::NewObject).await?;
                        self.set_text(&ground, "ground", "overflow").await?;
                        self.assign(next.clone(), vec![skate, ground]).await?;
                        self.set(target, text("overflow"), next).await?;
                    }
                }
            }
        }
        // Nature (skate) is retired (2026-11-19); its Dance Floor saves moved above.
        if self.is(&m, "ground", "skate").await? || self.is(&m, "world", "skate").await? {
            self.retire(&m, &d).await?;
        }
        if self.flag(&m, "worlds").await? {
            let worlds = self.get(m.clone(), text("worlds")).await?;
            self.delete(worlds, "skate").await?;
        }
        // Ink (and its old name Paper) left the app (2026-11-14): its saves
        // take the default visual and its remembered settings go (B9, second
        // audit: this repair lived in main.ts, read from the raw save).
        for id in ["ink", "paper"] {
            if self.is(&m, "ground", id).await? || self.is(&m, "world", id).await? {
                self.retire(&m, &d).await?;
            }
            if self.flag(&m, "worlds").await? {
                let worlds = self.get(m.clone(), text("worlds")).await?;
                self.delete(worlds, id).await?;
            }
        }
        for key in [
            "walkSpeed",
            "trekCharacter",
            "trekStyle",
            "trekTime",
            "trekWeather",
        ] {
            self.delete(m.clone(), key).await?;
        }
        if !self.flag(&s, "roomLightV2").await? {
            for look in self.looks(m.clone(), text("pool")).await? {
                if look.truthy() {
                    let room = self.get(look.clone(), text("roomLight")).await?;
                    if matches!(room, FieldValue::Undefined)
                        || strict_equal(
                            &self.get(look.clone(), text("roomLight")).await?,
                            &FieldValue::Number(1.0),
                        )
                    {
                        let value = self.get(d.clone(), text("roomLight")).await?;
                        self.set(look, text("roomLight"), value).await?;
                    }
                }
            }
            self.set(m.clone(), text("roomLightV2"), FieldValue::Bool(true))
                .await?;
        }
        if !self.option_valid("pet", &m).await? {
            let value = self.fallback("pet").await?;
            self.set(m.clone(), text("pet"), value).await?;
        }
        for flag in ["printV2", "printV3"] {
            if !self.flag(&s, flag).await? {
                let value = self.get(d.clone(), text("print")).await?;
                self.set(m.clone(), text("print"), value).await?;
                self.set(m.clone(), text(flag), FieldValue::Bool(true))
                    .await?;
            }
        }
        // Legacy repair: water was a ground of its own before it became Galaxy's
        // flow preset; old records still name it.
        if self.is(&m, "ground", "water").await? {
            self.set_text(&m, "ground", "dark").await?;
            self.set_text(&m, "preset", "flow").await?;
        }
        if !self.flag(&s, "flowColorV1").await? {
            for look in self.looks(m.clone(), text("cloud")).await? {
                if look.truthy()
                    && self.is(&look, "preset", "flow").await?
                    && self.is(&look, "colorMode", "spectrum").await?
                {
                    self.set_text(&look, "colorMode", "primary").await?;
                }
            }
            self.set(m.clone(), text("flowColorV1"), FieldValue::Bool(true))
                .await?;
        }
        if !self.flag(&s, "poolOpeningV1").await? {
            for look in self.looks(m.clone(), text("prism")).await? {
                if look.truthy()
                    && self.is(&look, "prismObject", "logo").await?
                    && self.is(&look, "prismLighting", "daylight").await?
                {
                    self.set_text(&look, "prismLighting", "warm").await?;
                }
            }
        }
        for look in self.looks(m.clone(), text("prism")).await? {
            if look.truthy() {
                if !self.option_valid("prismObject", &look).await? {
                    let value = self.fallback("prismObject").await?;
                    self.set(look.clone(), text("prismObject"), value).await?;
                }
                if !self.option_valid("prismLighting", &look).await? {
                    let value = self.get(d.clone(), text("prismLighting")).await?;
                    self.set(look.clone(), text("prismLighting"), value).await?;
                }
                if !self.option_valid("prismMaterial", &look).await? {
                    let value = self.fallback("prismMaterial").await?;
                    self.set(look, text("prismMaterial"), value).await?;
                }
            }
        }
        if !self.flag(&s, "constellationLogoV1").await? {
            for look in self.looks(m.clone(), text("constellation")).await? {
                if look.truthy() && self.is(&look, "constellationCenter", "tim").await? {
                    self.set_text(&look, "constellationCenter", "logo").await?;
                }
            }
            self.set(
                m.clone(),
                text("constellationLogoV1"),
                FieldValue::Bool(true),
            )
            .await?;
        }
        Ok(m)
    }
    async fn option_values(
        &self,
        subject: FieldValue,
        option: FieldValue,
    ) -> Result<FieldValue, Failure> {
        let values = self.get(option.clone(), text("values")).await?;
        if values.truthy() {
            return self.get(option, text("values")).await;
        }
        let result = self.value(Effect::NewObject).await?;
        let key = self.get(subject, text("key")).await?;
        let value = self.get(option, text("value")).await?;
        self.set(result.clone(), key, value).await?;
        Ok(result)
    }
    async fn matches(
        &self,
        want: FieldValue,
        values: &FieldValue,
        skip: Option<&FieldValue>,
    ) -> Result<bool, Failure> {
        let iterator = self.value(Effect::ForIn(want.clone())).await?;
        while let Some(key) = self.next(&iterator).await? {
            if let Some(skip) = skip {
                if !self.has_own(want.clone(), key.clone()).await?
                    || self.get(skip.clone(), key.clone()).await?.truthy()
                {
                    continue;
                }
            }
            let a = self.get(want.clone(), key.clone()).await?;
            let b = self.get(values.clone(), key).await?;
            if !same(&a, &b) {
                return Ok(false);
            }
        }
        Ok(true)
    }
    async fn execute(self, command: Command) -> Result<Outcome, Failure> {
        match command {
            Command::Clamp { key, value } => {
                let spec = self.value(Effect::Spec(key)).await?;
                let out = if !spec.truthy() || matches!(value, FieldValue::Undefined) {
                    value
                } else if self.flag(&spec, "fixed").await? {
                    self.get(spec, text("default")).await?
                } else if matches!(
                    self.get(spec.clone(), text("min")).await?,
                    FieldValue::Number(_)
                ) {
                    if let FieldValue::Number(v) = value {
                        if v.is_finite() {
                            let max = self.get(spec.clone(), text("max")).await?;
                            let min = self.get(spec, text("min")).await?;
                            let lower = js_max(self.number(min).await?, v);
                            FieldValue::Number(js_min(self.number(max).await?, lower))
                        } else {
                            FieldValue::Undefined
                        }
                    } else {
                        FieldValue::Undefined
                    }
                } else if self.flag(&spec, "options").await? {
                    let index = self
                        .value(Effect::IndexOfValue {
                            spec,
                            value: value.clone(),
                        })
                        .await?;
                    if strict_equal(&index, &FieldValue::Number(-1.0)) {
                        FieldValue::Undefined
                    } else {
                        value
                    }
                } else {
                    value
                };
                Ok(Outcome::Value(out))
            }
            Command::ForSceneLooks { merged, id } => {
                for look in self.looks(merged, id).await? {
                    if look.truthy() {
                        self.unit(Effect::InvokeLook(look)).await?;
                    }
                }
                Ok(Outcome::None)
            }
            Command::Migrate {
                merged,
                saved,
                defaults,
            } => self
                .migrate(merged, saved, defaults)
                .await
                .map(Outcome::Value),
            Command::SubjectOption {
                scene,
                skip,
                option,
            } => {
                let subject = self.get(scene, text("subject")).await?;
                let want = self.option_values(subject, option).await?;
                let iterator = self.value(Effect::ForIn(want)).await?;
                while let Some(key) = self.next(&iterator).await? {
                    self.set(skip.clone(), key, FieldValue::Bool(true)).await?;
                }
                Ok(Outcome::None)
            }
            Command::LookFor { scene, values } => {
                let scene = self.value(Effect::Scene(scene)).await?;
                if !scene.truthy() || !values.truthy() {
                    return Ok(Outcome::Value(FieldValue::Null));
                }
                let skip = self.value(Effect::NewObject).await?;
                if self.flag(&scene, "subject").await? {
                    let subject = self.get(scene.clone(), text("subject")).await?;
                    let key = self.get(subject, text("key")).await?;
                    self.set(skip.clone(), key, FieldValue::Bool(true)).await?;
                    self.unit(Effect::ForEachSubject {
                        scene: scene.clone(),
                        skip: skip.clone(),
                    })
                    .await?;
                }
                let mut i = 0u32;
                loop {
                    let looks = self.get(scene.clone(), text("looks")).await?;
                    let len = self.get(looks, text("length")).await?;
                    if !self.index_before(i, len).await? {
                        break;
                    }
                    let looks = self.get(scene.clone(), text("looks")).await?;
                    let look = self.get(looks, FieldValue::Number(f64::from(i))).await?;
                    let want = self.get(look, text("values")).await?;
                    if self.matches(want, &values, Some(&skip)).await? {
                        let looks = self.get(scene.clone(), text("looks")).await?;
                        let look = self.get(looks, FieldValue::Number(f64::from(i))).await?;
                        return self.get(look, text("id")).await.map(Outcome::Value);
                    }
                    i = i.checked_add(1).ok_or(Failure::InvalidReply)?;
                }
                Ok(Outcome::Value(FieldValue::Null))
            }
            Command::SubjectFor { scene, values } => {
                let scene = self.value(Effect::Scene(scene)).await?;
                if !scene.truthy() || !self.flag(&scene, "subject").await? || !values.truthy() {
                    return Ok(Outcome::Value(FieldValue::Null));
                }
                let subject = self.get(scene.clone(), text("subject")).await?;
                let options = self.get(subject, text("options")).await?;
                let mut i = 0u32;
                loop {
                    let len = self.get(options.clone(), text("length")).await?;
                    if !self.index_before(i, len).await? {
                        break;
                    }
                    let subject = self.get(scene.clone(), text("subject")).await?;
                    let option = self
                        .get(options.clone(), FieldValue::Number(f64::from(i)))
                        .await?;
                    let want = self.option_values(subject, option).await?;
                    if self.matches(want, &values, None).await? {
                        let option = self
                            .get(options.clone(), FieldValue::Number(f64::from(i)))
                            .await?;
                        return self.get(option, text("value")).await.map(Outcome::Value);
                    }
                    i = i.checked_add(1).ok_or(Failure::InvalidReply)?;
                }
                Ok(Outcome::Value(FieldValue::Null))
            }
        }
    }
}
fn text(v: &str) -> FieldValue {
    FieldValue::text(v)
}
fn text_is(value: &FieldValue, text: &str) -> bool {
    matches!(value,FieldValue::Text(v) if v.iter().copied().eq(text.encode_utf16()))
}
fn strict_equal(a: &FieldValue, b: &FieldValue) -> bool {
    match (a, b) {
        (FieldValue::Reference(a), FieldValue::Reference(b)) => a.id == b.id,
        _ => a == b,
    }
}
/// Scene matching's exact original tolerance, without finite-value widening.
pub fn same(a: &FieldValue, b: &FieldValue) -> bool {
    match a {
        FieldValue::Number(a) => matches!(b,FieldValue::Number(b) if (*a-*b).abs()<=0.001),
        _ => strict_equal(a, b),
    }
}
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a.min(b)
    }
}
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() && b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a.max(b)
    }
}
#[derive(Default)]
struct Buffer {
    input: Vec<u8>,
    output: Vec<u8>,
    operation: Option<Operation>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    buffers: BTreeMap<u32, Buffer>,
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
#[derive(Deserialize)]
struct Request {
    command: Option<Command>,
    reply: Option<Reply>,
}
#[no_mangle]
pub extern "C" fn note_scene_catalog_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_scene_catalog_request() -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        r.next = r
            .next
            .checked_add(1)
            .expect("scene catalog handles exhausted");
        let id = r.next;
        r.buffers.insert(id, Buffer::default());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_scene_catalog_input(id: u32, len: u32) -> usize {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.buffers.get_mut(&id) else {
            return 0;
        };
        b.input.resize(len as usize, 0);
        b.input.as_mut_ptr() as usize
    })
}
#[no_mangle]
pub extern "C" fn note_scene_catalog_step(id: u32) -> u32 {
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.buffers.get_mut(&id) else {
            return 0;
        };
        let Ok(request) = serde_json::from_slice::<Request>(&b.input) else {
            return 0;
        };
        if let Some(command) = request.command {
            b.operation = Some(Operation::new(command));
        }
        let Some(operation) = b.operation.as_mut() else {
            return 0;
        };
        let out = operation.advance(request.reply);
        let Ok(output) = serde_json::to_vec(&out) else {
            return 0;
        };
        b.output = output;
        1
    })
}
#[no_mangle]
pub extern "C" fn note_scene_catalog_output(id: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .buffers
            .get(&id)
            .map_or(0, |b| b.output.as_ptr() as usize)
    })
}
#[no_mangle]
pub extern "C" fn note_scene_catalog_output_len(id: u32) -> usize {
    REGISTRY.with(|r| r.borrow().buffers.get(&id).map_or(0, |b| b.output.len()))
}
#[no_mangle]
pub extern "C" fn note_scene_catalog_request_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().buffers.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_scene_catalog_live_requests() -> usize {
    REGISTRY.with(|r| r.borrow().buffers.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::take::HostReference;
    use serde_json::{json, Value};
    struct NativeHost {
        objects: Vec<Vec<(String, FieldValue)>>,
        specs: FieldValue,
        scenes: FieldValue,
        iterators: BTreeMap<u32, std::vec::IntoIter<FieldValue>>,
        next_iterator: u32,
        calls: Vec<String>,
        visited: Vec<FieldValue>,
        replace_worlds: Option<(FieldValue, FieldValue)>,
        failure: Option<&'static str>,
    }
    impl NativeHost {
        fn new() -> Self {
            let mut h = Self {
                objects: vec![],
                specs: FieldValue::Undefined,
                scenes: FieldValue::Undefined,
                iterators: BTreeMap::new(),
                next_iterator: 1_000_000,
                calls: vec![],
                visited: vec![],
                replace_worlds: None,
                failure: None,
            };
            h.specs = h.import(json!({
                "tone":{"default":0.4,"min":0,"max":1},"fixed":{"default":"fixed","fixed":true},
                "pet":{"options":["ducks","ball"],"fallback":"ducks"},
                "prismObject":{"options":["logo","heart"],"fallback":"logo"},
                "prismLighting":{"options":["warm","cool"]},
                "prismMaterial":{"options":["metal","glass"],"fallback":"metal"}
            }));
            h.scenes=h.import(json!({"test":{"looks":[{"id":"first","values":{"tone":0.5,"subject":"ignored"}},{"id":"second","values":{"tone":0.9}}],"subject":{"key":"subject","options":[{"value":"one"},{"value":"two","values":{"extra":true}}]}}}));
            h
        }
        fn id(value: &FieldValue) -> usize {
            match value {
                FieldValue::Reference(v) => v.id as usize,
                _ => panic!("native record expected"),
            }
        }
        fn key(value: &FieldValue) -> String {
            match value {
                FieldValue::Text(v) => String::from_utf16_lossy(v),
                FieldValue::Number(v) => v.to_string(),
                _ => panic!("native key expected"),
            }
        }
        fn object(&mut self, fields: Vec<(String, FieldValue)>) -> FieldValue {
            let id = self.objects.len() as u32;
            self.objects.push(fields);
            FieldValue::Reference(HostReference { id, truthy: true })
        }
        fn import(&mut self, value: Value) -> FieldValue {
            match value {
                Value::Null => FieldValue::Null,
                Value::Bool(v) => FieldValue::Bool(v),
                Value::Number(v) => FieldValue::Number(v.as_f64().unwrap()),
                Value::String(v) => text(&v),
                Value::Object(v) => {
                    let fields = v.into_iter().map(|(k, v)| (k, self.import(v))).collect();
                    self.object(fields)
                }
                Value::Array(v) => {
                    let length = v.len();
                    let mut fields = v
                        .into_iter()
                        .enumerate()
                        .map(|(i, v)| (i.to_string(), self.import(v)))
                        .collect::<Vec<_>>();
                    fields.push(("length".into(), FieldValue::Number(length as f64)));
                    self.object(fields)
                }
            }
        }
        fn get(&self, object: &FieldValue, key: &str) -> FieldValue {
            self.objects[Self::id(object)]
                .iter()
                .find(|(k, _)| k == key)
                .map_or(FieldValue::Undefined, |(_, v)| v.clone())
        }
        fn set(&mut self, object: &FieldValue, key: String, value: FieldValue) {
            let fields = &mut self.objects[Self::id(object)];
            if let Some((_, v)) = fields.iter_mut().find(|(k, _)| *k == key) {
                *v = value
            } else {
                fields.push((key, value));
            }
        }
        fn number(v: &FieldValue) -> f64 {
            match v {
                FieldValue::Number(v) => *v,
                FieldValue::Null => 0.0,
                FieldValue::Bool(v) => {
                    if *v {
                        1.0
                    } else {
                        0.0
                    }
                }
                FieldValue::Text(v) => String::from_utf16_lossy(v).parse().unwrap_or(f64::NAN),
                _ => f64::NAN,
            }
        }
        fn index(&self, spec: &FieldValue, value: &FieldValue) -> FieldValue {
            let options = self.get(spec, "options");
            let fields = &self.objects[Self::id(&options)];
            FieldValue::Number(
                fields
                    .iter()
                    .filter(|(k, _)| k != "length")
                    .position(|(_, v)| strict_equal(v, value))
                    .map_or(-1.0, |i| i as f64),
            )
        }
        fn result(result: Result<Outcome, Failure>) -> Reply {
            match result {
                Ok(Outcome::None) => Reply::None,
                Ok(Outcome::Value(v)) => Reply::Value(v),
                Err(Failure::Host(v)) => Reply::Thrown(v),
                _ => panic!("nested native policy failed"),
            }
        }
    }
    impl Host for NativeHost {
        fn effect(&mut self, effect: Effect) -> Reply {
            let name = match &effect {
                Effect::InvokeLook(_) => "callback",
                Effect::Delete { .. } => "delete",
                _ => "effect",
            };
            if self.failure == Some(name) {
                return Reply::Thrown(text("host failure"));
            }
            match effect {
                Effect::Spec(key) => Reply::Value(self.get(&self.specs, &Self::key(&key))),
                Effect::Scene(id) => Reply::Value(self.get(&self.scenes, &Self::key(&id))),
                Effect::NewObject => Reply::Value(self.object(vec![])),
                Effect::Get { object, key } => Reply::Value(self.get(&object, &Self::key(&key))),
                Effect::Set { object, key, value } => {
                    self.calls.push(format!("set:{}", Self::key(&key)));
                    self.set(&object, Self::key(&key), value);
                    Reply::None
                }
                Effect::Delete { object, key } => {
                    self.calls.push(format!("delete:{}", Self::key(&key)));
                    self.objects[Self::id(&object)].retain(|(k, _)| *k != Self::key(&key));
                    Reply::None
                }
                Effect::Assign { target, sources } => {
                    for source in sources {
                        for (key, value) in self.objects[Self::id(&source)].clone() {
                            self.set(&target, key, value);
                        }
                    }
                    Reply::None
                }
                Effect::Number(value) => Reply::Value(FieldValue::Number(Self::number(&value))),
                Effect::IndexOfValue { spec, value } => Reply::Value(self.index(&spec, &value)),
                Effect::IndexOfField { spec, object, key } => {
                    Reply::Value(self.index(&spec, &self.get(&object, &Self::key(&key))))
                }
                Effect::IndexBeforeLength { index, length } => {
                    Reply::Bool(f64::from(index) < Self::number(&length))
                }
                Effect::ForIn(object) => {
                    let keys = if matches!(object, FieldValue::Null | FieldValue::Undefined) {
                        vec![]
                    } else {
                        self.objects[Self::id(&object)]
                            .iter()
                            .map(|(k, _)| text(k))
                            .collect()
                    };
                    self.next_iterator += 1;
                    self.iterators.insert(self.next_iterator, keys.into_iter());
                    Reply::Value(FieldValue::Reference(HostReference {
                        id: self.next_iterator,
                        truthy: true,
                    }))
                }
                Effect::Next(iterator) => Reply::Next(
                    self.iterators
                        .get_mut(&(Self::id(&iterator) as u32))
                        .unwrap()
                        .next(),
                ),
                Effect::HasOwn { object, key } => Reply::Bool(
                    self.objects[Self::id(&object)]
                        .iter()
                        .any(|(k, _)| *k == Self::key(&key)),
                ),
                Effect::ForEachSubject { scene, skip } => {
                    let subject = self.get(&scene, "subject");
                    let options = self.get(&subject, "options");
                    let options = self.objects[Self::id(&options)]
                        .iter()
                        .filter(|(k, _)| k != "length")
                        .map(|(_, v)| v.clone())
                        .collect::<Vec<_>>();
                    for option in options {
                        let result = run(
                            Command::SubjectOption {
                                scene: scene.clone(),
                                skip: skip.clone(),
                                option,
                            },
                            self,
                        );
                        if let Reply::Thrown(value) = Self::result(result) {
                            return Reply::Thrown(value);
                        }
                    }
                    Reply::None
                }
                Effect::InvokeLook(look) => {
                    self.visited.push(look);
                    if let Some((merged, worlds)) = self.replace_worlds.take() {
                        self.set(&merged, "worlds".into(), worlds);
                    }
                    Reply::None
                }
            }
        }
    }
    fn outcome(value: Result<Outcome, Failure>) -> FieldValue {
        match value.unwrap() {
            Outcome::Value(v) => v,
            _ => panic!("value expected"),
        }
    }
    #[test]
    fn exact_matching_tolerance_keeps_nonfinite_and_type_boundaries() {
        assert!(same(&FieldValue::Number(0.0), &FieldValue::Number(0.001)));
        assert!(!same(
            &FieldValue::Number(0.0),
            &FieldValue::Number(f64::from_bits(0.001f64.to_bits() + 1))
        ));
        assert!(same(&FieldValue::Number(-0.0), &FieldValue::Number(0.0)));
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(!same(&FieldValue::Number(v), &FieldValue::Number(v)));
        }
        assert!(!same(&text("1"), &FieldValue::Number(1.0)));
        assert!(!same(&FieldValue::Number(1.0), &text("1")));
    }
    #[test]
    fn typed_native_clamps_finite_values_and_retains_unknown_values() {
        let mut h = NativeHost::new();
        assert_eq!(
            outcome(run(
                Command::Clamp {
                    key: text("tone"),
                    value: FieldValue::Number(9.0)
                },
                &mut h
            )),
            FieldValue::Number(1.0)
        );
        for value in [
            FieldValue::Number(f64::NAN),
            FieldValue::Number(f64::INFINITY),
            text("0.3"),
        ] {
            assert_eq!(
                outcome(run(
                    Command::Clamp {
                        key: text("tone"),
                        value
                    },
                    &mut h
                )),
                FieldValue::Undefined
            );
        }
        assert_eq!(
            outcome(run(
                Command::Clamp {
                    key: text("fixed"),
                    value: text("wrong")
                },
                &mut h
            )),
            text("fixed")
        );
        assert_eq!(
            outcome(run(
                Command::Clamp {
                    key: text("fixed"),
                    value: FieldValue::Undefined
                },
                &mut h
            )),
            FieldValue::Undefined
        );
        let object = h.object(vec![]);
        assert_eq!(
            outcome(run(
                Command::Clamp {
                    key: text("unknown"),
                    value: object.clone()
                },
                &mut h
            )),
            object
        );
        assert_eq!(
            outcome(run(
                Command::Clamp {
                    key: text("pet"),
                    value: text("ball")
                },
                &mut h
            )),
            text("ball")
        );
    }
    #[test]
    fn native_matching_excludes_subject_keys_and_keeps_first_match() {
        let mut h = NativeHost::new();
        let values = h.import(json!({"tone":0.5005,"subject":"one","extra":true}));
        assert_eq!(
            outcome(run(
                Command::LookFor {
                    scene: text("test"),
                    values: values.clone()
                },
                &mut h
            )),
            text("first")
        );
        assert_eq!(
            outcome(run(
                Command::SubjectFor {
                    scene: text("test"),
                    values
                },
                &mut h
            )),
            text("one")
        );
        assert_eq!(
            outcome(run(
                Command::SubjectFor {
                    scene: text("unknown"),
                    values: FieldValue::Null
                },
                &mut h
            )),
            FieldValue::Null
        );
    }
    #[test]
    fn callbacks_capture_inactive_look_before_first_reentrant_callback() {
        let mut h = NativeHost::new();
        let merged = h.import(json!({"worlds":{"pool":{"tone":0.7}}}));
        let worlds = h.get(&merged, "worlds");
        let expected = h.get(&worlds, "pool");
        let replacement = h.import(json!({"pool":{"tone":0.1}}));
        h.replace_worlds = Some((merged.clone(), replacement));
        run(
            Command::ForSceneLooks {
                merged: merged.clone(),
                id: text("pool"),
            },
            &mut h,
        )
        .unwrap();
        assert_eq!(h.visited, vec![merged, expected]);
    }
    #[test]
    fn a_save_on_a_retired_visual_takes_the_default_and_forgets_its_settings() {
        for (id, key) in [("ink", "world"), ("paper", "ground"), ("ink", "ground")] {
            let mut h = NativeHost::new();
            let merged = h.import(json!({"world": "galaxy", "ground": "galaxy", key: id, "worlds": {id: {"tone": 0.5}, "pool": {"roomLight": 1}}}));
            let saved = h.object(vec![]);
            let defaults = h.import(json!({"ground": "default", "world": "default"}));
            run(Command::Migrate { merged: merged.clone(), saved, defaults }, &mut h).unwrap();
            assert_eq!(h.get(&merged, "world"), text("default"), "{id} {key}");
            assert_eq!(h.get(&merged, "ground"), text("default"), "{id} {key}");
            let worlds = h.get(&merged, "worlds");
            assert_eq!(h.get(&worlds, id), FieldValue::Undefined, "{id}: its settings go");
            assert_ne!(h.get(&worlds, "pool"), FieldValue::Undefined, "others stay");
        }
        // Another visual's save keeps its own.
        let mut h = NativeHost::new();
        let merged = h.import(json!({"world": "pool", "ground": "pool", "worlds": {"pool": {"roomLight": 1}}}));
        let saved = h.object(vec![]);
        let defaults = h.import(json!({"ground": "default", "world": "default"}));
        run(Command::Migrate { merged: merged.clone(), saved, defaults }, &mut h).unwrap();
        assert_eq!(h.get(&merged, "world"), text("pool"));
    }
    #[test]
    fn ordered_native_migrations_preserve_live_objects_and_create_separate_overflow() {
        let mut h = NativeHost::new();
        let merged=h.import(json!({"world":"skate","ground":"skate","walkMode":"overflow","roomLight":1,"preset":"flow","colorMode":"spectrum","worlds":{"skate":{"walkMode":"overflow","tone":0.7},"pool":{"roomLight":1},"constellation":{"constellationCenter":"tim"}}}));
        let saved = h.object(vec![]);
        let defaults=h.import(json!({"ground":"default","world":"default","roomLight":0.8,"print":0.07,"prismLighting":"warm"}));
        assert_eq!(
            outcome(run(
                Command::Migrate {
                    merged: merged.clone(),
                    saved,
                    defaults
                },
                &mut h
            )),
            merged
        );
        assert_eq!(h.get(&merged, "ground"), text("overflow"));
        assert_eq!(h.get(&merged, "roomLight"), FieldValue::Number(0.8));
        assert_eq!(h.get(&merged, "colorMode"), text("primary"));
        let worlds = h.get(&merged, "worlds");
        assert_eq!(h.get(&worlds, "skate"), FieldValue::Undefined);
        let overflow = h.get(&worlds, "overflow");
        assert_eq!(h.get(&overflow, "tone"), FieldValue::Number(0.7));
        assert_eq!(h.get(&overflow, "ground"), text("overflow"));
        let constellation = h.get(&worlds, "constellation");
        assert_eq!(h.get(&constellation, "constellationCenter"), text("logo"));
        assert_eq!(h.calls.first().unwrap(), "set:signalSource");
    }
    #[test]
    fn host_failures_propagate_without_rolling_back_prior_mutations() {
        let mut h = NativeHost::new();
        let merged = h.object(vec![]);
        let saved = h.object(vec![]);
        let defaults = h.object(vec![]);
        h.failure = Some("delete");
        assert!(
            matches!(run(Command::Migrate{merged:merged.clone(),saved,defaults},&mut h),Err(Failure::Host(v))if v==text("host failure"))
        );
        assert_eq!(h.get(&merged, "signalSource"), text("portfolio"));
        h.failure = Some("callback");
        assert!(matches!(
            run(
                Command::ForSceneLooks {
                    merged,
                    id: text("pool")
                },
                &mut h
            ),
            Err(Failure::Host(_))
        ));
    }
}

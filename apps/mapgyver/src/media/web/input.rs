use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use golden_core::engine::NodeWaker;
use golden_io::WorkerNotifier;
use golden_video::web::{Button, Command, Connection, Input, Modifiers};
use uuid::Uuid;

use super::declarations::{Declaration, Values};
use super::runtime::Project;
use crate::media::protocol::ChannelId;

enum Action {
    Input(Input),
    Panel(Uuid, Input),
    Reload(u64),
}

/// Ordered browser input and the latest authored values for a Web Channel.
#[derive(Default)]
pub(crate) struct Controls(Mutex<State>);

#[derive(Default)]
struct State {
    position: [f64; 2],
    pending: VecDeque<Action>,
    reload_revision: u64,
    wake: Option<WorkerNotifier>,
    authoring: Option<NodeWaker>,
    panel: Option<(Uuid, Instant)>,
    project: Option<(Weak<Project>, ChannelId)>,
    active: bool,
    declaration: Option<Arc<Declaration>>,
    values: Values,
}

impl Controls {
    pub(in crate::media) fn declaration(&self) -> Option<Arc<Declaration>> {
        self.0
            .lock()
            .unwrap()
            .declaration
            .as_ref()
            .filter(|declaration| declaration.guard.is_current())
            .cloned()
    }

    pub(super) fn set_declaration(&self, declaration: Option<Arc<Declaration>>) {
        let mut state = self.0.lock().unwrap();
        let Some(declaration) = declaration.filter(|declaration| declaration.guard.is_current()) else {
            return;
        };
        let registered = !declaration.snapshot.declarations.is_empty();
        state.declaration = Some(declaration);
        if let Some(waker) = &state.authoring {
            let _ = waker.wake();
        }
        if registered
            && let Some((project, channel)) = &state.project
            && let Some(project) = project.upgrade()
        {
            project.finish_probe(*channel);
        }
    }

    pub(super) fn values(&self) -> Values {
        self.0.lock().unwrap().values.clone()
    }

    pub fn set_values(&self, values: Values) {
        let mut state = self.0.lock().unwrap();
        if state.values != values {
            state.values = values;
            if let Some(wake) = &state.wake {
                wake.notify();
            }
        }
    }

    pub fn activate(&self) {
        self.0.lock().unwrap().activate();
    }

    pub fn probe(&self) {
        let state = self.0.lock().unwrap();
        if let Some((project, channel)) = &state.project
            && let Some(project) = project.upgrade()
        {
            project.probe(*channel);
        }
    }

    pub fn bind(&self, wake: WorkerNotifier) {
        self.0.lock().unwrap().wake = Some(wake);
    }

    pub fn bind_authoring(&self, waker: NodeWaker) {
        self.0.lock().unwrap().authoring = Some(waker);
    }

    pub fn bind_project(&self, project: &Arc<Project>, channel: ChannelId) {
        let mut state = self.0.lock().unwrap();
        state.project = Some((Arc::downgrade(project), channel));
        if !state.pending.is_empty() {
            state.activate();
        }
    }

    pub fn deactivate(&self) {
        let mut state = self.0.lock().unwrap();
        if let Some((project, channel)) = &state.project
            && let Some(project) = project.upgrade()
        {
            project.set_interaction(*channel, false);
            project.finish_probe(*channel);
        }
        state.active = false;
        state.declaration = None;
        state.pending.clear();
        state.panel = None;
    }

    pub fn position(&self, position: [f64; 2]) {
        let mut state = self.0.lock().unwrap();
        state.position = position;
        if matches!(state.pending.back(), Some(Action::Input(Input::Move { .. }))) {
            state.pending.pop_back();
        }
        state.push(Action::Input(Input::Move {
            position,
            modifiers: Modifiers::default(),
            leaving: false,
        }));
        state.activate();
    }

    pub fn button(&self, button: Button, down: bool) {
        let mut state = self.0.lock().unwrap();
        let action = state.button(button, down);
        state.push(action);
        state.activate();
    }

    pub fn click(&self) {
        let mut state = self.0.lock().unwrap();
        for down in [true, false] {
            let action = state.button(Button::Left, down);
            state.push(action);
        }
        state.activate();
    }

    pub fn reload(&self) {
        let mut state = self.0.lock().unwrap();
        state.reload_revision = state.reload_revision.wrapping_add(1);
        let revision = state.reload_revision;
        state.push(Action::Reload(revision));
        state.activate();
    }

    pub(super) fn reload_revision(&self) -> u64 {
        self.0.lock().unwrap().reload_revision
    }

    /// Opening a page already navigates to the current source, replacing queued reloads.
    pub(super) fn opening(&self) -> u64 {
        let mut state = self.0.lock().unwrap();
        state.pending.retain(|action| !matches!(action, Action::Reload(_)));
        state.reload_revision
    }

    pub fn clear(&self) {
        let mut state = self.0.lock().unwrap();
        state.declaration = None;
        state.pending.clear();
        state.panel = None;
    }

    pub fn panel(&self, sender: Uuid, inputs: Vec<Input>) -> Result<(), String> {
        if inputs.len() > 16 || !inputs.iter().all(valid_panel_input) {
            return Err("Invalid Web interaction input".into());
        }
        let mut state = self.0.lock().unwrap();
        let expires = Instant::now() + Duration::from_secs(5);
        state.expire_panel();
        if state.panel.is_some_and(|(owner, _)| owner == sender) {
            state.panel = Some((sender, expires));
        }
        for input in inputs {
            if let Input::Focus { focused: true } = input {
                if let Some((owner, _)) = state.panel
                    && owner != sender
                {
                    state.release_panel(owner);
                }
                state.panel = Some((sender, expires));
            }
            if state.panel.is_some_and(|(owner, _)| owner == sender) {
                if let Input::Focus { focused: false } = input {
                    state.panel = None;
                }
                state.push(Action::Panel(sender, input));
            } else if state.panel.is_none() && matches!(input, Input::Move { .. } | Input::Wheel { .. }) {
                state.push(Action::Panel(sender, input));
            }
        }
        if !state.pending.is_empty() {
            state.activate();
        }
        Ok(())
    }

    /// Returns the reload revision when sent. Later actions wait for the next main-frame load.
    pub fn send(&self, pipe: &Connection, page: Uuid) -> Result<Option<u64>, ()> {
        let mut state = self.0.lock().unwrap();
        state.expire_panel();
        let mut sent = 0;
        for _ in 0..8 {
            let Some(action) = state.pending.front() else { break };
            let reload = match action {
                Action::Reload(revision) => Some(*revision),
                _ => None,
            };
            let command = match action {
                Action::Reload(_) => Command::Reload { page },
                Action::Input(input) | Action::Panel(_, input) => Command::Input {
                    page,
                    input: input.clone(),
                },
            };
            match pipe.send(command) {
                Ok(()) => {
                    state.pending.pop_front();
                    if reload.is_some() {
                        return Ok(reload);
                    }
                    sent += 1;
                }
                Err(std::sync::mpsc::TrySendError::Full(_)) => break,
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return Err(()),
            }
        }
        if sent == 8
            && !state.pending.is_empty()
            && let Some(wake) = &state.wake
        {
            wake.notify();
        }
        Ok(None)
    }
}

impl State {
    fn activate(&mut self) {
        if !self.active
            && let Some((project, channel)) = &self.project
            && let Some(project) = project.upgrade()
        {
            self.active = project.set_interaction(*channel, true);
        }
    }

    fn expire_panel(&mut self) {
        if let Some((sender, expires)) = self.panel
            && Instant::now() >= expires
        {
            self.release_panel(sender);
        }
    }

    fn release_panel(&mut self, sender: Uuid) {
        self.panel = None;
        self.pending
            .retain(|action| !matches!(action, Action::Panel(owner, _) if *owner == sender));
        self.push(Action::Input(Input::Focus { focused: false }));
    }

    fn button(&self, button: Button, down: bool) -> Action {
        Action::Input(Input::Button {
            position: self.position,
            modifiers: Modifiers::default(),
            button,
            down,
            count: 1,
        })
    }

    fn push(&mut self, action: Action) {
        if self.pending.len() == 64 {
            self.pending.clear();
            self.pending.push_back(Action::Input(Input::Focus { focused: false }));
        }
        self.pending.push_back(action);
        if let Some(wake) = &self.wake {
            wake.notify()
        }
    }
}

fn valid_panel_input(input: &Input) -> bool {
    let position = |point: &[f64; 2]| point.iter().all(|value| (0.0..=1.0).contains(value));
    match input {
        Input::Move { position: point, .. } | Input::Wheel { position: point, .. } => position(point),
        Input::Button {
            position: point, count, ..
        } => position(point) && (1..=2).contains(count),
        Input::Key {
            windows_code,
            code,
            key,
            ..
        } => {
            *windows_code <= 255
                && (*windows_code != 0 || code.is_some())
                && code.as_ref().is_none_or(|code| {
                    (1..=32).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_alphanumeric())
                })
                && key
                    .as_ref()
                    .is_none_or(|key| (1..=32).contains(&key.len()) && !key.chars().any(char::is_control))
        }
        Input::Text { text } => text.len() <= 8192,
        Input::Focus { .. } => true,
    }
}

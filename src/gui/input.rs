use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Target {
    Past(Id),
    Process(Id),
    Pet(Id),
    Family(String),
    Frame(i64),
    Favorite(String),
    Pack(String),
    Story(Story),
    Lifetime(String, Id),
    Rule(String),
    Control(Action),
}

#[derive(Default)]
pub(super) struct Input {
    pub(super) painted: Option<Arc<Sample>>,
    pub(super) compact: Option<(String, Id)>,
    pub(super) compact_down: Option<(String, Id)>,
    version: u64,
    bindings: Vec<(usize, Target)>,
    pressed: Option<(Target, Option<Id>)>,
    pub(super) lost: bool,
    pub(super) group_changed: bool,
}

impl Stage {
    pub(super) fn invalidate(&mut self) {
        self.input.painted = None;
        self.hits.clear();
        self.input.bindings.clear();
        self.input.pressed = None;
        self.input.version = self.input.version.wrapping_add(1);
    }
    pub(super) fn row_target(&self, i: usize) -> Option<Target> {
        Some(match self.tab {
            Tab::Departed => Target::Past(self.browser.departed.get(i)?.0),
            Tab::Tree => {
                let row = self.list.rows.get(i)?;
                if let Some(id) = row.id {
                    Target::Process(id)
                } else {
                    Target::Family(row.key.clone()?)
                }
            }
            Tab::Summary => Target::Frame(self.summary.get(i)?.0),
            Tab::Diary => Target::Frame(self.journal.get(i)?.0),
            Tab::Feed => Target::Story(self.filtered().nth(i)?.clone()),
            Tab::Watches => {
                let rules = &self.cfg.watch;
                if let Some(key) = rules.families.get(i) {
                    Target::Rule(key.clone())
                } else {
                    let (boot, id) = rules.lifetimes.get(i - rules.families.len())?;
                    Target::Lifetime(boot.clone(), *id)
                }
            }
            Tab::Overview | Tab::Diagnosis => Target::Process(self.links.get(i)?.id?),
            Tab::Dex => Target::Favorite(self.dex.get(*self.discoveries().get(i)?)?.name.clone()),
            Tab::Packs => Target::Pack(self.packs.get(i)?.id.clone()),
            Tab::Options => Target::Control(Action::Key(*view::OPTIONS.get(i)?)),
            Tab::Preferences => Target::Control(Action::Preference(i)),
            _ => return None,
        })
    }
    pub(super) fn bind_rows(&mut self) {
        self.input.painted = if self.tab == Tab::Tree || self.selected.is_some() {
            Some(self.browser.frozen.as_ref().unwrap_or(&self.sample).clone())
        } else {
            None
        };
        self.input.version = self.input.version.wrapping_add(1);
        self.input.bindings.clear();
        self.input.group_changed = false;
        for index in 0..self.hits.len() {
            let Action::Row(i) = self.hits[index].action else {
                continue;
            };
            let target = self.row_target(i).unwrap_or(Target::Control(Action::Idle));
            self.hits[index].action = Action::Bound(self.input.version, self.input.bindings.len());
            self.input.bindings.push((i, target));
        }
    }
    pub(super) fn target(&self, a: Action) -> Option<Target> {
        match a {
            Action::Select(id) | Action::Group(id)
                if self.tab == Tab::Field && self.village.tool == Tool::Pet =>
            {
                Some(Target::Pet(id))
            }
            Action::Bound(version, slot) if version == self.input.version => {
                Some(self.input.bindings.get(slot)?.1.clone())
            }
            Action::Bound(..) | Action::Row(_) | Action::Idle => None,
            _ => Some(Target::Control(a)),
        }
    }
    pub(super) fn hit_action(&self) -> Option<Action> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.contains(self.cursor))
            .map(|h| h.action)
    }
    pub(super) fn press(&mut self) {
        self.input.compact_down = self.input.compact.clone();
        self.input.pressed = self
            .hit_action()
            .and_then(|a| self.target(a))
            .map(|t| (t, self.selected))
    }
    pub(super) fn release(&mut self) {
        let Some((pressed, selection)) = self.input.pressed.take() else {
            return;
        };
        if let Target::Pet(id) = pressed {
            if self.selected == selection
                && self.tab == Tab::Field
                && self.village.tool == Tool::Pet
                && self
                    .world
                    .cosmetic(self.ms(), self.cfg.reduced_motion, id)
                    .is_some()
            {
                self.pet(id);
            }
            return;
        }
        if let Some(a) = self.hit_action()
            && self.selected == selection
            && self.target(a).as_ref() == Some(&pressed)
        {
            self.action(a)
        } else {
            self.alert("The view changed. Choose the resident again.")
        }
    }
    pub(super) fn sample_changed(&mut self) {
        if matches!(
            self.input.pressed,
            Some((Target::Control(Action::Group(_)), _))
        ) {
            self.input.pressed = None;
            self.alert("Group changed. Choose it again.")
        }
        self.input.group_changed = true;
    }
    pub(super) fn perform(&mut self, t: Target) {
        match t {
            Target::Past(id) => self.past_profile(id),
            Target::Control(a) => self.action(a),
            Target::Process(id) => self.select(id),
            Target::Pet(id) => self.pet(id),
            Target::Family(key) => {
                if !self
                    .sample
                    .procs
                    .iter()
                    .any(|p| !p.stale && p.app.as_ref().is_some_and(|a| a.key == key))
                {
                    return self.alert("This family is no longer identified.");
                }
                self.rows();
                if let Some(i) = self
                    .list
                    .rows
                    .iter()
                    .position(|r| r.key.as_ref() == Some(&key))
                {
                    self.row = i;
                    self.input.lost = false;
                    self.fold();
                } else {
                    self.alert("This family is no longer identified.")
                }
            }
            Target::Frame(key) if key > 0 => self.rewind(Some(Destination::Key(key))),
            Target::Frame(_) => (),
            Target::Story(story) => {
                self.invalidate();
                self.story = Some(story)
            }
            Target::Favorite(name) => self.request(Job::Star(name)),
            Target::Pack(key) => self.request(Job::Activate(
                (self.active.as_ref() != Some(&key)).then_some(key),
            )),
            Target::Lifetime(boot, id) => {
                if let Some(i) = self
                    .cfg
                    .watch
                    .lifetimes
                    .iter()
                    .position(|(b, p)| *b == boot && *p == id)
                {
                    self.remove_watch(i + self.cfg.watch.families.len())
                }
            }
            Target::Rule(key) => {
                if let Some(i) = self.cfg.watch.families.iter().position(|k| *k == key) {
                    self.remove_watch(i)
                }
            }
        }
    }
    pub(super) fn activate(&mut self) {
        if self.companion {
            self.companion = false;
            return;
        }
        if self.browser.menu.is_some() {
            return self.menu_key('i');
        }
        if self.tab == Tab::Feed && self.story.is_some() {
            return self.follow_story();
        }
        if self.tab == Tab::Tree && self.input.lost && self.list_query == self.query {
            return self.alert("Selection lost. Choose a resident.");
        }
        let query_changed = self.tab == Tab::Tree && self.list_query != self.query;
        if !query_changed
            && let Some((_, target)) = self.input.bindings.iter().find(|(i, _)| *i == self.row)
        {
            return self.perform(target.clone());
        }
        if self.tab == Tab::Tree {
            self.rows();
        }
        if let Some(target) = self.row_target(self.row) {
            self.perform(target)
        }
    }
    pub(super) fn bound(&mut self, a: Action) {
        if let Some(target) = self.target(a) {
            self.perform(target)
        } else {
            self.alert("That view is no longer current.")
        }
    }
}

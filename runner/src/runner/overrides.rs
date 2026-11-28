//! The app's runtime colour choices (`setToken`, `setTokens`, `clearTokens`):
//! over the current mode's value, kept across launches.

use crate::bridge;
use crate::{DataSource, Runner};
use exact_plan::Value;
use std::{collections::BTreeMap, rc::Rc};

pub(in crate::runner) type Colours = BTreeMap<String, String>;
const TOKENS: &str = "exact.state.#tokens";

/// What a refused commit puts back of the window's design: the root font
/// and its size, the app tuple, the colour choices and whether they moved a
/// role the host paints.
pub(in crate::runner) struct DesignSaved(
    crate::runner::root_font::RootFont,
    f32,
    u32,
    Rc<Colours>,
    bool,
);

impl<D: DataSource> Runner<D> {
    pub(in crate::runner) fn design_saved(&self) -> DesignSaved {
        DesignSaved(
            self.root_font,
            self.kernel.root_font_size(),
            self.ids.theme.window,
            self.live.colours.clone(),
            self.live.roles_changed,
        )
    }

    pub(in crate::runner) fn restore_design(&mut self, saved: DesignSaved) {
        let DesignSaved(font, size, window, colours, roles_changed) = saved;
        self.root_font = font;
        let _ = self.kernel.set_root_font_size(size);
        self.ids.theme.window = window;
        self.replace_colours(colours);
        self.live.roles_changed = roles_changed;
    }

    fn colour_choice(&self, name: &str, text: &str) -> Option<String> {
        let plan = &self.plan;
        plan.theme
            .iter()
            .find(|r| r.kind == 0 && plan.str(r.name) == name)?;
        let _profiles = exact_kernel::style::profiled::declarations(
            plan.profiles
                .iter()
                .map(|r| (plan.str(r.name), plan.str(r.src), plan.str(r.intent))),
        );
        if text.trim_start().starts_with("color(--") && bridge::role_colour(text).is_some() {
            return Some(text.into());
        }
        let table = bridge::theme_table_at(plan, self.ids.theme.window);
        exact_forma::runtime_colour(
            text,
            |word| {
                table
                    .iter()
                    .find(|e| {
                        e.kind == exact_kernel::style::theme::Kind::Color && e.name.as_ref() == word
                    })
                    .map(|e| e.value.to_string())
            },
            |word| {
                let id = exact_kernel::style::roles::role(word)?;
                let role = exact_kernel::style::roles::role_of(id)?;
                Some(if exact_kernel::style::roles::is_css_system(role) {
                    role.name.into()
                } else {
                    format!("-exact-{}", role.name)
                })
            },
        )
    }

    pub(in crate::runner) fn restore_kept_tokens(&mut self) {
        if !crate::uses::overrides_tokens(&self.plan) {
            return;
        }
        if let Some(mut colours) = self
            .store
            .kept(TOKENS)
            .and_then(|bytes| serde_json::from_slice::<Colours>(bytes).ok())
        {
            colours.retain(|name, colour| self.colour_choice(name, colour).is_some());
            self.replace_colours(Rc::new(colours));
        }
    }

    pub(in crate::runner) fn token_command(&mut self, command: &str, args: &[Value]) {
        let pair = |fields: &[Value]| match fields {
            [name, value] => Some((
                name.as_str()?.to_owned(),
                self.colour_choice(name.as_str()?, value.as_str()?)?,
            )),
            _ => None,
        };
        let edits = match (command, args) {
            ("clearTokens", []) => Some(Vec::new()),
            ("setToken", fields) => pair(fields).map(|edit| vec![edit]),
            ("setTokens", [Value::List(items)]) => items
                .iter()
                .map(|item| match item {
                    Value::Record(fields) => pair(fields),
                    _ => None,
                })
                .collect(),
            _ => None,
        };
        let Some(edits) = edits else {
            self.log(format!(
                "{command} refused: expected colour tokens of this design and valid colours"
            ));
            return;
        };
        let colours = if command == "clearTokens" {
            self.store.forget_kept(TOKENS);
            Colours::new()
        } else {
            let mut colours = (*self.live.colours).clone();
            colours.extend(edits);
            self.store
                .keep(TOKENS, serde_json::to_vec(&colours).expect("string map"));
            colours
        };
        self.replace_colours(Rc::new(colours));
    }

    pub(in crate::runner) fn replace_colours(&mut self, next: Rc<Colours>) {
        if self.live.colours == next {
            return;
        }
        let _roles = self.bind_roles();
        let old = std::mem::replace(&mut self.live.colours, next);
        let mut moved = false;
        for row in &self.plan.theme {
            let name = self.plan.str(row.name);
            let alias = self.plan.str(row.alias);
            let choice = |map: &Colours| map.get(name).or_else(|| map.get(alias)).cloned();
            let value = choice(&self.live.colours);
            if value == choice(&old) {
                continue;
            }
            let slices: Vec<_> = if value.is_some() {
                Vec::new()
            } else {
                self.plan.theme_slices[row.slices.start as usize..][..row.slices.len as usize]
                    .iter()
                    .map(|r| self.plan.str(r.value))
                    .collect()
            };
            let value = value.as_deref().unwrap_or_else(|| self.plan.str(row.value));
            moved |= bridge::edit_token(&self.plan, name, value, &slices);
            if let Some((role, colour)) = exact_kernel::style::roles::role(self.plan.str(row.role))
                .zip(bridge::role_colour(value))
            {
                self.roles().set(&[(role, colour)]);
                self.live.roles_changed = true;
            }
        }
        if moved {
            self.design_moves += 1;
            self.ids.theme.moved = true;
        }
    }

    /// Whether a commit changed a colour that the host paints itself.
    pub fn take_roles_changed(&mut self) -> bool {
        std::mem::take(&mut self.live.roles_changed)
    }
}

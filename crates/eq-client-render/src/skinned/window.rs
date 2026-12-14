//! How a window binds the controls its skin draws. The toolkit draws a
//! control and asks its window what it is; the window answers with what the
//! toolkit should give it. The toolkit knows no window by name.
use super::{Area, Shows};
use crate::windows::WindowId;
use bevy::prelude::*;
use eq_client_assets::sidl;

/// Where a bound button is drawn: the skin's button, its place in the
/// window and the window it is in.
pub(crate) struct Site<'a> {
    pub(crate) button: &'a sidl::Button,
    pub(crate) area: Area,
    pub(crate) owner: WindowId,
}

/// How one window binds the controls its skin draws. A window answers only
/// for what it has; the toolkit's common controls answer for the rest.
pub(crate) trait SkinWindow: Send + Sync {
    /// What the skin's button with this id is, in this window; None for one
    /// the window does not know, which the toolkit's common buttons may.
    fn button(&self, _id: &str, _owner: WindowId) -> Option<Bound> {
        None
    }

    /// Whether the window leaves the skin's button with this id out
    /// altogether, as one the skin parks out of sight.
    fn leaves_out(&self, _id: &str) -> bool {
        false
    }
}

/// A window that binds nothing of its own.
pub(crate) struct Plain;

impl SkinWindow for Plain {}

/// What the window puts on the button's entity.
type Attach = Box<dyn Fn(&mut EntityCommands, &Site) + Send + Sync>;
/// What the window draws inside the button, in this ink, in place of the
/// skin's words.
type Inside = Box<dyn Fn(&mut ChildSpawnerCommands, &Site, Color) + Send + Sync>;

/// Which of the skin's pieces a button starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    /// Its normal piece.
    Normal,
    /// None of the skin's: the window draws its own picture as the button.
    Bare,
    /// A picture of the skin by name, or its normal piece without it.
    Named(&'static str),
}

/// How a button's words are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Words {
    Lit,
    /// Dim though the button does something.
    Dim,
    /// The button does nothing yet: drawn greyed out.
    Greyed,
}

/// What a button the skin draws is in the client, as its window says.
pub(crate) struct Bound {
    /// What it does, in words a test or a record can compare.
    what: String,
    words: Words,
    attach: Attach,
    inside: Option<Inside>,
    pub(crate) look: Look,
    /// The slot of a button the toolkit stacks where the skin gives it no
    /// place, as an effects window's buffs.
    pub(crate) stacked: Option<u32>,
    /// The hotbar slot whose empty face it shows.
    pub(crate) empty_face: Option<usize>,
    /// The fact it shows for: one of two buttons the skin keeps in one
    /// place.
    pub(crate) twin: Option<Shows>,
    /// Whether it starts unseen until its window shows it.
    pub(crate) hidden: bool,
    /// Whether the window sets its picture, so the skin's decal is never
    /// drawn under it.
    pub(crate) sets_picture: bool,
}

impl Bound {
    /// A button that does this: `attach` gives it its components.
    pub(crate) fn new(
        what: impl std::fmt::Debug,
        attach: impl Fn(&mut EntityCommands, &Site) + Send + Sync + 'static,
    ) -> Self {
        Self {
            what: format!("{what:?}"),
            words: Words::Lit,
            attach: Box::new(attach),
            inside: None,
            look: Look::Normal,
            stacked: None,
            empty_face: None,
            twin: None,
            hidden: false,
            sets_picture: false,
        }
    }

    /// A pressable button that carries this, which its window's systems
    /// read: the usual button.
    pub(crate) fn carries<C: Component + Clone + std::fmt::Debug>(component: C) -> Self {
        Self::new(component.clone(), move |drawn, site| {
            drawn.insert((
                Button,
                component.clone(),
                super::SkinButton(site.button.look.clone()),
            ));
        })
    }

    /// A pressable button that carries what this makes, for a component
    /// that cannot be copied.
    pub(crate) fn makes<C: Component>(
        what: impl std::fmt::Debug,
        make: impl Fn() -> C + Send + Sync + 'static,
    ) -> Self {
        Self::new(what, move |drawn, site| {
            drawn.insert((Button, make(), super::SkinButton(site.button.look.clone())));
        })
    }

    /// Gives it this too, after what it already gets.
    #[must_use]
    pub(crate) fn and<B: Bundle + Clone>(mut self, bundle: B) -> Self {
        let attach = self.attach;
        self.attach = Box::new(move |drawn, site| {
            attach(drawn, site);
            drawn.insert(bundle.clone());
        });
        self
    }

    /// A button the client does nothing with yet: greyed out.
    pub(crate) fn nothing() -> Self {
        Self {
            words: Words::Greyed,
            ..Self::new("Nothing", |_, _| ())
        }
    }

    /// What it does, in the words its window gave it.
    #[cfg(test)]
    pub(crate) fn what(&self) -> &str {
        &self.what
    }

    /// Whether it does nothing yet.
    pub(crate) const fn is_nothing(&self) -> bool {
        matches!(self.words, Words::Greyed)
    }

    /// Whether its words are drawn dim.
    pub(crate) const fn is_dim(&self) -> bool {
        !matches!(self.words, Words::Lit)
    }

    /// Draws this inside it in place of the skin's words; a window that
    /// draws nothing leaves the button without words.
    #[must_use]
    pub(crate) fn inside(
        mut self,
        inside: impl Fn(&mut ChildSpawnerCommands, &Site, Color) + Send + Sync + 'static,
    ) -> Self {
        self.inside = Some(Box::new(inside));
        self
    }

    #[must_use]
    pub(crate) const fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }

    #[must_use]
    pub(crate) const fn stacked(mut self, slot: Option<u32>) -> Self {
        self.stacked = slot;
        self
    }

    #[must_use]
    pub(crate) const fn empty_face(mut self, slot: usize) -> Self {
        self.empty_face = Some(slot);
        self
    }

    #[must_use]
    pub(crate) const fn twin(mut self, shows: Option<Shows>) -> Self {
        self.twin = shows;
        self
    }

    #[must_use]
    pub(crate) const fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }

    #[must_use]
    pub(crate) const fn dim(mut self, dim: bool) -> Self {
        if dim && matches!(self.words, Words::Lit) {
            self.words = Words::Dim;
        }
        self
    }

    #[must_use]
    pub(crate) const fn sets_picture(mut self) -> Self {
        self.sets_picture = true;
        self
    }

    /// Gives the drawn button its components.
    pub(super) fn attach(&self, drawn: &mut EntityCommands, site: &Site) {
        (self.attach)(drawn, site);
    }

    /// Draws what the window puts inside it; false where it puts nothing of
    /// its own there.
    pub(super) fn draw_inside(
        &self,
        inner: &mut ChildSpawnerCommands,
        site: &Site,
        ink: Color,
    ) -> bool {
        match &self.inside {
            Some(inside) => {
                inside(inner, site, ink);
                true
            }
            None => false,
        }
    }
}

impl std::fmt::Debug for Bound {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.what)
    }
}

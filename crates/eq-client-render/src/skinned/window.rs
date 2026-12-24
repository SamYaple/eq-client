//! How a window binds the controls its skin draws. The toolkit draws a
//! control and asks its window what it is; the window answers with what the
//! toolkit should give it. The toolkit knows no window by name.
use super::{Area, Shows};
use crate::controls_base::Button;
use crate::windows::WindowId;
use bevy::prelude::*;
use eq_client_assets::sidl;
use eq_client_core::inventory::InventorySlot;

/// Where a bound button is drawn: the skin's button, its place in the
/// window and the window it is in.
pub(crate) struct Site<'a> {
    pub(crate) button: &'a sidl::Button,
    pub(crate) area: Area,
    pub(crate) owner: WindowId,
}

/// Where a piece the window draws itself lies.
pub(crate) struct Place<'a> {
    /// The area the skin places it in.
    pub(crate) inside: &'a Area,
    /// The pieces beside it.
    pub(crate) pieces: &'a [(String, sidl::Element)],
    /// The skin's frame for tabs the client draws itself.
    pub(crate) tab_frame: Option<&'a sidl::FrameLook>,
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

    /// What the skin's label with this name is, in this window; None for
    /// one that says only the skin's words or what its number names.
    fn label(&self, _name: &str, _owner: WindowId) -> Option<Labelled> {
        None
    }

    /// Whether the window leaves the skin's label with this name out.
    fn leaves_out_label(&self, _name: &str) -> bool {
        false
    }

    /// What a label with this number shows in this window, where the
    /// window gives the number a meaning of its own.
    fn numbered(&self, _kind: u32, _owner: WindowId) -> Option<Shows> {
        None
    }

    /// What the skin's slider with this id sets, if the client keeps
    /// something for it.
    fn slider(&self, _id: &str, _owner: WindowId) -> Option<super::Sets> {
        None
    }

    /// What the skin's drop-down with this id chooses, if the client keeps
    /// a choice for it.
    fn drop_down(&self, _id: &str, _owner: WindowId) -> Option<super::Choice> {
        None
    }

    /// What fills the skin's list with this id, if the client fills it.
    fn list(&self, _id: &str, _owner: WindowId) -> Option<Listed> {
        None
    }

    /// Whether the window leaves the skin's list with this id out.
    fn leaves_out_list(&self, _id: &str) -> bool {
        false
    }

    /// Whether the window's lists follow its size as it is resized, their
    /// scrollbars kept.
    fn resizes_lists(&self) -> bool {
        false
    }

    /// What a label with this name shows of a slider or a setting of the
    /// window's.
    fn value_label(&self, _name: &str) -> Option<super::ValueLabel> {
        None
    }

    /// Gives the skin's text box with this id what the window keeps for
    /// it, as what a click on it does.
    fn text_box(&self, _id: Option<&str>, _owner: WindowId, _boxed: &mut EntityCommands<'_>) {}

    /// Gives the words in the skin's text box with this id what fills
    /// them.
    fn text_words(&self, _id: Option<&str>, _owner: WindowId, _words: &mut EntityCommands<'_>) {}

    /// Draws the window's own single line inside the skin's text box with
    /// this id, in place of words that wrap and scroll; false where the
    /// window has none.
    fn text_line(
        &self,
        _id: Option<&str>,
        _owner: WindowId,
        _frame: &mut ChildSpawnerCommands<'_>,
        _client: Area,
        _ink: Color,
    ) -> bool {
        false
    }

    /// Draws the window's own field at the skin's text box with this id,
    /// in place of the box; false where the window has none.
    fn text_field(
        &self,
        _id: Option<&str>,
        _owner: WindowId,
        _window: &mut ChildSpawnerCommands<'_>,
        _node: Node,
    ) -> bool {
        false
    }

    /// Draws the skin's text box itself, in place of the toolkit; false where
    /// the window has nothing of its own for it.
    fn draws_text_box(
        &self,
        _owner: WindowId,
        _window: &mut ChildSpawnerCommands<'_>,
        _art: &mut crate::sheets::Art,
        _text: &sidl::TextBox,
        _place: &Place<'_>,
    ) -> bool {
        false
    }

    /// Draws the skin's view itself, in place of the toolkit; false where the
    /// window has nothing of its own for it.
    fn draws_view(
        &self,
        _window: &mut ChildSpawnerCommands<'_>,
        _view: &sidl::View,
        _inside: &Area,
    ) -> bool {
        false
    }

    /// Draws one of the skin's spell gems, in the window that has them.
    fn spell_gem(
        &self,
        _window: &mut ChildSpawnerCommands<'_>,
        _art: &mut crate::sheets::Art,
        _gem: &sidl::SpellGem,
        _inside: &Area,
    ) {
    }

    /// Gives the window's backdrop what the window keeps for it.
    fn backdrop(&self, _backdrop: &mut EntityCommands<'_>) {}

    /// Gives the area the window's pieces lie in what the window keeps for
    /// it.
    fn client(&self, _area: &mut EntityCommands<'_>) {}

    /// Add controls over the pieces inside the clipped client area.
    fn client_controls(
        &self,
        _frame: Entity,
        _area: &mut ChildSpawnerCommands,
        _pieces: &[(String, sidl::Element)],
    ) {
    }

    /// Gives a picture of the skin's with this id what the window keeps
    /// for it.
    fn picture(&self, _id: Option<&str>, _picture: &mut EntityCommands<'_>) {}

    /// What the skin's gauge with this name shows, where the window fills
    /// it with something of its own.
    fn gauge(&self, _name: &str) -> Option<Shows> {
        None
    }

    /// Gives the frame of the skin's gauge with this name what the window
    /// keeps for it, as what a click on it does.
    fn gauge_frame(&self, _name: &str, _frame: &mut EntityCommands<'_>) {}

    /// Draws the skin's label itself, in place of the toolkit; false where
    /// the window has nothing of its own for it.
    fn draws_label(
        &self,
        _window: &mut ChildSpawnerCommands<'_>,
        _label: &eq_client_assets::sidl::Label,
        _inside: &Area,
    ) -> bool {
        false
    }

    /// Whether the window leaves this piece of its skin out altogether.
    fn leaves_out_piece(&self, _name: &str, _element: &eq_client_assets::sidl::Element) -> bool {
        false
    }

    /// Whether the skin's view with this name is one the window draws in.
    fn draws_in(&self, _view: &str) -> bool {
        false
    }

    /// Gives the view the window draws in what the window keeps for it.
    fn canvas(&self, _canvas: &mut EntityCommands<'_>) {}

    /// How the window's tab boxes show their pages, a tab for each; None
    /// for a window that shows only the first page.
    fn tabs(&self) -> Option<TabRules> {
        None
    }

    /// The pages of the window's outermost tab box, where the window adds
    /// its own to the skin's.
    fn pages(
        &self,
        _tabs: &eq_client_assets::sidl::TabBox,
        _size: Vec2,
    ) -> Option<Vec<eq_client_assets::sidl::Page>> {
        None
    }

    /// Whether a page the skin places stretches with the window as it is
    /// resized, where others keep to their start.
    fn stretches_pages(&self) -> bool {
        false
    }

    /// Gives the page of a tab box what the window keeps for it.
    fn page(&self, _page: &eq_client_assets::sidl::Page, _viewport: &mut EntityCommands<'_>) {}

    /// Where the client's own controls begin on a page it adds to.
    fn page_additions(&self, _page: &eq_client_assets::sidl::Page) -> Option<usize> {
        None
    }

    /// The height of a page the client makes or adds to, for its scroll
    /// range.
    fn page_height(&self, _page: &eq_client_assets::sidl::Page) -> Option<f32> {
        None
    }

    /// How the player resizes the window, where they may.
    fn resizing(&self) -> Option<Resizing> {
        None
    }

    /// Whether the window is drawn from the skin even while the option to
    /// draw hidden windows is off.
    fn always_drawn(&self) -> bool {
        false
    }

    /// The least height the window keeps for what it must show, where its
    /// skin's screen has one.
    fn min_height(&self, _screen: &eq_client_assets::sidl::Screen) -> Option<f32> {
        None
    }

    /// Whether the skin's screen, if it has one for the window, has what
    /// the window needs to be drawn from it; where it does not, the
    /// client's own panel stays.
    fn usable(&self, _screen: Option<&eq_client_assets::sidl::Screen>) -> bool {
        true
    }

    /// Fits the skin's screen to what the client offers; false where the
    /// screen cannot be drawn.
    fn adapt(&self, _screen: &mut eq_client_assets::sidl::Screen) -> bool {
        true
    }

    /// How much taller than its skin's screen the window is, for a footer
    /// of the client's own.
    fn footer(&self) -> f32 {
        0.0
    }

    /// Draws what the window adds to its frame beside the skin's pieces.
    fn frame_extras(
        &self,
        _window: &mut ChildSpawnerCommands<'_>,
        _frame: Entity,
        _screen: &eq_client_assets::sidl::Screen,
    ) {
    }

    /// The title the window shows where its skin gives none.
    fn title(&self, _owner: WindowId) -> Option<&'static str> {
        None
    }

    /// Gives the title bar's close box what closing this window does,
    /// where that is more than closing it; false where it only closes.
    fn close(&self, _owner: WindowId, _drawn: &mut EntityCommands<'_>) -> bool {
        false
    }

    /// Whether the window has a close box even where its skin gives it none.
    fn always_closes(&self, _owner: WindowId) -> bool {
        false
    }

    /// Whether every piece of the window follows its size, its lists and
    /// labels too.
    fn follows_size(&self) -> bool {
        false
    }

    /// How many places the container the window shows has.
    fn places(&self, _owner: WindowId, _world: &eq_client_core::world::ClientWorld) -> Option<u8> {
        None
    }

    /// The skin's screen fitted to a container of this many places, where
    /// that changes its size.
    fn fitted(&self, _screen: &sidl::Screen, _places: u8) -> Option<sidl::Screen> {
        None
    }

    /// Draws the places its skin leaves out, and grows the frame for them.
    fn adds_places(
        &self,
        _window: &mut ChildSpawnerCommands<'_>,
        _art: &mut crate::sheets::Art,
        _owner: Owner,
        _screen: &sidl::Screen,
        _frame: &mut Node,
    ) {
    }

    /// Which of its two forms the window takes now, for one drawn anew as the
    /// session changes it.
    fn form(&self, _world: Option<&eq_client_core::world::ClientWorld>) -> Option<bool> {
        None
    }

    /// Fits the skin's screen to the form the window takes.
    fn take_form(&self, _form: bool, _screen: &mut sidl::Screen) {}

    /// Whether the window grows to hold the buttons its skin places that
    /// the toolkit stacks.
    fn holds_stacked(&self) -> bool {
        false
    }

    /// Whether the window writes its title itself where its skin gives no
    /// words for it.
    fn fills_title(&self) -> bool {
        false
    }

    /// Gives the title the window writes itself what fills it.
    fn title_words(&self, _title: &mut EntityCommands<'_>) {}

    /// Draws something of the window's own in place of a label the skin
    /// neither numbers nor the window names; false where it has nothing.
    fn plain_label(
        &self,
        _name: &str,
        _owner: WindowId,
        _window: &mut ChildSpawnerCommands<'_>,
        _node: &Node,
        _size: crate::theme::Size,
    ) -> bool {
        false
    }

    /// Whether a label with this number is the window's one bold line,
    /// centered in its box.
    fn centers(&self, _kind: Option<u32>) -> bool {
        false
    }

    /// The inventory slot a skin's slot number names in this window, and
    /// for a bag's place its bag and its place in it: the player's own slot
    /// of that number unless the window says otherwise.
    fn slot_of(
        &self,
        _owner: WindowId,
        number: i32,
    ) -> Option<(InventorySlot, Option<(InventorySlot, u8)>)> {
        Some((InventorySlot(number), None))
    }

    /// Draws one of the skin's item slots the window's own way, where it is
    /// not a slot of the player's; `true` when it has answered for the slot.
    fn slot(
        &self,
        _window: &mut ChildSpawnerCommands,
        _art: &mut crate::sheets::Art,
        _slot: &sidl::InvSlot,
        _inside: &Area,
        _owner: WindowId,
    ) -> bool {
        false
    }

    /// Which of the other party's places this slot shows, when it is not
    /// the player's to fill.
    fn others_slot(&self, _owner: WindowId, _slot: InventorySlot) -> Option<u8> {
        None
    }
}

/// What a label the skin draws is in the client, as its window says: its
/// words start empty and the window's systems write them.
pub(crate) struct Labelled {
    what: String,
    carry: Box<dyn Fn(&mut EntityCommands) + Send + Sync>,
    /// Whether it is this even where the skin numbers the label.
    pub(crate) first: bool,
    /// Whether its words are bright whatever color the skin gives it.
    pub(crate) bright: bool,
    /// Whether its words keep to the top of its box unless the skin wraps
    /// them.
    pub(crate) from_top: bool,
}

impl Labelled {
    /// A label that carries this, which its window's systems read.
    pub(crate) fn carries<C: Component + Clone + std::fmt::Debug>(component: C) -> Self {
        Self {
            what: format!("{component:?}"),
            carry: Box::new(move |drawn| {
                drawn.insert(component.clone());
            }),
            first: false,
            bright: false,
            from_top: false,
        }
    }

    /// Gives the drawn words what the label carries.
    pub(crate) fn carry(&self, drawn: &mut EntityCommands) {
        (self.carry)(drawn);
    }

    #[must_use]
    pub(crate) const fn first(mut self) -> Self {
        self.first = true;
        self
    }

    #[must_use]
    pub(crate) const fn bright(mut self) -> Self {
        self.bright = true;
        self
    }

    #[must_use]
    pub(crate) const fn at_top(mut self) -> Self {
        self.from_top = true;
        self
    }
}

/// What gives a list's rows their contents, from each column's width.
type Fill = Box<dyn FnOnce(&mut EntityCommands, Vec<f32>)>;

/// What fills a list the skin draws, as its window says.
pub(crate) struct Listed(Fill);

impl Listed {
    /// Rows that carry this, made of each column's width, which the
    /// window's systems fill.
    pub(crate) fn carries<C: Component>(make: impl FnOnce(Vec<f32>) -> C + 'static) -> Self {
        Self::draws(|rows, columns| {
            rows.insert(make(columns));
        })
    }

    /// Rows the window draws at once.
    pub(crate) fn draws(fill: impl FnOnce(&mut EntityCommands, Vec<f32>) + 'static) -> Self {
        Self(Box::new(fill))
    }

    /// Gives the drawn rows what fills them.
    pub(super) fn fill(self, rows: &mut EntityCommands, columns: Vec<f32>) {
        (self.0)(rows, columns);
    }
}

/// How the player resizes a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Resizing {
    /// Whatever its skin declares, down to this size.
    Free(Vec2),
    /// Only where its skin declares it sizable.
    Declared,
}

/// How a window's tab boxes show their pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TabRules {
    /// Whether the row of tabs wraps onto more rows, and the page fits what
    /// they leave.
    pub(crate) wraps: bool,
    /// Whether scripts name the outermost tabs by their pages' names.
    pub(crate) named: bool,
}

/// Draws one of a window's item slots.
pub(crate) type DrawSlot =
    fn(&mut ChildSpawnerCommands, &mut crate::sheets::Art, &sidl::InvSlot, &Area, Owner);

/// Every window's module, and what draws their item slots, as the app lists
/// them.
#[derive(Resource, Clone, Copy)]
pub(crate) struct Skins {
    windows: fn(WindowId) -> &'static dyn SkinWindow,
    slots: DrawSlot,
}

impl Skins {
    pub(crate) const fn new(
        windows: fn(WindowId) -> &'static dyn SkinWindow,
        slots: DrawSlot,
    ) -> Self {
        Self { windows, slots }
    }

    /// The window with what its module says of its skin.
    pub(crate) fn owner(self, id: WindowId) -> Owner {
        Owner {
            id,
            skin: (self.windows)(id),
            slots: self.slots,
        }
    }
}

/// The window a piece is drawn in, with what its module says of its skin.
#[derive(Clone, Copy)]
pub(crate) struct Owner {
    pub(crate) id: WindowId,
    pub(crate) skin: &'static dyn SkinWindow,
    pub(crate) slots: DrawSlot,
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
    /// Optional caption ink selected from the normal face's luminance.
    face_ink: Option<fn(f32, bool) -> Color>,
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
            face_ink: None,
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

    /// Use this ink rule where the normal face has visible art.
    #[must_use]
    pub(crate) const fn face_ink(mut self, rule: fn(f32, bool) -> Color) -> Self {
        self.face_ink = Some(rule);
        self
    }

    pub(super) fn ink(
        &self,
        button: &sidl::Button,
        image: Option<&ImageNode>,
        art: &mut crate::sheets::Art,
    ) -> Color {
        if let Some(rule) = self.face_ink
            && let Some(piece) = &button.look.normal
            && let Some(image) = image
            && let Some(light) = art.face_luminance(piece, image)
        {
            return rule(light, self.is_dim());
        }
        if self.is_dim() {
            crate::theme::INK_DIM
        } else {
            button
                .text_color
                .map_or(crate::theme::INK_BRIGHT, super::rgb)
        }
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
    pub(crate) fn attach(&self, drawn: &mut EntityCommands, site: &Site) {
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

impl std::fmt::Debug for Labelled {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.what)
    }
}

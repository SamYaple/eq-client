use super::*;

fn spawn_tabs(app: &mut App, owner: WindowId, count: usize) -> (Entity, Vec<(usize, Entity)>) {
    let pages = (0..count)
        .map(|index| eq_client_assets::sidl::Page {
            name: format!("page{index}"),
            title: Some(if index == 8 {
                "QoL".into()
            } else {
                format!("Tab{index}")
            }),
            area: None,
            template: None,
            pieces: Vec::new(),
            icon: [None, None],
            title_colors: [None, None],
            tooltip: None,
        })
        .collect();
    let tab_box = eq_client_assets::sidl::TabBox {
        name: "OptionsTabs".into(),
        area: None,
        pages,
        tab_frame: None,
        page_frame: None,
    };
    spawn_tab_box(app, owner, tab_box, Vec2::new(386.0, 180.0))
}

fn spawn_tab_box(
    app: &mut App,
    owner: WindowId,
    tab_box: eq_client_assets::sidl::TabBox,
    size: Vec2,
) -> (Entity, Vec<(usize, Entity)>) {
    let root = app
        .world_mut()
        .run_system_once(move |mut commands: Commands, mut art: crate::sheets::Art| {
            commands
                .spawn(Node {
                    overflow: Overflow::clip(),
                    ..at(0.0, 0.0, size.x, size.y)
                })
                .with_children(|root| {
                    tree::tabbed(
                        root,
                        &mut art,
                        &tab_box,
                        &Area {
                            x: 0.0,
                            y: 0.0,
                            width: size.x,
                            height: size.y,
                        },
                        &Context {
                            owner: crate::window_skins::owner(owner),
                            depth: 0,
                            tab_frame: None,
                        },
                    );
                })
                .id()
        })
        .unwrap();
    let mut query = app.world_mut().query::<(Entity, &SkinTab)>();
    let mut controls: Vec<_> = query
        .iter(app.world())
        .map(|(entity, tab)| (tab.index, entity))
        .collect();
    controls.sort_by_key(|(index, _)| *index);
    for (_, entity) in &controls {
        app.world_mut().get_mut::<Node>(*entity).unwrap().width = px(48);
    }
    (root, controls)
}

/// Fixed intrinsic widths stand in for shaped text; the production Bevy layout
/// and clip systems decide whether all nine tabs are reachable.
#[test]
fn options_tabs_wrap_inside_the_window_and_keep_page_contents_reachable() {
    for scale in [1.0, 1.5] {
        let (_, pixels) = fixture();
        let mut app = app(scale, pixels);
        crate::clicks::testing::install(&mut app);
        app.init_resource::<Tabs>().add_systems(Update, tabs);
        let (root, controls) = spawn_tabs(&mut app, WindowId::Options, 9);
        app.update();
        app.update();
        let window = bounds(app.world(), root);
        for (_, entity) in &controls {
            let tab = bounds(app.world(), *entity);
            assert!(
                tab.min.x >= window.min.x && tab.max.x <= window.max.x + 0.01,
                "every tab must remain inside the window: {tab:?} in {window:?}"
            );
            let clip = app
                .world()
                .get::<CalculatedClip>(*entity)
                .unwrap()
                .clip_rect();
            assert!(
                clip.contains(tab.center()),
                "the product click target must be unclipped"
            );
        }
        let first = bounds(app.world(), controls[0].1);
        let last = bounds(app.world(), controls[8].1);
        assert!(
            last.min.y >= first.max.y,
            "the ninth tab wraps to another row"
        );
        crate::clicks::testing::click(&mut app, controls[8].1);
        let mut page_query = app.world_mut().query::<(Entity, &SkinPage)>();
        let page = page_query
            .iter(app.world())
            .find(|(_, page)| page.0.index == 8)
            .unwrap()
            .0;
        let viewport = bounds(app.world(), page);
        assert!(
            viewport.min.y >= last.max.y,
            "the page starts below all tab rows"
        );
        assert!((viewport.max.y - window.max.y).abs() < 0.01);
        let computed = app.world().get::<ComputedNode>(page).unwrap();
        assert!(
            computed.content_size().y <= computed.size().y,
            "a page with nothing cut off has nothing to scroll"
        );
        assert!(app.world().get::<ScrolledView>(page).is_some());

        // Widening a stretched tab box should free a row and give the
        // selected page all the new space without recreating its controls.
        {
            let mut node = app.world_mut().get_mut::<Node>(root).unwrap();
            node.width = px(550);
            node.height = px(300);
        }
        app.update();
        app.update();
        let larger = bounds(app.world(), root);
        let first = bounds(app.world(), controls[0].1);
        let last = bounds(app.world(), controls[8].1);
        assert!((first.min.y - last.min.y).abs() <= 1.0);
        let grown = bounds(app.world(), page);
        assert!(grown.min.y >= last.max.y);
        assert!((grown.max - larger.max).abs().max_element() <= 1.0);
        assert!(grown.height() > viewport.height());
    }
}

#[test]
fn actions_tabs_keep_their_single_row_and_authored_page_geometry() {
    let (_, pixels) = fixture();
    let mut app = app(1.0, pixels);
    app.init_resource::<Tabs>().add_systems(Update, tabs);
    crate::clicks::testing::install(&mut app);
    let (root, controls) = spawn_tabs(&mut app, WindowId::ActionsWindow, 3);
    app.update();
    app.update();
    let window = bounds(app.world(), root);
    let first = bounds(app.world(), controls[0].1);
    let second = bounds(app.world(), controls[1].1);
    assert_eq!(
        second.min.x - first.max.x,
        2.0,
        "unframed tabs keep their gap"
    );
    for &(index, control) in &controls {
        assert_eq!(bounds(app.world(), control).min.y, first.min.y);
        let id = app.world().get::<SkinId>(control).unwrap();
        assert_eq!(id.window, WindowId::ActionsWindow);
        assert_eq!(id.id, format!("page{index}"));
    }
    let mut query = app.world_mut().query::<(Entity, &SkinPage)>();
    let page = query
        .iter(app.world())
        .find(|(_, page)| page.0.index == 0)
        .unwrap()
        .0;
    let shown = bounds(app.world(), page);
    assert_eq!(shown.min.y - window.min.y, 20.0);
    assert_eq!(shown.max, window.max);
    assert!(app.world().get::<ScrolledView>(page).is_none());
    for (index, control) in controls {
        crate::clicks::testing::click(&mut app, control);
        let visible: Vec<_> = query
            .iter(app.world())
            .filter(|(entity, _)| {
                app.world().get::<Node>(*entity).unwrap().display != Display::None
            })
            .map(|(_, page)| page.0.index)
            .collect();
        assert_eq!(visible, [index]);
    }
}

/// A page of one list, placed as `list` says, with a heading and the skin's
/// scrollbar, over an optional button the skin fixes at `button` down.
fn list_page(
    index: usize,
    id: &str,
    (area, anchors): (Option<Area>, Option<eq_client_assets::sidl::Anchors>),
    button: Option<f32>,
) -> eq_client_assets::sidl::Page {
    use eq_client_assets::sidl::{Column, Element, Listbox, Page, ScrollbarLook};
    let mut pieces = vec![(
        "list".into(),
        Element::Listbox(Listbox {
            id: Some(id.into()),
            area,
            anchors,
            template: None,
            columns: vec![Column {
                heading: "Title".into(),
                width: 100.0,
                header: None,
            }],
            font: None,
            scrollbar: Some(ScrollbarLook::default()),
            header: None,
        }),
    )];
    if let Some(y) = button {
        let mut fixed = qol::tests::source()
            .pieces
            .into_iter()
            .find(|(_, element)| matches!(element, Element::Button(_)))
            .unwrap();
        let Element::Button(look) = &mut fixed.1 else {
            unreachable!()
        };
        look.id = Some("Fixed".into());
        look.area = Area {
            x: 0.0,
            y,
            width: 80.0,
            height: 20.0,
        };
        look.anchors = None;
        pieces.push(("Fixed".into(), fixed.1));
    }
    Page {
        name: format!("page{index}"),
        title: Some(format!("Tab{index}")),
        area: None,
        template: None,
        pieces,
        icon: [None, None],
        title_colors: [None, None],
        tooltip: None,
    }
}

/// A page's viewport, and the rows of the list on it.
fn page_and_rows(app: &mut App, index: usize) -> (Entity, Entity) {
    let page = app
        .world_mut()
        .query::<(Entity, &SkinPage)>()
        .iter(app.world())
        .find(|(_, page)| page.0.index == index && page.0.depth == 0)
        .unwrap()
        .0;
    let candidates: Vec<_> = app
        .world_mut()
        .query_filtered::<Entity, (With<crate::windows::pointer::TakesWheel>, Without<SkinPage>)>()
        .iter(app.world())
        .collect();
    let rows = candidates
        .into_iter()
        .find(|rows| {
            let mut entity = *rows;
            while let Some(parent) = app.world().get::<ChildOf>(entity) {
                entity = parent.parent();
                if entity == page {
                    return true;
                }
            }
            false
        })
        .unwrap();
    (page, rows)
}

/// Whether any page shows its own scrollbar.
fn page_bar(app: &mut App) -> bool {
    app.world_mut()
        .query_filtered::<&Visibility, With<crate::skinned::scrollbar::PageBar>>()
        .iter(app.world())
        .any(|visibility| *visibility != Visibility::Hidden)
}

/// A second row of tabs takes its height from the list, whichever way the
/// skin sizes it, so the headings stay and only the rows scroll. The list
/// gets the height back once the tabs fit one row.
#[test]
fn a_wrapped_tab_row_shortens_the_list_and_never_scrolls_the_page() {
    use eq_client_assets::sidl::{Anchor, Anchors, TabBox};
    // The tabs' strip takes 20 of the tab box's 180 pixels, and the page
    // frame a few more of the rest.
    let frame = qol::tests::page_frame();
    let insets = frame::insets(&frame);
    let inner = Vec2::new(
        386.0 - insets.left - insets.right,
        160.0 - insets.top - insets.bottom,
    );
    let placed = Area {
        x: 5.0,
        y: 6.0,
        width: 200.0,
        height: inner.y - 10.0,
    };
    let stretched = Anchors {
        left: Anchor::Start(5.0),
        top: Anchor::Start(6.0),
        right: Anchor::End(5.0),
        bottom: Anchor::End(4.0),
    };
    for (owner, id) in [
        (WindowId::AlternateAdvancement, "List1"),
        (WindowId::Options, "OFP_FilterList"),
    ] {
        for (how, below) in [
            ((None, None), 0.0),
            ((Some(placed), None), 4.0),
            ((None, Some(stretched)), 4.0),
        ] {
            for scale in [0.75, 1.0, 1.5] {
                let what = format!("{owner:?} {how:?} at {scale}");
                let (_, pixels) = fixture();
                let mut app = app(scale, pixels);
                crate::clicks::testing::install(&mut app);
                app.init_resource::<Tabs>().add_systems(Update, tabs);
                let tab_box = TabBox {
                    name: "Tabs".into(),
                    area: None,
                    pages: (0..9)
                        .map(|index| list_page(index, id, how, None))
                        .collect(),
                    tab_frame: None,
                    page_frame: Some(frame.clone()),
                };
                let (root, controls) =
                    spawn_tab_box(&mut app, owner, tab_box, Vec2::new(386.0, 180.0));
                for _ in 0..3 {
                    app.update();
                    assert!(
                        !page_bar(&mut app),
                        "{what}: no scrollbar, even for a frame"
                    );
                }
                let check = |app: &mut App, index: usize| {
                    let (page, rows) = page_and_rows(app, index);
                    let view = app.world().get::<ComputedNode>(page).unwrap();
                    assert!(
                        view.content_size().y - view.size().y <= 0.5,
                        "{what}: the page must not scroll: {view:?}"
                    );
                    let (page, rows) = (bounds(app.world(), page), bounds(app.world(), rows));
                    let gap = (page.max.y - rows.max.y) / scale;
                    // The rows end two pixels above their list's edge.
                    assert!(
                        (gap - insets.bottom - below - 2.0).abs() <= 1.0,
                        "{what}: rows {rows:?} end {gap} above the page's end {page:?}"
                    );
                    rows.height()
                };
                let tab = |app: &App, index: usize| bounds(app.world(), controls[index].1);
                assert!(tab(&app, 8).min.y >= tab(&app, 0).max.y, "two rows of tabs");
                let two_rows = check(&mut app, 0);
                // A page no one has opened yet is ready as its tab is chosen.
                crate::clicks::testing::click(&mut app, controls[4].1);
                app.update();
                assert_eq!(check(&mut app, 4), two_rows, "{what}");

                app.world_mut().get_mut::<Node>(root).unwrap().width = px(550);
                for _ in 0..3 {
                    app.update();
                    assert!(
                        !page_bar(&mut app),
                        "{what}: no scrollbar, even for a frame"
                    );
                }
                assert!(tab(&app, 8).min.y < tab(&app, 0).max.y, "one row of tabs");
                assert!(check(&mut app, 4) >= two_rows + 15.0 * scale, "{what}");

                // Dragged small again, the page is a frame ahead of its list.
                app.world_mut().get_mut::<Node>(root).unwrap().width = px(386);
                for _ in 0..3 {
                    app.update();
                    assert!(
                        !page_bar(&mut app),
                        "{what}: no scrollbar, even for a frame"
                    );
                }
                assert_eq!(check(&mut app, 4), two_rows, "{what}");
            }
        }
    }
}

/// A window whose tabs wrap draws nothing in the frame that opens it, when
/// its list still lies as for one row of tabs, and is complete in the next.
#[test]
fn a_window_whose_tabs_wrap_is_first_drawn_with_its_list_in_place() {
    let (_, pixels) = fixture();
    let mut app = app(1.0, pixels);
    crate::clicks::testing::install(&mut app);
    app.init_resource::<Tabs>()
        .add_systems(Update, tabs)
        .add_systems(PostUpdate, crate::windows::keep_back.before(pages::fit));
    let owner = WindowId::AlternateAdvancement;
    let tab_box = eq_client_assets::sidl::TabBox {
        name: "Tabs".into(),
        area: None,
        pages: (0..9)
            .map(|index| list_page(index, "List1", (None, None), None))
            .collect(),
        tab_frame: None,
        page_frame: None,
    };
    let (root, _) = spawn_tab_box(&mut app, owner, tab_box, Vec2::new(386.0, 180.0));
    app.world_mut()
        .entity_mut(root)
        .insert((crate::windows::Frame::default(), owner));
    let (page, rows) = page_and_rows(&mut app, 0);
    app.world_mut().spawn((
        Node {
            height: px(600),
            flex_shrink: 0.0,
            ..default()
        },
        ChildOf(rows),
    ));
    let drawn = |app: &App| *app.world().get::<Visibility>(root).unwrap() == Visibility::Inherited;
    let reaches_past =
        |app: &App| bounds(app.world(), rows).max.y > bounds(app.world(), page).max.y + 0.5;
    let thumb = |app: &mut App| {
        let world = app.world_mut();
        world
            .query_filtered::<&Node, With<crate::skinned::scrollbar::Thumb>>()
            .iter(world)
            .any(|node| node.display == Display::Flex)
    };
    app.update();
    assert!(reaches_past(&app));
    assert!(!drawn(&app));
    app.update();
    assert!(drawn(&app));
    assert!(!reaches_past(&app) && thumb(&mut app));
}

/// Every shown scrollbar's parts, where they are drawn.
fn scrollbars(app: &mut App) -> Vec<Vec<Rect>> {
    let world = app.world_mut();
    let shown: Vec<_> = world
        .query_filtered::<(Entity, &ComputedNode, &Visibility), With<scrollbar::Scrollbar>>()
        .iter(world)
        .filter(|(_, node, visibility)| node.size().y > 0.0 && **visibility != Visibility::Hidden)
        .map(|(bar, ..)| bar)
        .collect();
    let mut children = world.query::<&Children>();
    let children = children.query(world);
    shown
        .into_iter()
        .map(|bar| {
            std::iter::once(bar)
                .chain(children.iter_descendants(bar))
                .map(|part| bounds(world, part))
                .collect()
        })
        .collect()
}

/// Where the shown scrollbars' parts are drawn, checked to be where the next
/// layouts leave them.
fn stays(app: &mut App, what: &str) -> Vec<Vec<Rect>> {
    let first = scrollbars(app);
    app.update();
    app.update();
    let settled = scrollbars(app);
    // An edge that lies on half a pixel may round either way.
    let near = |a: &Rect, b: &Rect| {
        (a.min - b.min).abs().max_element() <= 1.0 && (a.max - b.max).abs().max_element() <= 1.0
    };
    assert!(
        first.len() == settled.len()
            && first.iter().zip(&settled).all(|(first, settled)| {
                first.len() == settled.len() && first.iter().zip(settled).all(|(a, b)| near(a, b))
            }),
        "{what}: {first:?} became {settled:?}"
    );
    first
}

/// A scrollbar whose thumb has all three of its pictures.
fn thumbed() -> eq_client_assets::sidl::ScrollbarLook {
    let cut = |index: u32, height: u32| {
        Some(eq_client_assets::sidl::Piece {
            texture: SHEET.into(),
            x: 2,
            y: index * 8 + 1,
            width: 12,
            height,
        })
    };
    eq_client_assets::sidl::ScrollbarLook {
        thumb: [cut(0, 3), cut(1, 2), cut(2, 5)],
        ..default()
    }
}

/// The frame a line arrives in already shows it, at the end of the chat, with
/// the scrollbar's thumb down there too.
#[test]
fn the_chat_shows_a_new_line_at_its_end_in_the_lines_first_frame() {
    for scale in [0.75, 1.0, 1.1, 1.5] {
        let (_, pixels) = fixture();
        let mut app = app(scale, pixels);
        app.init_resource::<crate::chat::ChatState>().add_systems(
            PostUpdate,
            crate::chat::scroll
                .after(pixel_edges::snap)
                .before(scrollbar::place),
        );
        let lines = app
            .world_mut()
            .run_system_once(|mut commands: Commands, mut art: crate::sheets::Art| {
                let mut lines = Entity::PLACEHOLDER;
                commands
                    .spawn(at(7.0, 11.0, 200.0, 100.0))
                    .with_children(|root| {
                        let area = Area {
                            x: 0.0,
                            y: 0.0,
                            width: 200.0,
                            height: 100.0,
                        };
                        lines = root
                            .spawn((
                                crate::chat::Viewport,
                                ScrollPosition::default(),
                                Node {
                                    overflow: Overflow::scroll_y(),
                                    flex_direction: FlexDirection::Column,
                                    ..at(0.0, 0.0, 188.0, 100.0)
                                },
                            ))
                            .id();
                        scrollbar::spawn(root, &mut art, &thumbed(), &area, (lines, None));
                    });
                lines
            })
            .unwrap();
        let add = |app: &mut App| {
            let line = Node {
                height: px(33),
                flex_shrink: 0.0,
                ..default()
            };
            let line = app.world_mut().spawn((line, ChildOf(lines))).id();
            let word = Node {
                width: px(9),
                height: px(9),
                ..default()
            };
            let word = app.world_mut().spawn((word, ChildOf(line))).id();
            (line, word)
        };
        for _ in 0..9 {
            add(&mut app);
        }
        app.update();
        for _ in 0..3 {
            let (line, word) = add(&mut app);
            app.update();
            let drawn = |app: &App| [lines, line, word].map(|entity| bounds(app.world(), entity));
            let [view, last, first_word] = drawn(&app);
            assert!(
                (last.max.y - view.max.y).abs() <= 1.0,
                "{last:?} in {view:?}"
            );
            stays(&mut app, &format!("a line at {scale}"));
            assert_eq!(drawn(&app), [view, last, first_word], "at {scale}");
        }
    }
}

/// A scrollbar is whole in the first frame its list, or its page, is drawn:
/// the next layouts leave every part of it where that frame has it.
#[test]
fn a_scrollbar_is_drawn_in_its_place_from_its_first_frame() {
    use eq_client_assets::sidl::Element;
    let look = thumbed();
    for scale in [0.75, 1.0, 1.1, 1.5] {
        let (_, pixels) = fixture();
        let mut app = app(scale, pixels);
        crate::clicks::testing::install(&mut app);
        app.init_resource::<Tabs>()
            .add_systems(Update, tabs)
            .add_systems(PostUpdate, crate::windows::keep_back.before(pages::fit));
        let owner = WindowId::AlternateAdvancement;
        let page = |index: usize| {
            // Every other page has a button below its end, so it scrolls.
            let button = (index % 2 == 1).then_some(300.0);
            let mut page = list_page(index, "List1", (None, None), button);
            let Element::Listbox(list) = &mut page.pieces[0].1 else {
                unreachable!()
            };
            list.scrollbar = Some(look.clone());
            page.template = Some(eq_client_assets::sidl::WindowTemplate {
                scrollbar: Some(look.clone()),
                ..default()
            });
            page
        };
        let tab_box = eq_client_assets::sidl::TabBox {
            name: "Tabs".into(),
            area: None,
            pages: (0..9).map(page).collect(),
            tab_frame: None,
            page_frame: None,
        };
        let (root, controls) = spawn_tab_box(&mut app, owner, tab_box, Vec2::new(386.0, 180.0));
        app.world_mut()
            .entity_mut(root)
            .insert((crate::windows::Frame::default(), owner));
        let mut lists = Vec::new();
        for index in 0..2 {
            let (_, rows) = page_and_rows(&mut app, index);
            let long = Node {
                height: px(600),
                flex_shrink: 0.0,
                ..default()
            };
            app.world_mut().spawn((long, ChildOf(rows)));
            lists.push(rows);
        }
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(root),
            Some(&Visibility::Hidden)
        );
        app.update();
        assert_eq!(stays(&mut app, &format!("opened at {scale}")).len(), 1);
        app.world_mut()
            .get_mut::<ScrollPosition>(lists[0])
            .unwrap()
            .y = 137.0;
        app.update();
        stays(&mut app, &format!("scrolled at {scale}"));
        crate::clicks::testing::click(&mut app, controls[1].1);
        let bars = stays(&mut app, &format!("another page at {scale}"));
        assert_eq!(bars.len(), 2, "the list's and the page's own");
        for bar in bars {
            // The bar, its arrows, its gutter, the thumb and its three parts.
            let [bar, up, gutter, down, thumb, pieces @ ..] = bar.as_slice() else {
                panic!("{bar:?}")
            };
            assert_eq!(pieces.len(), 3);
            assert_eq!((bar.min.y, bar.max.y), (up.min.y, down.max.y));
            assert!(thumb.height() > 0.0 && thumb.height() < gutter.height());
            assert!(pieces.iter().all(|piece| piece.height() > 0.0));
            assert!((pieces[2].max.y - thumb.max.y).abs() <= 1.0);
        }
    }
}

/// The Quest Journal as skins shape it: a tab box that follows the window, and
/// on each page a stack of lists, the words under them on the first, over a
/// button kept to the page's bottom.
const JOURNAL: &str = r#"<XML>
<Listbox item="Held"><ScreenID>TASK_TaskList</ScreenID><AutoStretch>true</AutoStretch><RightAnchorToLeft>false</RightAnchorToLeft><BottomAnchorToTop>false</BottomAnchorToTop><Columns><Width>25</Width></Columns><Columns><Width>200</Width></Columns></Listbox>
<Screen item="Top"><Size><CX>300</CX><CY>40</CY></Size><Pieces>Held</Pieces></Screen>
<Listbox item="Steps"><ScreenID>TASK_TaskElementList</ScreenID><AutoStretch>true</AutoStretch><RightAnchorToLeft>false</RightAnchorToLeft><BottomAnchorToTop>false</BottomAnchorToTop><Columns><Width>180</Width></Columns></Listbox>
<Screen item="Middle"><Size><CX>300</CX><CY>40</CY></Size><Pieces>Steps</Pieces></Screen>
<STMLbox item="Words"><ScreenID>TASK_Description</ScreenID><Size><CX>300</CX><CY>50</CY></Size></STMLbox>
<VerticalLayoutBox item="Stack"><AutoStretch>true</AutoStretch><RightAnchorToLeft>false</RightAnchorToLeft><BottomAnchorToTop>false</BottomAnchorToTop><BottomAnchorOffset>26</BottomAnchorOffset><Spacing>4</Spacing><Pieces>Top</Pieces><Pieces>Middle</Pieces><Pieces>Words</Pieces></VerticalLayoutBox>
<Button item="Remove"><ScreenID>TASK_AbandonButton</ScreenID><AutoStretch>true</AutoStretch><LeftAnchorOffset>4</LeftAnchorOffset><RightAnchorOffset>84</RightAnchorOffset><TopAnchorToTop>false</TopAnchorToTop><TopAnchorOffset>22</TopAnchorOffset><BottomAnchorToTop>false</BottomAnchorToTop><BottomAnchorOffset>2</BottomAnchorOffset></Button>
<Page item="Now"><TabText>Now</TabText><Pieces>Stack</Pieces><Pieces>Remove</Pieces></Page>
<Listbox item="Finished"><ScreenID>QUEST_TaskList</ScreenID><AutoStretch>true</AutoStretch><RightAnchorToLeft>false</RightAnchorToLeft><BottomAnchorToTop>false</BottomAnchorToTop><Columns><Width>25</Width></Columns><Columns><Width>200</Width></Columns></Listbox>
<Screen item="Old"><Size><CX>300</CX><CY>60</CY></Size><Pieces>Finished</Pieces></Screen>
<Listbox item="Done"><ScreenID>QUEST_TaskElementList</ScreenID><AutoStretch>true</AutoStretch><RightAnchorToLeft>false</RightAnchorToLeft><BottomAnchorToTop>false</BottomAnchorToTop><Columns><Width>180</Width></Columns></Listbox>
<Screen item="OldSteps"><Size><CX>300</CX><CY>60</CY></Size><Pieces>Done</Pieces></Screen>
<VerticalLayoutBox item="OldStack"><AutoStretch>true</AutoStretch><RightAnchorToLeft>false</RightAnchorToLeft><BottomAnchorToTop>false</BottomAnchorToTop><Spacing>4</Spacing><Pieces>Old</Pieces><Pieces>OldSteps</Pieces></VerticalLayoutBox>
<Page item="Before"><TabText>Before</TabText><Pieces>OldStack</Pieces></Page>
<TabBox item="Tabs"><AutoStretch>true</AutoStretch><RightAnchorToLeft>false</RightAnchorToLeft><BottomAnchorToTop>false</BottomAnchorToTop><Pages>Now</Pages><Pages>Before</Pages></TabBox>
<Screen item="TaskWnd"><Style_Sizable>true</Style_Sizable><Size><CX>320</CX><CY>230</CY></Size><Pieces>Tabs</Pieces></Screen>
</XML>"#;

/// The journal's own report: its frame grew and everything on its pages kept
/// the size the skin was drawn at.
#[test]
fn the_quest_journals_pages_follow_its_window() {
    use crate::task_journal::{Details, RemoveButton, Rows};
    let screen = Library::parse("<XML/>", "<XML/>")
        .unwrap()
        .screen(JOURNAL, "TaskWnd")
        .unwrap();
    let mut app = app(1.0, fixture().1);
    crate::clicks::testing::install(&mut app);
    app.init_resource::<Tabs>().add_systems(Update, tabs);
    let root = spawn_window(&mut app, WindowId::TaskJournal, screen);
    let controls: BTreeMap<_, _> = app
        .world_mut()
        .query::<(&SkinTab, Entity)>()
        .iter(app.world())
        .map(|(tab, entity)| (tab.index, entity))
        .collect();
    // What the shown page holds, from its top: the lists, the words, Remove.
    let shown = |app: &mut App| {
        app.update();
        app.update();
        let world = app.world_mut();
        let mut found: Vec<_> = world
            .query_filtered::<Entity, Or<(With<Rows>, With<Details>, With<RemoveButton>)>>()
            .iter(world)
            .collect();
        for entity in &mut found {
            // The words are as tall as they are long: their box follows.
            if world.get::<Details>(*entity).is_some() {
                *entity = world.get::<ChildOf>(*entity).unwrap().parent();
            }
        }
        let mut found: Vec<_> = found
            .into_iter()
            .map(|entity| bounds(world, entity))
            .filter(|bounds| !bounds.is_empty())
            .collect();
        found.sort_by(|left, right| left.min.y.total_cmp(&right.min.y));
        found
    };
    let grow = |app: &mut App, more: Vec2| {
        let mut node = app.world_mut().get_mut::<Node>(root).unwrap();
        node.width = px(320.0 + more.x);
        node.height = px(230.0 + more.y);
    };
    let more = Vec2::new(150.0, 20.0);

    let before = shown(&mut app);
    grow(&mut app, more);
    let after = shown(&mut app);
    let [held, steps, words, remove] = before[..] else {
        panic!("two lists, the words and Remove: {before:?}");
    };
    let [held_after, steps_after, words_after, remove_after] = after[..] else {
        panic!("the same after the resize: {after:?}");
    };
    // The last of a stack takes the height, and the rest only the width.
    for (before, after, more) in [
        (held, held_after, more.with_y(0.0)),
        (steps, steps_after, more.with_y(0.0)),
        (words, words_after, more),
    ] {
        assert_eq!(after.min, before.min);
        assert_eq!(after.size() - before.size(), more);
    }
    assert_eq!(remove_after.size(), remove.size());
    assert_eq!(remove_after.min - remove.min, more.with_x(0.0));

    // The other page follows too, back to where it began.
    crate::clicks::testing::click(&mut app, controls[&1]);
    let large = shown(&mut app);
    grow(&mut app, Vec2::ZERO);
    let small = shown(&mut app);
    let ([finished, done], [finished_small, done_small]) = (&large[..], &small[..]) else {
        panic!("two lists: {large:?} and {small:?}");
    };
    assert_eq!(finished.size() - finished_small.size(), more.with_y(0.0));
    assert_eq!(done.size() - done_small.size(), more);
}

/// A script that scrolls a window presses that window's arrows, so a page's
/// scrollbar must name the window it is drawn in.
#[test]
fn a_page_scrollbar_belongs_to_its_own_window() {
    use crate::skinned::scrollbar::ScrollArrow;
    for owner in [WindowId::AlternateAdvancement, WindowId::Options] {
        let mut app = app(1.0, fixture().1);
        spawn_tabs(&mut app, owner, 2);
        let mut windows: Vec<_> = app
            .world_mut()
            .query::<&ScrollArrow>()
            .iter(app.world())
            .map(|arrow| arrow.window)
            .collect();
        windows.dedup();
        assert_eq!(windows, [Some(owner)]);
    }
}

/// A list with a control of fixed size below it cannot give height up, so
/// there the page scrolls, as far as the control and no further.
#[test]
fn a_page_scrolls_only_as_far_as_its_lowest_fixed_control() {
    use eq_client_assets::sidl::TabBox;
    // One row of tabs leaves 160 pixels, and two leave 138.
    for (button, scrolls) in [(140.0, true), (110.0, false)] {
        let (_, pixels) = fixture();
        let mut app = app(1.0, pixels);
        app.init_resource::<Tabs>().add_systems(Update, tabs);
        let list = Area {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        };
        let tab_box = TabBox {
            name: "Tabs".into(),
            area: None,
            pages: (0..9)
                .map(|index| list_page(index, "List1", (Some(list), None), Some(button)))
                .collect(),
            tab_frame: None,
            page_frame: None,
        };
        spawn_tab_box(
            &mut app,
            WindowId::AlternateAdvancement,
            tab_box,
            Vec2::new(386.0, 180.0),
        );
        for _ in 0..3 {
            app.update();
        }
        let (page, rows) = page_and_rows(&mut app, 0);
        let view = app.world().get::<ComputedNode>(page).unwrap();
        assert_eq!(view.size().y < view.content_size().y, scrolls);
        assert_eq!(
            view.content_size().y.max(view.size().y),
            (button + 20.0).max(view.size().y)
        );
        let top = bounds(app.world(), page).min.y;
        assert!(bounds(app.world(), rows).max.y - top <= 100.0);
    }
}

/// Synthetic controls with the geometry that matters for the default
/// Options client area. The fixture uses no installed text or artwork.
fn two_row_options() -> eq_client_assets::sidl::TabBox {
    use eq_client_assets::sidl::{Element, FrameLook, Page, Piece, TabBox};

    let mut skin = qol::tests::source();
    let Element::Label(value) = &mut skin.pieces[1].1 else {
        panic!("value label")
    };
    value.area.width = 50.0;
    value.area.height = 16.0;
    let mut caption = value.clone();
    caption.area.height = 14.0;
    let Element::Slider(slider) = &mut skin.pieces[2].1 else {
        panic!("slider")
    };
    slider.area.width = 100.0;
    slider.area.height = 16.0;
    skin.pieces
        .insert(1, ("ExampleLabel".into(), Element::Label(caption)));

    let piece = |width, height| {
        Some(Piece {
            texture: "synthetic-missing-frame.tga".into(),
            x: 0,
            y: 0,
            width,
            height,
        })
    };
    let tab_frame = FrameLook {
        left: piece(4, 2),
        right: piece(4, 2),
        top: piece(2, 4),
        ..FrameLook::default()
    };
    let page_frame = FrameLook {
        bottom: piece(2, 4),
        ..tab_frame.clone()
    };
    let mut pages = vec![skin];
    for index in 1..7 {
        pages.push(Page {
            name: format!("page{index}"),
            title: Some(if index == 6 {
                "Colors".into()
            } else {
                format!("Tab{index}")
            }),
            pieces: Vec::new(),
            ..pages[0].clone()
        });
    }
    // A Mouse page with Invert Y Axis, where Look Spring goes.
    let invert = pages[0]
        .pieces
        .iter()
        .find(|(_, element)| matches!(element, Element::Button(button) if button.checkbox))
        .cloned()
        .unwrap();
    pages[1]
        .pieces
        .push(("OMP_InvertYAxisCheckbox".into(), invert.1));
    TabBox {
        name: "OptionsTabs".into(),
        area: None,
        pages,
        tab_frame: Some(tab_frame),
        page_frame: Some(page_frame),
    }
}

#[test]
fn default_size_wrapped_qol_shows_the_heading_and_scrolls_to_the_speed_control() {
    default_size_wrapped_qol_reaches_speed(None);
}

#[test]
fn default_size_wrapped_qol_shows_the_heading_and_four_lines_down_the_speed_control() {
    default_size_wrapped_qol_reaches_speed(Some(4.0));
}

fn default_size_wrapped_qol_reaches_speed(wheel_lines: Option<f32>) {
    use crate::windows::pointer::{LINE_PIXELS, Wheel};
    use eq_client_core::options::Level;

    // Exercise the default-sized window and a slightly taller variant.
    for height in [432.0, 440.0] {
        let size = Vec2::new(395.0, height);
        let tab_box = two_row_options();
        let page_frame = tab_box.page_frame.as_ref();
        let pages = super::super::extensions::options_pages(&tab_box, size);
        let content = super::super::qol::content_height(pages.last().unwrap()).unwrap();
        let insets = frame::insets(page_frame.unwrap());
        let (_, pixels) = fixture();
        let mut app = app(1.0, pixels);
        crate::clicks::testing::install(&mut app);
        app.init_resource::<Tabs>()
            .init_resource::<Wheel>()
            .add_systems(Update, (tabs, crate::windows::pointer::scroll));
        let (_, controls) = spawn_tab_box(&mut app, WindowId::Options, tab_box, size);
        // Stand in for measured tab text at a width where eight fit in the
        // first row and the generated Filters and QoL tabs wrap.
        for (_, entity) in &controls {
            app.world_mut().get_mut::<Node>(*entity).unwrap().width = px(46);
        }
        app.update();
        app.update();
        // The Filters page (6.494b) comes before QoL, which stays last.
        assert_eq!(controls.len(), 9);
        let first_tab = bounds(app.world(), controls[0].1);
        let filters_tab = bounds(app.world(), controls[7].1);
        // The two bottom corners form one continuous line across each join.
        for pair in controls[..8].windows(2) {
            let left = bounds(app.world(), pair[0].1);
            let right = bounds(app.world(), pair[1].1);
            assert_eq!(left.max.x, right.min.x, "framed tabs must meet");
        }
        let qol_tab = bounds(app.world(), controls[8].1);
        assert!((filters_tab.min.y - first_tab.min.y).abs() < f32::EPSILON);
        assert!(qol_tab.min.y >= first_tab.max.y);
        crate::clicks::testing::click(&mut app, controls[8].1);
        let page = app
            .world_mut()
            .query::<(Entity, &SkinPage)>()
            .iter(app.world())
            .find(|(_, page)| page.0.index == 8)
            .unwrap()
            .0;
        let view = bounds(app.world(), page);
        assert!(view.min.y >= qol_tab.max.y);
        let heading = app
            .world_mut()
            .query::<(&ChildOf, &Text)>()
            .iter(app.world())
            .find(|(_, text)| text.0 == "Quality of Life")
            .unwrap()
            .0
            .parent();
        let speed = app
            .world_mut()
            .query::<(Entity, &SkinSlider)>()
            .iter(app.world())
            .find(|(_, slider)| slider.level == Some(Level::RunSpeed))
            .unwrap()
            .0;
        let assert_visible = |world: &World, entities: &[Entity]| {
            for &entity in entities {
                let control = bounds(world, entity);
                let clip = world.get::<CalculatedClip>(entity).unwrap().clip_rect();
                assert!(
                    control.min.cmpge(clip.min).all() && control.max.cmple(clip.max).all(),
                    "{control:?} must be visible inside {clip:?}"
                );
            }
        };
        let max_scroll = (content + insets.top + insets.bottom - view.height()).max(0.0);
        // Added choices can add rows. The opening view still includes the
        // heading, and ordinary wheel lines must reach Run Speed in the
        // Dangerous section without clipping it at the content's bottom.
        assert_visible(app.world(), &[heading]);
        let wheel_pixels = wheel_lines.map_or_else(
            || {
                // The color picker follows Run Speed. Scroll whole wheel lines
                // until the speed control itself enters the page.
                let bottom = bounds(app.world(), speed).max.y;
                let clip = app
                    .world()
                    .get::<CalculatedClip>(speed)
                    .unwrap()
                    .clip_rect();
                ((bottom - clip.max.y).max(0.0) / LINE_PIXELS).ceil() * LINE_PIXELS
            },
            |lines| lines * LINE_PIXELS,
        );
        *app.world_mut().resource_mut::<Wheel>() = Wheel {
            surface: Some(page),
            pixels: -wheel_pixels,
            lines: 0.0,
        };
        app.update();
        app.world_mut().resource_mut::<Wheel>().pixels = 0.0;
        app.update();
        assert_visible(app.world(), &[speed]);
        let scroll = app.world().get::<ScrollPosition>(page).unwrap().y;
        assert!((scroll - max_scroll.min(wheel_pixels)).abs() < 0.01);
    }
}

/// The bar lies over the right of a page while the page scrolls.
#[test]
fn no_slider_or_value_of_the_options_pages_lies_under_the_page_scrollbar() {
    for scale in [1.0, 1.1, 1.4] {
        let mut tab_box = two_row_options();
        tab_box.pages[2].title = Some("Display".into());
        let mut app = app(scale, fixture().1);
        crate::clicks::testing::install(&mut app);
        app.init_resource::<Tabs>().add_systems(Update, tabs);
        let size = Vec2::new(395.0, 432.0);
        let (_, controls) = spawn_tab_box(&mut app, WindowId::Options, tab_box, size);
        let mut seen = std::collections::BTreeSet::new();
        for (_, tab) in controls {
            crate::clicks::testing::click(&mut app, tab);
            app.update();
            app.update();
            let world = app.world_mut();
            let shown = |world: &World, entity| {
                let area = bounds(world, entity);
                (!area.is_empty()).then_some(area)
            };
            let bar = world
                .query_filtered::<Entity, With<scrollbar::PageBar>>()
                .iter(world)
                .find_map(|bar| shown(world, bar))
                .unwrap();
            let mut levels: Vec<_> = world
                .query::<(Entity, &SkinSlider)>()
                .iter(world)
                .filter_map(|(entity, slider)| Some((entity, slider.level?)))
                .collect();
            levels.extend(
                world
                    .query::<(&ChildOf, &controls::LevelValue)>()
                    .iter(world)
                    .map(|(parent, value)| (parent.parent(), value.0)),
            );
            for (entity, level) in levels {
                let Some(area) = shown(world, entity) else {
                    continue;
                };
                assert!(
                    area.max.x <= bar.min.x,
                    "{level:?} {scale} {area:?} {bar:?}"
                );
                seen.insert(level.key());
            }
        }
        assert!(seen.contains("ui_scale") && seen.contains("run_boost"));
    }
}

/// Generated controls use real page-frame insets and the measured viewport
/// below two tab rows. Their source anchors must not escape either boundary.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one production layout and scroll regression across sizes and scales"
)]
fn qol_controls_fit_the_width_and_scroll_fully_below_wrapped_tabs() {
    use crate::options::OptionCheckbox;
    use crate::windows::pointer::{TakesWheel, Wheel};
    use eq_client_core::options::{Level, Toggle};
    use eq_client_core::qol::Fix;

    for scale in [1.0, 1.5] {
        for size in [Vec2::new(386.0, 408.0), Vec2::new(180.0, 180.0)] {
            let (_, pixels) = fixture();
            let mut app = app(scale, pixels);
            crate::clicks::testing::install(&mut app);
            app.init_resource::<Tabs>()
                .init_resource::<Wheel>()
                .add_systems(Update, (tabs, crate::windows::pointer::scroll));
            let pages = (0..8)
                .map(|index| eq_client_assets::sidl::Page {
                    name: format!("page{index}"),
                    title: Some(if index == 6 {
                        "Colors".into()
                    } else if index == 7 {
                        "Particles".into()
                    } else {
                        format!("Tab{index}")
                    }),
                    ..qol::tests::source()
                })
                .collect();
            let tab_box = eq_client_assets::sidl::TabBox {
                name: "OptionsTabs".into(),
                area: None,
                pages,
                tab_frame: None,
                page_frame: Some(qol::tests::page_frame()),
            };
            let (root, tabs) = spawn_tab_box(&mut app, WindowId::Options, tab_box, size);
            app.update();
            app.update();
            let first_tab = bounds(app.world(), tabs[0].1);
            // QoL stays last, after the Filters page (6.494b).
            let last_tab = bounds(app.world(), tabs[9].1);
            assert!(last_tab.min.y >= first_tab.max.y);
            crate::clicks::testing::click(&mut app, tabs[9].1);
            let mut query = app.world_mut().query::<(Entity, &SkinPage)>();
            let page = query
                .iter(app.world())
                .find(|(_, page)| page.0.index == 9)
                .unwrap()
                .0;
            let viewport = bounds(app.world(), page);
            assert!(viewport.min.y >= last_tab.max.y);
            assert!(app.world().get::<TakesWheel>(page).is_some());

            let mut query = app.world_mut().query::<(Entity, &OptionCheckbox)>();
            let checkboxes: Vec<_> = query
                .iter(app.world())
                .filter(|(_, checkbox)| matches!(checkbox.0, Toggle::Qol(_)))
                .map(|(entity, checkbox)| (entity, checkbox.0))
                .collect();
            assert_eq!(checkboxes.len(), Fix::settings().count());
            for (entity, _) in &checkboxes {
                let control = bounds(app.world(), *entity);
                assert!(control.min.x >= viewport.min.x && control.max.x <= viewport.max.x);
            }
            if size.x < 200.0 {
                assert!(
                    checkboxes
                        .iter()
                        .any(|(entity, _)| bounds(app.world(), *entity).max.y > viewport.max.y),
                    "the compact viewport must scroll to reach every checkbox"
                );
            }
            let mut sliders = app.world_mut().query::<(Entity, &SkinSlider)>();
            let mut labels = app.world_mut().query::<(&ChildOf, &controls::LevelValue)>();
            let mut words = app.world_mut().query::<(&ChildOf, &Text)>();
            let ordinary = [
                (Level::UiScale, "Interface scale"),
                (Level::RunSpeed, "Run a Little Faster"),
            ]
            .map(|(level, text)| {
                let slider = sliders
                    .iter(app.world())
                    .find(|(_, slider)| slider.level == Some(level))
                    .unwrap()
                    .0;
                let value = labels
                    .iter(app.world())
                    .find(|(_, label)| label.0 == level)
                    .unwrap()
                    .0
                    .parent();
                let caption = words
                    .iter(app.world())
                    .find(|(_, label)| label.0 == text)
                    .unwrap()
                    .0
                    .parent();
                vec![slider, value, caption]
            });
            for controls in ordinary {
                for &control in &controls {
                    let rect = bounds(app.world(), control);
                    assert!(rect.min.x >= viewport.min.x && rect.max.x <= viewport.max.x);
                }

                // Scroll each complete control into view, including the new
                // palette below Run Speed; the page owns the sole scroll range.
                let bottom_edge = controls
                    .iter()
                    .map(|&control| bounds(app.world(), control).max.y)
                    .fold(viewport.max.y, f32::max);
                let pixels = (viewport.max.y - bottom_edge) / scale - 2.0;
                *app.world_mut().resource_mut::<Wheel>() = Wheel {
                    surface: Some(page),
                    pixels,
                    lines: 0.0,
                };
                app.update();
                app.world_mut().resource_mut::<Wheel>().pixels = 0.0;
                app.update();
                for &control in &controls {
                    let rect = bounds(app.world(), control);
                    let clip = app
                        .world()
                        .get::<CalculatedClip>(control)
                        .unwrap()
                        .clip_rect();
                    assert!(
                        rect.min.cmpge(clip.min).all() && rect.max.cmple(clip.max).all(),
                        "complete control {rect:?} inside {clip:?}"
                    );
                }
            }
            let mut wheel_owners = app.world_mut().query_filtered::<Entity, With<TakesWheel>>();
            assert!(
                wheel_owners
                    .iter(app.world())
                    .all(|entity| app.world().get::<SkinPage>(entity).is_some()),
                "one wheel owner per page, with no nested QoL scroller"
            );
            assert_eq!(bounds(app.world(), root).size(), size * scale);
        }
    }
}

#[test]
fn general_scroll_reveals_the_three_client_markers_beside_their_options() {
    use crate::windows::pointer::Wheel;
    let options = two_row_options();
    let (_, pixels) = fixture();
    let mut app = app(1.0, pixels);
    app.init_resource::<Tabs>()
        .init_resource::<Wheel>()
        .add_systems(Update, (tabs, crate::windows::pointer::scroll));
    spawn_tab_box(
        &mut app,
        WindowId::Options,
        options,
        Vec2::new(395.0, 432.0),
    );
    app.update();
    app.update();
    assert!(page_bar(&mut app), "the overflowing page has a scrollbar");
    let world = app.world_mut();
    let page = world
        .query::<(Entity, &SkinPage)>()
        .iter(world)
        .find(|(_, page)| page.0.index == 0 && page.0.depth == 0)
        .unwrap()
        .0;
    *world.resource_mut::<Wheel>() = Wheel {
        surface: Some(page),
        pixels: -2000.0,
        lines: 0.0,
    };
    app.update();
    app.update();
    let world = app.world_mut();
    let blue = rgb([92, 174, 255]);
    let mut found = 0;
    for (id, text, color) in world.query::<(Entity, &Text, &TextColor)>().iter(world) {
        if text.0 != "*" || color.0 != blue {
            continue;
        }
        let mut ancestor = id;
        while let Some(parent) = world.get::<ChildOf>(ancestor) {
            ancestor = parent.parent();
            if ancestor == page {
                let visible = bounds(world, page);
                assert!(visible.contains(bounds(world, id).center()));
                found += 1;
                break;
            }
        }
    }
    assert_eq!(found, 3);
}

fn options_page_ancestor(world: &World, mut entity: Entity) -> Option<Entity> {
    while let Some(parent) = world.get::<ChildOf>(entity) {
        entity = parent.parent();
        if world.get::<SkinPage>(entity).is_some() {
            return Some(entity);
        }
    }
    None
}

/// A failed measurement stays a failure, but cannot hide a different variant.
pub(crate) fn options_attempt<T>(
    label: &str,
    failures: &mut Vec<String>,
    measure: impl FnOnce() -> T,
) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(measure)) {
        Ok(value) => Some(value),
        Err(error) => {
            let reason = error
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| error.downcast_ref::<&str>().copied())
                .unwrap_or("non-text panic");
            failures.push(format!("{label}: {reason}"));
            None
        }
    }
}

type OptionsPageNames = BTreeMap<(String, u8, usize), String>;

fn options_page_names(
    tabs: &eq_client_assets::sidl::TabBox,
    depth: u8,
    parent: &str,
    names: &mut OptionsPageNames,
) {
    for (index, page) in tabs.pages.iter().enumerate() {
        let path = format!(
            "{parent}/{}[{}] name={} title={:?} page_area={:?} box_area={:?}",
            tabs.name, index, page.name, page.title, page.area, tabs.area
        );
        names.insert((tabs.name.clone(), depth, index), path.clone());
        for (_, element) in &page.pieces {
            if let Element::Tabs(nested) = element {
                options_page_names(nested, depth + 1, &path, names);
            }
        }
    }
}

fn describe_options_page(world: &World, page: Entity, names: &OptionsPageNames) -> String {
    let key = &world.get::<SkinPage>(page).expect("actual SkinPage").0;
    let name = names.get(&(key.tab_box.to_string(), key.depth, key.index));
    format!(
        "entity={page:?} box={} depth={} index={} source={name:?} active={} display={:?} scroll={:?} content={:?} size={:?}",
        key.tab_box,
        key.depth,
        key.index,
        world.resource::<Tabs>().shows(key),
        world.get::<Node>(page).map(|node| node.display),
        world
            .get::<ScrollPosition>(page)
            .map(|scroll| (scroll.x, scroll.y)),
        world
            .get::<ComputedNode>(page)
            .map(ComputedNode::content_size),
        world.get::<ComputedNode>(page).map(ComputedNode::size)
    )
}

fn options_page_chain(world: &World, entity: Entity, names: &OptionsPageNames) -> String {
    let mut chain = Vec::new();
    let mut current = options_page_ancestor(world, entity);
    while let Some(page) = current {
        chain.push(describe_options_page(world, page, names));
        current = options_page_ancestor(world, page);
    }
    chain.join(" <- ")
}

/// One normal owner wheel operation. The authored geometry and reach oracle stay strict.
fn reveal_option(app: &mut App, entity: Entity, names: &OptionsPageNames) {
    use crate::windows::pointer::Wheel;
    let Some(page) = options_page_ancestor(app.world(), entity) else {
        return;
    };
    assert!(
        app.world().get::<ScrollPosition>(page).is_some(),
        "actual outer page scroll owner"
    );
    assert!(
        app.world()
            .get::<crate::windows::pointer::TakesWheel>(page)
            .is_some()
    );
    let before = bounds(app.world(), entity);
    let view = bounds(app.world(), page);
    let scale = app.world().resource::<UiScale>().0;
    let pixels = if before.min.y < view.min.y {
        (view.min.y - before.min.y) / scale + 1.0
    } else if before.max.y > view.max.y {
        (view.max.y - before.max.y) / scale - 1.0
    } else {
        0.0
    };
    *app.world_mut().resource_mut::<Wheel>() = Wheel {
        surface: Some(page),
        pixels,
        lines: 0.0,
    };
    app.update();
    app.world_mut().resource_mut::<Wheel>().pixels = 0.0;
    app.update();
    let rect = bounds(app.world(), entity);
    let clip = app
        .world()
        .get::<CalculatedClip>(entity)
        .expect("real control clip")
        .clip_rect();
    let view = bounds(app.world(), page);
    let positive = rect.size().cmpgt(Vec2::ZERO).all();
    let fits = rect.height() <= view.height() + 1.0;
    let visible = rect.intersect(clip);
    let contained = if fits {
        rect.min.cmpge(clip.min - Vec2::ONE).all() && rect.max.cmple(clip.max + Vec2::ONE).all()
    } else {
        visible.size().cmpgt(Vec2::ZERO).all() && clip.contains(visible.center())
    };
    eprintln!(
        "OPTIONS_REACH id={:?} entity={entity:?} owner={page:?} scale={scale} before={before:?} rect={rect:?} clip={clip:?} view={view:?} wheel={pixels} positive={positive} fits_height={fits} reach={contained} ancestors={}",
        app.world().get::<SkinId>(entity).map(|id| id.id.as_str()),
        options_page_chain(app.world(), entity, names)
    );
    assert!(positive, "zero control {entity:?}: {rect:?}");
    assert!(
        contained,
        "full original reach oracle failed: entity={entity:?} rect={rect:?} clip={clip:?} view={view:?}"
    );
}

fn show_options_page(app: &mut App, page: Entity, names: &OptionsPageNames) {
    let mut chain = vec![page];
    let mut parent = page;
    while let Some(ancestor) = options_page_ancestor(app.world(), parent) {
        chain.push(ancestor);
        parent = ancestor;
    }
    for page in chain.into_iter().rev() {
        let key = app.world().get::<SkinPage>(page).unwrap().0.clone();
        let tab = app
            .world_mut()
            .query::<(Entity, &SkinTab)>()
            .iter(app.world())
            .find_map(|(entity, tab)| (*tab == key).then_some(entity))
            .expect("real page-selection tab");
        reveal_option(app, tab, names);
        crate::clicks::testing::click(app, tab);
        app.update();
        eprintln!(
            "OPTIONS_TAB {}",
            describe_options_page(app.world(), page, names)
        );
        assert_eq!(
            app.world().get::<Node>(page).unwrap().display,
            Display::Flex
        );
        assert!(app.world().resource::<Tabs>().shows(&key));
    }
}

/// Draws a whole window, each of its tabs as wide as shaped words would be.
fn spawn_window(app: &mut App, id: WindowId, screen: eq_client_assets::sidl::Screen) -> Entity {
    let size = Vec2::new(screen.area.width, screen.area.height);
    let root = app
        .world_mut()
        .run_system_once(move |mut commands: Commands, mut art: crate::sheets::Art| {
            commands
                .spawn(Node {
                    overflow: Overflow::clip(),
                    ..at(0.0, 0.0, size.x, size.y)
                })
                .with_children(|root| {
                    tree::draw(
                        root,
                        &screen,
                        &mut art,
                        &Context {
                            owner: crate::window_skins::owner(id),
                            depth: 0,
                            tab_frame: None,
                        },
                    );
                })
                .id()
        })
        .unwrap();
    let mut query = app.world_mut().query_filtered::<&mut Node, With<SkinTab>>();
    for mut node in query.iter_mut(app.world_mut()) {
        node.width = px(48);
    }
    root
}

fn measure_options_page(
    app: &mut App,
    page: Entity,
    names: &OptionsPageNames,
    failures: &mut Vec<String>,
) -> (usize, bool) {
    let description = describe_options_page(app.world(), page, names);
    if options_attempt(&description, failures, || {
        show_options_page(app, page, names);
    })
    .is_none()
    {
        return (0, false);
    }
    let mut controls: Vec<_> = app
        .world_mut()
        .query_filtered::<(Entity, &SkinId), (
            Or<(
                With<Button>,
                With<Interaction>,
                With<crate::windows::KeepsPress>,
            )>,
            Without<SkinTab>,
        )>()
        .iter(app.world())
        .filter(|(entity, id)| {
            id.window == WindowId::Options
                && options_page_ancestor(app.world(), *entity) == Some(page)
        })
        .map(|(entity, id)| (entity, id.id.clone()))
        .collect();
    controls.sort_by(|a, b| {
        bounds(app.world(), a.0)
            .min
            .y
            .total_cmp(&bounds(app.world(), b.0).min.y)
            .then(a.1.cmp(&b.1))
    });
    eprintln!(
        "OPTIONS_PAGE {} first={:?} last={:?} named_controls={}",
        describe_options_page(app.world(), page, names),
        controls.first().map(|(_, id)| id),
        controls.last().map(|(_, id)| id),
        controls.len()
    );
    let (mut tested, mut outline) = (0, false);
    for (entity, id) in controls {
        if app
            .world()
            .get::<Node>(entity)
            .is_some_and(|node| node.display == Display::None)
        {
            eprintln!("OPTIONS_SKIPPED id={id} entity={entity:?} reason=own_display_none");
            continue;
        }
        let label = format!("{description} control={id}");
        let reached =
            options_attempt(&label, failures, || reveal_option(app, entity, names)).is_some();
        eprintln!("OPTIONS_CONTROL id={id} entity={entity:?} reach={reached}");
        outline |= id == qol::OUTLINE_TRACKED;
        tested += 1;
    }
    (tested, outline)
}

struct OptionsInventory {
    names: OptionsPageNames,
    pages: Vec<(Entity, SkinTab)>,
    declared: bool,
    retained: bool,
    drawn: usize,
}

fn options_inventory(
    app: &mut App,
    source: &eq_client_assets::sidl::TabBox,
    size: Vec2,
) -> OptionsInventory {
    let generated = qol::pages(
        &source.pages,
        WindowId::Options,
        size,
        source.page_frame.as_ref(),
    );
    let processed = extensions::options_pages(source, size);
    let mut names = OptionsPageNames::new();
    let mut described = source.clone();
    described.pages = processed.clone();
    options_page_names(&described, 0, "Options", &mut names);
    let declared = extensions::contains(&generated, qol::OUTLINE_TRACKED);
    let retained = extensions::contains(&processed, qol::OUTLINE_TRACKED);
    let mut pages: Vec<_> = app
        .world_mut()
        .query::<(Entity, &SkinPage)>()
        .iter(app.world())
        .filter(|(_, page)| page.0.window == WindowId::Options)
        .map(|(entity, page)| (entity, page.0.clone()))
        .collect();
    pages.sort_by(|a, b| {
        a.1.depth
            .cmp(&b.1.depth)
            .then(a.1.tab_box.cmp(&b.1.tab_box))
            .then(a.1.index.cmp(&b.1.index))
    });
    let drawn = app
        .world_mut()
        .query::<&SkinId>()
        .iter(app.world())
        .filter(|id| id.window == WindowId::Options && id.id == qol::OUTLINE_TRACKED)
        .count();
    OptionsInventory {
        names,
        pages,
        declared,
        retained,
        drawn,
    }
}

fn measure_options_scale(
    source: &eq_client_assets::sidl::TabBox,
    size: Vec2,
    installation: (&std::path::Path, &str),
    screen: Option<&eq_client_assets::sidl::Screen>,
    scale: f32,
) -> Vec<String> {
    use crate::windows::pointer::Wheel;
    let mut app = app(scale, fixture().1);
    app.world_mut()
        .resource_mut::<crate::ViewerSettings>()
        .0
        .eq_directory = Some(installation.0.into());
    app.world_mut().resource_mut::<crate::skin::UiSkin>().0 = installation.1.into();
    crate::clicks::testing::install(&mut app);
    app.init_resource::<Tabs>()
        .init_resource::<Wheel>()
        .add_systems(Update, (tabs, crate::windows::pointer::scroll).chain());
    let root = if let Some(screen) = screen {
        spawn_window(&mut app, WindowId::Options, screen.clone())
    } else {
        spawn_tab_box(&mut app, WindowId::Options, source.clone(), size).0
    };
    app.update();
    app.update();
    let OptionsInventory {
        names,
        pages,
        declared,
        retained,
        drawn,
    } = options_inventory(&mut app, source, size);
    eprintln!(
        "OPTIONS_BEGIN skin={} size={size:?} scale={scale} pages={} outline_declared={declared} outline_processed={retained} outline_entities={drawn} camera=(512,256)",
        installation.1,
        pages.len()
    );
    let mut failures = Vec::new();
    if pages.is_empty() {
        failures.push("no actual Options pages".into());
    }
    let (mut tested, mut outline) = (0, false);
    for (page, _) in pages {
        let (count, seen) = measure_options_page(&mut app, page, &names, &mut failures);
        tested += count;
        outline |= seen;
    }
    if !outline {
        failures.push(format!(
            "Map outline never measured: declared={declared} processed={retained} drawn={drawn}"
        ));
    }
    if tested <= 1 {
        failures.push("every populated Options page must be visited".into());
    }
    let actual = bounds(app.world(), root).size();
    // This root starts at the origin. Layout rounds its far edge to a physical pixel.
    let expected = (size * scale).round();
    if actual != expected {
        failures.push(format!(
            "no viewport enlargement: {actual:?} != {expected:?}"
        ));
    }
    eprintln!(
        "OPTIONS_END skin={} size={size:?} scale={scale} controls={tested} outline={outline} failures={} root={actual:?}",
        installation.1,
        failures.len()
    );
    failures
}

/// Collect scales independently; the caller must assert the combined failures.
pub(crate) fn check_options_scroll_reach(
    source: &eq_client_assets::sidl::TabBox,
    size: Vec2,
    installation: (&std::path::Path, &str),
    screen: Option<&eq_client_assets::sidl::Screen>,
) -> Vec<String> {
    let mut failures = Vec::new();
    for scale in [1.0, 1.5] {
        let label = format!("skin={} size={size:?} scale={scale}", installation.1);
        if let Some(found) = options_attempt(&label, &mut failures, || {
            measure_options_scale(source, size, installation, screen, scale)
        }) {
            failures.extend(
                found
                    .into_iter()
                    .map(|failure| format!("{label}: {failure}")),
            );
        }
    }
    failures
}

#[test]
fn every_options_page_scrolls_to_its_controls_including_the_last_map_section() {
    let mut failures = Vec::new();
    for size in [Vec2::new(395.0, 432.0), Vec2::new(180.0, 180.0)] {
        failures.extend(check_options_scroll_reach(
            &two_row_options(),
            size,
            (std::path::Path::new("synthetic-no-files"), "fixture"),
            None,
        ));
    }
    assert!(
        failures.is_empty(),
        "all Options variants must pass: {failures:#?}"
    );
}

#[test]
fn pack_buttons_edit_independent_orders_without_replacing_the_running_override() {
    use crate::clicks::testing::{click, install};
    use crate::options_windows::pack_options::{Action, Line};
    use eq_client_assets::pack_paths::PackKind::{Graphics, Maps};

    let root = crate::profile_files::Scratch::new();
    let settings = crate::profile_files::Scratch::new();
    for path in ["maps/packs/A", "maps/packs/B", "graphics/packs/A"] {
        std::fs::create_dir_all(root.0.join(path)).unwrap();
    }
    let (_, pixels) = fixture();
    let mut app = app(1.0, pixels);
    let config = &mut app.world_mut().resource_mut::<crate::ViewerSettings>().0;
    config.settings_directory = Some(settings.0.clone());
    config.eq_directory = Some(root.0.clone());
    config.map_packs = vec!["B".into()];
    install(&mut app);
    app.init_resource::<crate::options_windows::pack_options::Browser>()
        .add_systems(Update, crate::options_windows::pack_options::update);
    spawn_tab_box(
        &mut app,
        WindowId::Options,
        two_row_options(),
        Vec2::new(395.0, 432.0),
    );
    app.update();
    let press = |app: &mut App, action| {
        let world = app.world_mut();
        let targets: Vec<_> = world
            .query::<(Entity, &Action)>()
            .iter(world)
            .filter(|(_, a)| **a == action)
            .map(|(e, _)| e)
            .collect();
        assert_eq!(targets.len(), 1, "{action:?}");
        click(app, targets[0]);
    };
    let line = |app: &mut App, number: usize| {
        let world = app.world_mut();
        let mut query = world.query::<(&Line, &Text)>();
        crate::options_windows::pack_options::label_text(query.iter(world))[number]
            .unwrap()
            .to_owned()
    };
    assert_eq!(line(&mut app, 0), "Map and graphics packs");
    assert_eq!(line(&mut app, 3), "");
    let saved = |kind| crate::packs::saved(&settings.0, &root.0, kind).unwrap();
    press(&mut app, Action::Open(Maps));
    assert_eq!(line(&mut app, 1), "A");
    press(&mut app, Action::Enable);
    press(&mut app, Action::Next);
    assert_eq!(line(&mut app, 2), "Active 1     Draft off");
    assert_eq!(line(&mut app, 1), "B");
    assert_eq!(line(&mut app, 3), "Unsaved. Save for next start.");
    press(&mut app, Action::Enable);
    press(&mut app, Action::Lower);
    assert_eq!(line(&mut app, 1), "B");
    press(&mut app, Action::Apply);
    assert!(line(&mut app, 3).contains("restart"));
    assert!(!settings.0.join("packs.json").exists());
    press(&mut app, Action::Open(Graphics));
    press(&mut app, Action::Enable);
    press(&mut app, Action::Apply);
    app.update();
    assert!(line(&mut app, 3).contains("loaded zone"));
    assert!(!settings.0.join("packs.json").exists());
    press(&mut app, Action::Save);
    assert_eq!(saved(Graphics), ["A"]);
    assert_eq!(saved(Maps), Vec::<String>::new());
    press(&mut app, Action::Open(Maps));
    press(&mut app, Action::Save);
    assert_eq!(saved(Maps), ["B", "A"]);
    press(&mut app, Action::Higher);
    press(&mut app, Action::Save);
    assert_eq!(saved(Maps), ["A", "B"]);
    std::fs::remove_dir(root.0.join("maps/packs/A")).unwrap();
    press(&mut app, Action::Rescan);
    press(&mut app, Action::Previous);
    assert!(line(&mut app, 0).contains("Missing"));
    press(&mut app, Action::Save);
    assert!(line(&mut app, 3).contains("failed"));
    assert_eq!(saved(Maps), ["A", "B"]);
    press(&mut app, Action::Disable);
    press(&mut app, Action::Save);
    assert_eq!(saved(Maps), ["B"]);
    press(&mut app, Action::Clear);
    press(&mut app, Action::Revert);
    assert_eq!(line(&mut app, 1), "B");
    press(&mut app, Action::Clear);
    press(&mut app, Action::Save);
    assert_eq!(saved(Maps), Vec::<String>::new());
    assert_eq!(saved(Graphics), ["A"]);
    let config = &app.world().resource::<crate::ViewerSettings>().0;
    assert_eq!(config.map_packs, ["B"]);
    assert_eq!(config.graphics_packs, Vec::<String>::new());
}

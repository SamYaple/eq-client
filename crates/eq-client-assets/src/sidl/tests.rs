use super::*;

#[test]
fn sizable_preserves_explicit_omitted_invalid_and_first_declaration() {
    for (field, expected) in [
        ("", Sizable::Omitted),
        ("<Style_Sizable>true</Style_Sizable>", Sizable::Enabled),
        ("<Style_Sizable>false</Style_Sizable>", Sizable::Fixed),
        ("<Style_Sizable> TRUE </Style_Sizable>", Sizable::Enabled),
        ("<Style_Sizable>yes</Style_Sizable>", Sizable::Invalid),
        ("<Style_Sizable/>", Sizable::Invalid),
        (
            "<Style_Sizable>false</Style_Sizable><Style_Sizable>true</Style_Sizable>",
            Sizable::Fixed,
        ),
    ] {
        let xml = format!(
            "<XML><Screen item=\"Example\"><Size><CX>450</CX><CY>240</CY></Size><Style_Border>true</Style_Border>{field}</Screen></XML>"
        );
        let screen = Library::parse("<XML/>", "<XML/>")
            .unwrap()
            .screen(&xml, "Example")
            .unwrap();
        assert_eq!(screen.sizable, expected);
        assert_eq!((screen.area.width, screen.area.height), (450.0, 240.0));
    }
    let doc = roxmltree::Document::parse(
        "<Screen><Screen><Style_Sizable>true</Style_Sizable></Screen></Screen>",
    )
    .unwrap();
    assert_eq!(Sizable::read(doc.root_element()), Sizable::Omitted);
}

const ANIMATIONS: &str = r#"<XML>
        <Ui2DAnimation item="A_Fill"><Frames><Texture>pieces.tga</Texture>
            <Location><X>8</X><Y>18</Y></Location><Size><CX>100</CX><CY>10</CY></Size></Frames>
        </Ui2DAnimation>
        <Ui2DAnimation item="A_Back"><Frames><Texture>pieces.tga</Texture>
            <Location><X>8</X><Y>7</Y></Location><Size><CX>100</CX><CY>10</CY></Size></Frames>
        </Ui2DAnimation>
        <Ui2DAnimation item="A_Corner"><Frames><Texture>frame.tga</Texture>
            <Size><CX>4</CX><CY>4</CY></Size></Frames>
        </Ui2DAnimation>
    </XML>"#;

const TEMPLATES: &str = r#"<XML>
        <WindowDrawTemplate item="WDT_Plain">
            <Background>rock.tga</Background>
            <Border><TopLeft>A_Corner</TopLeft><Top>A_Missing</Top></Border>
            <Titlebar><Middle>A_Back</Middle></Titlebar>
            <CloseBox><Normal>A_Corner</Normal><Pressed>A_Fill</Pressed></CloseBox>
            <VSBTemplate>
                <UpButton><Normal>A_Corner</Normal><Pressed>A_Fill</Pressed></UpButton>
                <DownButton><Normal>A_Back</Normal></DownButton>
                <Thumb><Top>A_Corner</Top><Middle>A_Fill</Middle><Bottom>A_Back</Bottom></Thumb>
                <MiddleTextureInfo>gutter.tga</MiddleTextureInfo>
                <MiddleTint><Alpha>255</Alpha><R>128</R><G>128</G><B>128</B></MiddleTint>
            </VSBTemplate>
        </WindowDrawTemplate>
        <SliderDrawTemplate item="SDT_Plain">
            <Thumb><Normal>A_Fill</Normal><Disabled>A_Corner</Disabled></Thumb>
            <Background>A_Back</Background>
            <EndCapLeft>A_Corner</EndCapLeft><EndCapRight>A_Corner</EndCapRight>
        </SliderDrawTemplate>
        <ButtonDrawTemplate item="BDT_Down">
            <Normal>A_Corner</Normal><Pressed>A_Fill</Pressed>
        </ButtonDrawTemplate>
        <FrameTemplate item="FT_Tab">
            <TopLeft>A_Corner</TopLeft><Top>A_Fill</Top><TopRight>A_Corner</TopRight>
            <LeftTop>A_Back</LeftTop><Left>A_Fill</Left><LeftBottom>A_Corner</LeftBottom>
        </FrameTemplate>
        <FrameTemplate item="FT_Page">
            <BottomLeft>A_Corner</BottomLeft><Bottom>A_Back</Bottom>
        </FrameTemplate>
        <FrameTemplate item="Header_Listbox">
            <Left>A_Corner</Left><Middle>A_Back</Middle><Right>A_Corner</Right>
        </FrameTemplate>
    </XML>"#;

const CONTROLS: &str = r#"<XML>
        <Slider item="Clip"><ScreenID>ODP_ClipPlaneSlider</ScreenID>
            <Location><X>200</X><Y>129</Y></Location><Size><CX>100</CX><CY>16</CY></Size>
            <SliderArt>SDT_Plain</SliderArt>
        </Slider>
        <Combobox item="Sky"><ScreenID>ODP_SkyCombobox</ScreenID>
            <DrawTemplate>WDT_Plain</DrawTemplate>
            <Location><X>272</X><Y>35</Y></Location><Size><CX>105</CX><CY>24</CY></Size>
            <ListHeight>60</ListHeight><Button>BDT_Down</Button>
            <Choices>Off</Choices><Choices> Simple </Choices><Choices>Complex</Choices>
        </Combobox>
        <Listbox item="Keys"><ScreenID>OKP_KeyboardAssignmentList</ScreenID>
            <DrawTemplate>WDT_Plain</DrawTemplate><AutoStretch>true</AutoStretch>
            <TopAnchorOffset>60</TopAnchorOffset><LeftAnchorOffset>5</LeftAnchorOffset>
            <RightAnchorToLeft>false</RightAnchorToLeft><RightAnchorOffset>5</RightAnchorOffset>
            <BottomAnchorToTop>false</BottomAnchorToTop><BottomAnchorOffset>5</BottomAnchorOffset>
            <Columns><Width>180</Width><Heading>Command</Heading></Columns>
            <Columns><Width>75</Width><Heading>Keypress</Heading></Columns>
            <Style_VScroll>true</Style_VScroll>
        </Listbox>
        <Screen item="Options"><Size><CX>400</CX><CY>300</CY></Size>
            <Pieces>Clip</Pieces><Pieces>Sky</Pieces><Pieces>Keys</Pieces>
        </Screen>
    </XML>"#;

#[test]
fn a_window_border_retains_its_four_side_caps_and_zero_size_anchors() {
    let animations = ANIMATIONS.replace(
        "</XML>",
        "<Ui2DAnimation item=\"A_Empty\"><Frames><Texture>frame.tga</Texture>\
                <Location><X>6</X><Y>11</Y></Location>\
                <Size><CX>0</CX><CY>0</CY></Size></Frames></Ui2DAnimation></XML>",
    );
    let templates = r#"<XML><WindowDrawTemplate item="Bordered">
            <Border><TopLeft>A_Corner</TopLeft>
                <LeftTop>A_Back</LeftTop><LeftBottom>A_Empty</LeftBottom>
                <RightTop>A_Fill</RightTop><RightBottom>A_Corner</RightBottom>
                <Right>A_Missing</Right></Border>
        </WindowDrawTemplate></XML>"#;
    let library = Library::parse(&animations, templates).unwrap();
    let screen = library
        .screen(
            r#"<XML><Screen item="Example"><Size><CX>80</CX><CY>60</CY></Size>
                    <DrawTemplate>Bordered</DrawTemplate><Style_Border>true</Style_Border>
                </Screen></XML>"#,
            "Example",
        )
        .unwrap();
    let border = screen.template.unwrap().border;
    assert_eq!(border.left_top, library.named_piece("A_Back"));
    assert_eq!(border.right_top, library.named_piece("A_Fill"));
    assert_eq!(border.right_bottom, library.named_piece("A_Corner"));
    let empty = border.left_bottom.unwrap();
    assert_eq!((empty.x, empty.y, empty.width, empty.height), (6, 11, 0, 0));
    assert!(border.left.is_none() && border.right.is_none());
}

#[test]
fn a_column_may_be_headed_by_a_picture() {
    let templates = TEMPLATES.replace(
        "</XML>",
        "<FrameTemplate item=\"Header_Coin\"><Middle>A_Corner</Middle></FrameTemplate></XML>",
    );
    let library = Library::parse(ANIMATIONS, &templates).unwrap();
    let text = r#"<XML>
            <Listbox item="Wares"><Columns><Width>24</Width><Header>Header_Coin</Header></Columns>
                <Columns><Width>150</Width><Heading>Item Name</Heading></Columns></Listbox>
            <Screen item="MerchantWnd"><Pieces>Wares</Pieces></Screen>
        </XML>"#;
    let screen = library.screen(text, "MerchantWnd").unwrap();
    let Element::Listbox(list) = &screen.pieces[0].1 else {
        panic!("a list")
    };
    let middle = list.columns[0]
        .header
        .as_ref()
        .and_then(|look| look.middle.as_ref());
    assert_eq!(middle.map(|piece| piece.width), Some(4));
    assert!(list.columns[1].header.is_none());
}

#[test]
fn a_picture_is_found_by_its_animations_name() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let back = library.named_piece("A_Back").unwrap();
    assert_eq!((back.x, back.y, back.width), (8, 7, 100));
    assert!(library.named_piece("A_Missing").is_none());
}

#[test]
fn sliders_drop_downs_and_lists_carry_their_art_choices_and_columns() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let screen = library.screen(CONTROLS, "Options").unwrap();
    let [
        (_, Element::Slider(slider)),
        (_, Element::Combobox(sky)),
        (_, Element::Listbox(keys)),
    ] = &screen.pieces[..]
    else {
        panic!(
            "expected a slider, a drop-down and a list: {:?}",
            screen.pieces
        );
    };
    assert_eq!(slider.id.as_deref(), Some("ODP_ClipPlaneSlider"));
    assert_eq!((slider.area.x, slider.area.width), (200.0, 100.0));
    assert_eq!(slider.look.background.as_ref().unwrap().y, 7);
    assert_eq!(slider.look.thumb.normal.as_ref().unwrap().y, 18);
    assert!(slider.look.thumb.disabled.is_some() && slider.look.cap_left.is_some());
    assert_eq!(sky.choices, ["Off", "Simple", "Complex"]);
    assert!((sky.list_height - 60.0).abs() < f32::EPSILON);
    assert!(sky.button.pressed.is_some() && sky.template.is_some());
    assert_eq!(keys.area, None);
    let inside = keys.anchors.unwrap().within(400.0, 300.0);
    assert_eq!(
        (inside.x, inside.y, inside.width, inside.height),
        (5.0, 60.0, 390.0, 235.0)
    );
    assert_eq!(
        keys.columns,
        [
            Column {
                heading: "Command".into(),
                width: 180.0,
                header: None,
            },
            Column {
                heading: "Keypress".into(),
                width: 75.0,
                header: None,
            }
        ]
    );
    // The list asks for a scrollbar and gets its template's.
    let scrollbar = keys.scrollbar.as_ref().unwrap();
    assert_eq!(scrollbar.up.normal.as_ref().unwrap().texture, "frame.tga");
    assert_eq!(scrollbar.up.pressed.as_ref().unwrap().y, 18);
    assert_eq!(scrollbar.down.normal.as_ref().unwrap().y, 7);
    assert_eq!(
        scrollbar
            .thumb
            .each_ref()
            .map(|piece| piece.as_ref().map(|piece| piece.y)),
        [Some(0), Some(18), Some(7)]
    );
    assert_eq!(scrollbar.gutter.as_deref(), Some("gutter.tga"));
    assert_eq!(scrollbar.gutter_tint, Some([128, 128, 128]));
    // Its headings take the skin's list heading frame, though it names
    // none.
    let header = keys.header.as_ref().unwrap();
    assert_eq!(header.middle.as_ref().unwrap().y, 7);
    assert_eq!(header.left.as_ref().unwrap().texture, "frame.tga");
}

const WINDOW: &str = r#"<?xml version="1.0" encoding="us-ascii"?>
    <XML ID="EQInterfaceDefinitionLanguage">
        <TextureInfo item="box.tga"><Size><CX>128</CX><CY>32</CY></Size></TextureInfo>
        <Ui2DAnimation item="A_Box"><Frames><Texture>box.tga</Texture>
            <Size><CX>116</CX><CY>30</CY></Size></Frames></Ui2DAnimation>
        <StaticAnimation item="BoxPicture"><Animation>A_Box</Animation></StaticAnimation>
        <Gauge item="Health">
            <Location><X>5</X><Y>2</Y></Location><Size><CX>108</CX><CY>27</CY></Size>
            <TextOffsetX>8</TextOffsetX><GaugeOffsetX>20</GaugeOffsetX>
            <FillTint><R>240</R><G>0</G><B>0</B></FillTint>
            <EQType>6</EQType>
            <GaugeDrawTemplate><Background>A_Back</Background><Fill>A_Fill</Fill></GaugeDrawTemplate>
        </Gauge>
        <Label item="Percent">
            <EQType>29</EQType>
            <Location><X>7</X><Y>17</Y></Location><Size><CX>60</CX><CY>12</CY></Size>
            <Text>100</Text><AlignRight>true</AlignRight><Font>1</Font>
        </Label>
        <SpellGem item="Gem0"><ScreenID>CSPW_Spell0</ScreenID>
            <Location><X>3</X><Y>10</Y></Location><Size><CX>36</CX><CY>28</CY></Size>
            <SpellGemDrawTemplate><Holder>A_Back</Holder></SpellGemDrawTemplate>
        </SpellGem>
        <Button item="Book"><ScreenID>CSPW_SpellBook</ScreenID>
            <Location><X>10</X><Y>252</Y></Location><Size><CX>22</CX><CY>22</CY></Size>
            <TooltipReference>Opens and closes Your Spellbook</TooltipReference>
            <Style_Checkbox>true</Style_Checkbox>
            <ButtonDrawTemplate><Normal>A_Fill</Normal><Pressed>A_Back</Pressed></ButtonDrawTemplate>
        </Button>
        <InvSlot item="Ear"><ScreenID>InvSlot1</ScreenID>
            <Location><X>123</X><Y>12</Y></Location><Size><CX>42</CX><CY>42</CY></Size>
            <Background>A_Corner</Background><EQType>1</EQType>
        </InvSlot>
        <Screen item="Figure"><Location><X>166</X><Y>57</Y></Location>
            <Size><CX>85</CX><CY>168</CY></Size><DrawTemplate>WDT_Plain</DrawTemplate>
            <Style_Border>true</Style_Border>
            <TooltipReference>Drop Item Here to Auto Equip</TooltipReference>
        </Screen>
        <Page item="FirstPage"><TabText>Inventory</TabText>
            <TabTextActiveColor><R>255</R><G>255</G><B>0</B></TabTextActiveColor>
            <Location><X>0</X><Y>22</Y></Location><Size><CX>388</CX><CY>401</CY></Size>
            <Pieces>Ear</Pieces><Pieces>Screen:Figure</Pieces>
        </Page>
        <TabBox item="Tabs"><Pages>Page:FirstPage</Pages>
            <TabBorderTemplate>FT_Tab</TabBorderTemplate>
            <PageBorderTemplate>FT_Page</PageBorderTemplate>
        </TabBox>
        <Button item="Platinum"><ScreenID>IW_Money0</ScreenID>
            <Location><X>303</X><Y>121</Y></Location><Size><CX>70</CX><CY>24</CY></Size>
            <Text>9999</Text><TextColor><R>255</R><G>255</G><B>255</B></TextColor>
            <ButtonDrawTemplate><Normal>A_Back</Normal><NormalDecal>A_Corner</NormalDecal></ButtonDrawTemplate>
            <DecalOffset><X>1</X><Y>3</Y></DecalOffset><DecalSize><CX>18</CX><CY>18</CY></DecalSize>
        </Button>
        <Button item="Trade"><ScreenID>TRDW_Trade_Button</ScreenID>
            <AutoStretch>true</AutoStretch>
            <LeftAnchorOffset>5</LeftAnchorOffset><TopAnchorOffset>37</TopAnchorOffset>
            <RightAnchorOffset>90</RightAnchorOffset><BottomAnchorOffset>5</BottomAnchorOffset>
            <TopAnchorToTop>false</TopAnchorToTop><BottomAnchorToTop>false</BottomAnchorToTop>
        </Button>
        <Screen item="Bags"><Size><CX>428</CX><CY>460</CY></Size>
            <Pieces>Tabs</Pieces><Pieces>Platinum</Pieces><Pieces>Trade</Pieces>
        </Screen>
        <Screen item="SampleWindow">
            <Location><X>516</X><Y>242</Y></Location><Size><CX>147</CX><CY>50</CY></Size>
            <Text>Sample title</Text><Font>3</Font>
            <TextColor><R>10</R><G>20</G><B>30</B></TextColor>
            <TooltipReference>Your Current Target</TooltipReference>
            <DrawTemplate>WDT_Plain</DrawTemplate>
            <Style_Titlebar>true</Style_Titlebar><Style_Border>true</Style_Border>
            <Style_Closebox>true</Style_Closebox>
            <Pieces>Health</Pieces><Pieces>Percent</Pieces><Pieces>BoxPicture</Pieces>
            <Pieces>Gem0</Pieces><Pieces>Book</Pieces>
            <Pieces>Undefined</Pieces>
        </Screen>
    </XML>"#;

/// The default skin numbers the captions of its Advanced Options window 0.
#[test]
fn a_label_numbered_0_shows_its_own_text() {
    let screen = Library::default()
        .screen(
            "<XML><Label item=\"Caption\"><EQType>0</EQType><Text>A caption</Text></Label>\
             <Label item=\"Name\"><EQType>1</EQType></Label>\
             <Screen item=\"Example\"><Pieces>Caption</Pieces><Pieces>Name</Pieces></Screen></XML>",
            "Example",
        )
        .unwrap();
    let labels: Vec<_> = screen
        .pieces
        .iter()
        .filter_map(|(_, element)| match element {
            Element::Label(label) => Some((label.eq_type, label.text.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(labels, [(None, "A caption"), (Some(1), "")]);
}

#[test]
fn a_stretching_label_keeps_its_anchors() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let window = r#"<XML>
            <Label item="Name"><EQType>134</EQType><AutoStretch>true</AutoStretch>
                <LeftAnchorOffset>1</LeftAnchorOffset><TopAnchorOffset>2</TopAnchorOffset>
                <RightAnchorOffset>-2</RightAnchorOffset><BottomAnchorOffset>14</BottomAnchorOffset>
                <RightAnchorToLeft>false</RightAnchorToLeft>
            </Label>
            <Screen item="Casting"><Size><CX>140</CX><CY>60</CY></Size><Pieces>Name</Pieces></Screen>
        </XML>"#;
    let screen = library.screen(window, "Casting").unwrap();
    let Element::Label(label) = &screen.pieces[0].1 else {
        panic!("a label");
    };
    let area = label.anchors.unwrap().within(100.0, 40.0);
    assert_eq!(
        (area.x, area.y, area.width, area.height),
        (1.0, 2.0, 101.0, 12.0)
    );
}

#[test]
fn a_button_with_only_anchors_takes_its_rectangle_from_them() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    // Sized by its anchors alone, from the window's right edge and top,
    // as the Mac-era skin's item display icon button is.
    let window = r#"<XML>
            <Button item="Icon"><ScreenID>IconButton</ScreenID><AutoStretch>true</AutoStretch>
                <LeftAnchorOffset>70</LeftAnchorOffset><LeftAnchorToLeft>false</LeftAnchorToLeft>
                <RightAnchorOffset>26</RightAnchorOffset><RightAnchorToLeft>false</RightAnchorToLeft>
                <TopAnchorOffset>12</TopAnchorOffset>
                <BottomAnchorOffset>56</BottomAnchorOffset><BottomAnchorToTop>true</BottomAnchorToTop>
            </Button>
            <Button item="Sized"><ScreenID>Other</ScreenID>
                <Location><X>4</X><Y>5</Y></Location><Size><CX>40</CX><CY>30</CY></Size>
            </Button>
            <Screen item="Item"><Size><CX>300</CX><CY>200</CY></Size><Pieces>Icon</Pieces><Pieces>Sized</Pieces></Screen>
        </XML>"#;
    let screen = library.screen(window, "Item").unwrap();
    let area = |index: usize| {
        let Element::Button(button) = &screen.pieces[index].1 else {
            panic!("a button");
        };
        let area = button.area_in(300.0, 200.0);
        (area.x, area.y, area.width, area.height)
    };
    assert_eq!(area(0), (230.0, 12.0, 44.0, 44.0));
    // A button the skin sizes keeps its place and size.
    assert_eq!(area(1), (4.0, 5.0, 40.0, 30.0));
}

#[test]
fn a_window_the_skin_makes_transparent_says_so() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let window = r#"<XML>
            <Screen item="Clear"><Size><CX>10</CX><CY>10</CY></Size>
                <Style_Transparent>true</Style_Transparent></Screen>
            <Screen item="Solid"><Size><CX>10</CX><CY>10</CY></Size></Screen>
        </XML>"#;
    assert!(library.screen(window, "Clear").unwrap().transparent);
    assert!(!library.screen(window, "Solid").unwrap().transparent);
}

#[test]
fn a_window_lists_its_pieces_with_their_geometry_and_chrome() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let screen = library.screen(WINDOW, "SampleWindow").unwrap();
    assert_eq!(
        screen.area,
        Area {
            x: 516.0,
            y: 242.0,
            width: 147.0,
            height: 50.0
        }
    );
    assert!(screen.title_bar.is_some() && screen.border);
    assert_eq!(screen.title.as_deref(), Some("Sample title"));
    assert_eq!(
        (screen.title_color, screen.font),
        (Some([10, 20, 30]), Some(3))
    );
    assert_eq!(screen.tooltip.as_deref(), Some("Your Current Target"));
    // A window without words of its own has no title.
    assert_eq!(library.screen(WINDOW, "Bags").unwrap().title, None);
    let template = screen.template.unwrap();
    assert_eq!(template.background.as_deref(), Some("rock.tga"));
    assert_eq!(template.border.top_left.unwrap().texture, "frame.tga");
    // A piece the library lacks is simply not drawn.
    assert!(template.border.top.is_none());
    assert_eq!(template.title[1].as_ref().unwrap().y, 7);
    // Its title bar has a close box, in the template's look, and no
    // minimize box.
    assert_eq!(
        screen.title_bar,
        Some(TitleBar {
            close_box: true,
            minimize_box: false,
        })
    );
    let close = template.close_box.as_ref().unwrap();
    assert!(close.normal.is_some() && close.pressed.is_some());
    assert_eq!(template.minimize_box, None);
    let names: Vec<_> = screen
        .pieces
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["Health", "Percent", "BoxPicture", "Gem0", "Book"]);
    let Element::Gauge(gauge) = &screen.pieces[0].1 else {
        panic!("a gauge")
    };
    assert_eq!(gauge.eq_type, Some(6));
    assert_eq!(gauge.fill_tint, Some([240, 0, 0]));
    assert_eq!(gauge.look.fill.as_ref().unwrap().y, 18);
    // Without its own offset, the bar sits 16 down, as the schema says.
    assert_eq!(
        (gauge.text_offset, gauge.bar_offset, gauge.bar_left),
        ((8.0, 0.0), 16.0, 20.0)
    );
    let Element::Label(label) = &screen.pieces[1].1 else {
        panic!("a label")
    };
    assert_eq!(
        (label.eq_type, label.align, label.font),
        (Some(29), Align::Right, Some(1))
    );
    // The window file's own pieces come with it, sized by their piece.
    let Element::Image {
        area,
        piece: Some(piece),
        ..
    } = &screen.pieces[2].1
    else {
        panic!("an image")
    };
    assert_eq!(
        (area.width, area.height, piece.texture.as_str()),
        (116.0, 30.0, "box.tga")
    );
}

#[test]
fn a_decal_naming_a_grid_animation_draws_none_of_its_sheet() {
    // The stock container window's icon: a recessed box with the item
    // icons' grid as its decal, whose cell the window picks.
    let animations = r#"<XML>
            <Ui2DAnimation item="A_DragItem"><Grid>true</Grid>
                <CellHeight>40</CellHeight><CellWidth>40</CellWidth>
                <Frames><Texture>dragitem1.tga</Texture><Location><X>0</X><Y>0</Y></Location>
                    <Size><CX>256</CX><CY>256</CY></Size></Frames>
            </Ui2DAnimation>
            <Ui2DAnimation item="A_RecessedBox">
                <Frames><Texture>box.tga</Texture><Location><X>0</X><Y>0</Y></Location>
                    <Size><CX>40</CX><CY>40</CY></Size></Frames>
            </Ui2DAnimation>
            <Ui2DAnimation item="A_Coin">
                <Frames><Texture>coin.tga</Texture><Location><X>0</X><Y>0</Y></Location>
                    <Size><CX>18</CX><CY>18</CY></Size></Frames>
            </Ui2DAnimation></XML>"#;
    let window = r#"<XML>
            <Button item="Icon"><ScreenID>Container_Icon</ScreenID>
                <Size><CX>40</CX><CY>40</CY></Size>
                <ButtonDrawTemplate><Normal>A_RecessedBox</Normal>
                    <NormalDecal>A_DragItem</NormalDecal></ButtonDrawTemplate>
                <DecalOffset><X>0</X><Y>0</Y></DecalOffset>
                <DecalSize><CX>40</CX><CY>40</CY></DecalSize>
            </Button>
            <Button item="Money"><Size><CX>20</CX><CY>24</CY></Size>
                <ButtonDrawTemplate><NormalDecal>A_Coin</NormalDecal></ButtonDrawTemplate>
            </Button>
            <Screen item="Bag"><Pieces>Icon</Pieces><Pieces>Money</Pieces></Screen></XML>"#;
    let library = Library::parse(animations, "<XML/>").unwrap();
    let screen = library.screen(window, "Bag").unwrap();
    let Element::Button(icon) = &screen.pieces[0].1 else {
        panic!("a button")
    };
    assert_eq!(
        (icon.decal.as_ref(), icon.decal_grid.as_deref()),
        (None, Some("A_DragItem"))
    );
    assert_eq!(
        icon.decal_area.map(|area| area.width),
        Some(40.0),
        "the window still knows where its picked cell goes"
    );
    assert_eq!(
        icon.look
            .normal
            .as_ref()
            .map(|piece| piece.texture.as_str()),
        Some("box.tga")
    );
    let Element::Button(money) = &screen.pieces[1].1 else {
        panic!("a button")
    };
    assert_eq!(
        money
            .decal
            .as_ref()
            .and_then(|look| look.normal.as_ref())
            .map(|piece| piece.texture.as_str()),
        Some("coin.tga"),
        "a still picture stays the button's decal"
    );
    assert_eq!(money.decal_grid, None);
}

#[test]
fn a_button_has_a_decal_for_each_state_the_skin_names() {
    // The bandolier window's Auto Swap box: no look of its own, a box and a
    // tick as decals.
    let window = r#"<XML><Button item="Auto"><Style_Checkbox>true</Style_Checkbox>
            <ButtonDrawTemplate><NormalDecal>A_Back</NormalDecal>
                <PressedDecal>A_Fill</PressedDecal>
                <PressedFlybyDecal>A_Missing</PressedFlybyDecal></ButtonDrawTemplate>
        </Button><Button item="Plain"/>
        <Screen item="Box"><Pieces>Auto</Pieces><Pieces>Plain</Pieces></Screen></XML>"#;
    let library = Library::parse(ANIMATIONS, "<XML/>").unwrap();
    let screen = library.screen(window, "Box").unwrap();
    let Element::Button(auto) = &screen.pieces[0].1 else {
        panic!("a button")
    };
    assert_eq!(auto.look, ButtonLook::default());
    let decal = auto.decal.as_ref().unwrap();
    let top = |piece: &Option<Piece>| piece.as_ref().map(|piece| piece.y);
    assert_eq!(
        (top(&decal.normal), top(&decal.pressed)),
        (Some(7), Some(18))
    );
    assert!(decal.flyby.is_none() && decal.disabled.is_none() && decal.pressed_flyby.is_none());
    let Element::Button(plain) = &screen.pieces[1].1 else {
        panic!("a button")
    };
    assert_eq!(plain.decal, None);
}

#[test]
fn a_still_picture_naming_a_grid_animation_keeps_its_area_but_no_picture() {
    // As a cursor attachment's sample: the window fills the place.
    let animations = r#"<XML>
            <Ui2DAnimation item="Icons"><Grid>true</Grid>
                <CellHeight>40</CellHeight><CellWidth>40</CellWidth>
                <Frames><Texture>icons.tga</Texture><Location><X>0</X><Y>0</Y></Location>
                    <Size><CX>256</CX><CY>256</CY></Size></Frames>
            </Ui2DAnimation></XML>"#;
    let window = r#"<XML>
            <StaticAnimation item="Placed"><ScreenID>Placed</ScreenID>
                <Location><X>4</X><Y>2</Y></Location><Size><CX>32</CX><CY>30</CY></Size>
                <Animation>Icons</Animation></StaticAnimation>
            <StaticAnimation item="Unsized"><Animation>Icons</Animation></StaticAnimation>
            <Screen item="Cursor"><Pieces>Placed</Pieces><Pieces>Unsized</Pieces></Screen></XML>"#;
    let library = Library::parse(animations, "<XML/>").unwrap();
    let screen = library.screen(window, "Cursor").unwrap();
    let shown: Vec<_> = screen
        .pieces
        .iter()
        .map(|(_, element)| match element {
            Element::Image { area, piece, .. } => {
                Some(([area.x, area.y, area.width, area.height], piece.is_some()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        shown,
        [
            Some(([4.0, 2.0, 32.0, 30.0], false)),
            // A cell's size, not the sheet's.
            Some(([0.0, 0.0, 40.0, 40.0], false)),
        ]
    );
}

#[test]
fn a_wide_spell_gem_keeps_the_skins_scalar_icon_offset() {
    let window = r#"<XML>
            <SpellGem item="Gem0"><ScreenID>CSPW_Spell0</ScreenID>
                <Location><X>1</X><Y>15</Y></Location>
                <Size><CX>120</CX><CY>23</CY></Size>
                <SpellIconOffsetX>5</SpellIconOffsetX>
                <SpellIconOffsetY>0</SpellIconOffsetY>
            </SpellGem>
            <Screen item="Gems"><Pieces>Gem0</Pieces></Screen></XML>"#;
    let library = Library::parse("<XML/>", "<XML/>").unwrap();
    let screen = library.screen(window, "Gems").unwrap();
    let Element::SpellGem(gem) = &screen.pieces[0].1 else {
        panic!("a gem")
    };
    assert_eq!(gem.icon_offset, Some((5.0, 0.0)));
    assert_eq!((gem.area.width, gem.area.height), (120.0, 23.0));
}

#[test]
fn a_grid_animation_numbers_its_cells_across_each_sheet_in_turn() {
    // Two sheets of 256 by 256 in 36 by 28 cells: 7 across, 9 down.
    let animations = r#"<XML>
            <Ui2DAnimation item="A_SpellGems"><Cycle>false</Cycle><Grid>true</Grid>
                <Vertical>false</Vertical><CellHeight>28</CellHeight><CellWidth>36</CellWidth>
                <Frames><Texture>one.tga</Texture><Location><X>0</X><Y>0</Y></Location>
                    <Size><CX>256</CX><CY>256</CY></Size></Frames>
                <Frames><Texture>two.tga</Texture><Location><X>0</X><Y>0</Y></Location>
                    <Size><CX>256</CX><CY>256</CY></Size></Frames>
            </Ui2DAnimation></XML>"#;
    let window = r#"<XML>
            <SpellGem item="Gem0"><ScreenID>CSPW_Spell0</ScreenID>
                <Location><X>3</X><Y>10</Y></Location><Size><CX>36</CX><CY>28</CY></Size>
                <SpellIconOffset><X>2</X><Y>1</Y></SpellIconOffset>
            </SpellGem>
            <Screen item="Gems"><Pieces>Gem0</Pieces></Screen></XML>"#;
    let library = Library::parse(animations, "<XML/>").unwrap();
    let screen = library.screen(window, "Gems").unwrap();
    let Element::SpellGem(gem) = &screen.pieces[0].1 else {
        panic!("a gem")
    };
    assert_eq!(gem.icon_offset, Some((2.0, 1.0)));
    let grid = gem.icons.as_ref().unwrap();
    let place = |index| {
        grid.cell(index)
            .map(|cell| (cell.texture, cell.x, cell.y, cell.width, cell.height))
    };
    assert_eq!(place(0), Some(("one.tga".into(), 0, 0, 36, 28)));
    assert_eq!(place(1), Some(("one.tga".into(), 36, 0, 36, 28)));
    assert_eq!(place(7), Some(("one.tga".into(), 0, 28, 36, 28)));
    assert_eq!(place(62), Some(("one.tga".into(), 216, 224, 36, 28)));
    assert_eq!(place(63), Some(("two.tga".into(), 0, 0, 36, 28)));
    assert_eq!(place(126), None);
}

#[test]
fn malformed_grid_frames_do_not_shift_later_icons_or_overflow() {
    for frame in [
        "<Frames><Texture>broken.tga</Texture></Frames>",
        "<Frames><Texture>broken.tga</Texture><Size><CX>0</CX><CY>10</CY></Size></Frames>",
        "<Frames><Texture>broken.tga</Texture><Location><X>4294967295</X></Location><Size><CX>10</CX><CY>10</CY></Size></Frames>",
    ] {
        let library = Library::parse(
            &format!(
                "<XML><Ui2DAnimation item=\"A_DragItem\">\
                <Grid>true</Grid><CellWidth>10</CellWidth><CellHeight>10</CellHeight>{frame}\
                <Frames><Texture>later.tga</Texture><Size><CX>10</CX><CY>10</CY></Size></Frames>\
                </Ui2DAnimation></XML>"
            ),
            "<XML/>",
        )
        .unwrap();
        assert!(library.named_grid("A_DragItem").is_none());
    }
    let grid = IconGrid {
        sheets: vec![Piece {
            texture: "huge.tga".into(),
            x: 0,
            y: 0,
            width: u32::MAX,
            height: u32::MAX,
        }],
        cell_width: 1,
        cell_height: 1,
        vertical: false,
    };
    assert!(grid.cell(0).is_none());
}

#[test]
fn grid_frames_must_fit_declared_texture_dimensions() {
    let xml = "<XML><TextureInfo item=\"atlas.tga\"><Size><CX>20</CX><CY>10</CY></Size></TextureInfo>\
            <Ui2DAnimation item=\"A_DragItem\"><Grid>true</Grid><CellWidth>10</CellWidth><CellHeight>10</CellHeight>\
            <Frames><Texture>atlas.tga</Texture><Location><X>10</X></Location><Size><CX>20</CX><CY>10</CY></Size></Frames>\
            </Ui2DAnimation></XML>";
    assert!(
        Library::parse(xml, "<XML/>")
            .unwrap()
            .named_grid("A_DragItem")
            .is_none()
    );
    let valid = xml.replace("<X>10</X>", "<X>0</X>");
    assert!(
        Library::parse(&valid, "<XML/>")
            .unwrap()
            .named_grid("A_DragItem")
            .is_some()
    );
}

#[test]
fn gems_and_buttons_keep_their_names_and_pieces() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let screen = library.screen(WINDOW, "SampleWindow").unwrap();
    let Element::SpellGem(gem) = &screen.pieces[3].1 else {
        panic!("a gem")
    };
    assert_eq!(gem.id.as_deref(), Some("CSPW_Spell0"));
    assert_eq!(gem.holder.as_ref().unwrap().y, 7);
    let Element::Button(button) = &screen.pieces[4].1 else {
        panic!("a button")
    };
    assert!(button.checkbox);
    assert_eq!(button.look.normal.as_ref().unwrap().y, 18);
    assert!(button.look.flyby.is_none());
    assert_eq!(
        button.tooltip.as_deref(),
        Some("Opens and closes Your Spellbook")
    );
}

#[test]
fn a_stretched_button_hugs_the_edges_it_is_anchored_to() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let screen = library.screen(WINDOW, "Bags").unwrap();
    let Element::Button(button) = &screen.pieces[2].1 else {
        panic!("a button")
    };
    // Left and right count from the left; top and bottom from the bottom.
    assert_eq!(
        button.anchors.unwrap().within(226.0, 330.0),
        Area {
            x: 5.0,
            y: 293.0,
            width: 85.0,
            height: 32.0
        }
    );
    let Element::Button(platinum) = &screen.pieces[1].1 else {
        panic!("a button")
    };
    assert_eq!(platinum.anchors, None);
}

#[test]
fn a_setting_given_twice_counts_as_the_first_and_a_window_within_scrolls() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let text = r#"<XML>
            <Screen item="Slots"><Style_VScroll>true</Style_VScroll>
                <DrawTemplate>WDT_Plain</DrawTemplate></Screen>
            <Screen item="LootWnd"><Size><CX>120</CX><CY>420</CY></Size>
                <Style_Titlebar>true</Style_Titlebar><Style_Titlebar>false</Style_Titlebar>
                <Pieces>Slots</Pieces></Screen>
        </XML>"#;
    let screen = library.screen(text, "LootWnd").unwrap();
    assert!(screen.title_bar.is_some());
    let Element::View(view) = &screen.pieces[0].1 else {
        panic!("a view")
    };
    assert!(
        view.scrollbar
            .as_ref()
            .is_some_and(|bar| bar.up.normal.is_some())
    );
}

#[test]
fn a_window_within_a_window_stretches_with_its_anchors() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let text = r#"<XML>
            <Button item="Slot0"><ScreenID>PetBuff0</ScreenID>
                <Location><X>3</X><Y>3</Y></Location><Size><CX>24</CX><CY>24</CY></Size></Button>
            <Screen item="Buffs"><AutoStretch>true</AutoStretch>
                <LeftAnchorOffset>112</LeftAnchorOffset><TopAnchorOffset>4</TopAnchorOffset>
                <RightAnchorOffset>4</RightAnchorOffset><BottomAnchorOffset>4</BottomAnchorOffset>
                <TopAnchorToTop>true</TopAnchorToTop><BottomAnchorToTop>false</BottomAnchorToTop>
                <RightAnchorToLeft>false</RightAnchorToLeft><LeftAnchorToLeft>true</LeftAnchorToLeft>
                <Pieces>Slot0</Pieces></Screen>
            <Screen item="PetInfoWindow"><Size><CX>154</CX><CY>142</CY></Size>
                <Pieces>Buffs</Pieces></Screen>
        </XML>"#;
    let screen = library.screen(text, "PetInfoWindow").unwrap();
    let Element::View(view) = &screen.pieces[0].1 else {
        panic!("a view")
    };
    let Element::Button(slot) = &view.pieces[0].1 else {
        panic!("a button")
    };
    assert_eq!(slot.id.as_deref(), Some("PetBuff0"));
    // Inside a container 146 wide and 120 high, it keeps 112 from the
    // left and 4 from the other edges.
    assert_eq!(
        view.anchors.unwrap().within(146.0, 120.0),
        Area {
            x: 112.0,
            y: 4.0,
            width: 30.0,
            height: 112.0
        }
    );
}

#[test]
fn a_button_that_stretches_keeps_to_its_anchors() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    // The Skills window's Done button: 102 from the right, 22 above the
    // bottom, to 2 from the right and 2 below the bottom.
    let text = r#"<XML>
            <Button item="SKLW_DoneButton"><ScreenID>DoneButton</ScreenID>
                <AutoStretch>true</AutoStretch>
                <LeftAnchorOffset>102</LeftAnchorOffset><TopAnchorOffset>22</TopAnchorOffset>
                <RightAnchorOffset>2</RightAnchorOffset><BottomAnchorOffset>-2</BottomAnchorOffset>
                <TopAnchorToTop>false</TopAnchorToTop><BottomAnchorToTop>false</BottomAnchorToTop>
                <RightAnchorToLeft>false</RightAnchorToLeft><LeftAnchorToLeft>false</LeftAnchorToLeft>
                <Text>Done</Text></Button>
            <Screen item="SkillsWindow"><Size><CX>300</CX><CY>200</CY></Size>
                <Pieces>SKLW_DoneButton</Pieces></Screen>
        </XML>"#;
    let screen = library.screen(text, "SkillsWindow").unwrap();
    let Element::Button(done) = &screen.pieces[0].1 else {
        panic!("a button")
    };
    assert_eq!(
        done.anchors.unwrap().within(290.0, 170.0),
        Area {
            x: 188.0,
            y: 148.0,
            width: 100.0,
            height: 24.0
        }
    );
}

#[test]
fn a_slot_that_stretches_keeps_to_its_anchors() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    // A bag's second column kept to the window's right edge: 50 to 6 from
    // the right, 30 to 72 from the top.
    let text = r#"<XML>
            <InvSlot item="Two"><ScreenID>ContainerSlot2</ScreenID>
                <AutoStretch>true</AutoStretch>
                <LeftAnchorOffset>50</LeftAnchorOffset><TopAnchorOffset>30</TopAnchorOffset>
                <RightAnchorOffset>6</RightAnchorOffset><BottomAnchorOffset>72</BottomAnchorOffset>
                <RightAnchorToLeft>false</RightAnchorToLeft><LeftAnchorToLeft>false</LeftAnchorToLeft>
                <EQType>31</EQType></InvSlot>
            <InvSlot item="One"><Location><X>6</X><Y>30</Y></Location>
                <Size><CX>42</CX><CY>42</CY></Size><EQType>30</EQType></InvSlot>
            <Screen item="Bag"><Size><CX>100</CX><CY>200</CY></Size>
                <Pieces>Two</Pieces><Pieces>One</Pieces></Screen>
        </XML>"#;
    let screen = library.screen(text, "Bag").unwrap();
    let Element::InvSlot(two) = &screen.pieces[0].1 else {
        panic!("a slot")
    };
    assert_eq!(two.slot, Some(31));
    assert_eq!(
        two.anchors.unwrap().within(100.0, 200.0),
        Area {
            x: 50.0,
            y: 30.0,
            width: 44.0,
            height: 42.0
        }
    );
    let Element::InvSlot(one) = &screen.pieces[1].1 else {
        panic!("a slot")
    };
    assert_eq!(one.anchors, None);
}

#[test]
fn a_text_box_the_client_fills_keeps_to_its_anchors() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    // The confirmation dialog's question: 2 from three edges, 24 above
    // the bottom, where the buttons sit.
    let text = r#"<XML>
            <STMLbox item="CD_TextOutput"><ScreenID>TextOutput</ScreenID>
                <AutoStretch>true</AutoStretch>
                <LeftAnchorOffset>2</LeftAnchorOffset><TopAnchorOffset>2</TopAnchorOffset>
                <RightAnchorOffset>2</RightAnchorOffset><BottomAnchorOffset>24</BottomAnchorOffset>
                <TopAnchorToTop>true</TopAnchorToTop><BottomAnchorToTop>false</BottomAnchorToTop>
                <LeftAnchorToLeft>true</LeftAnchorToLeft><RightAnchorToLeft>false</RightAnchorToLeft>
            </STMLbox>
            <Screen item="ConfirmationDialogBox"><Size><CX>274</CX><CY>200</CY></Size>
                <Pieces>CD_TextOutput</Pieces></Screen>
        </XML>"#;
    let screen = library.screen(text, "ConfirmationDialogBox").unwrap();
    let Element::TextBox(question) = &screen.pieces[0].1 else {
        panic!("a text box")
    };
    assert_eq!(question.id.as_deref(), Some("TextOutput"));
    assert_eq!(
        question.anchors.unwrap().within(264.0, 170.0),
        Area {
            x: 2.0,
            y: 2.0,
            width: 260.0,
            height: 144.0
        }
    );
}

#[test]
fn an_stml_box_without_a_text_color_defaults_to_white() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let screen = library
        .screen(
            r#"<XML><STMLbox item="Question"/>
                <Screen item="Dialog"><Pieces>Question</Pieces></Screen></XML>"#,
            "Dialog",
        )
        .unwrap();
    let Element::TextBox(text) = &screen.pieces[0].1 else {
        panic!("an STML text box")
    };
    assert_eq!(text.color, Some([255, 255, 255]));
}

#[test]
fn an_stml_box_keeps_its_authored_text_color() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let screen = library
        .screen(
            r#"<XML><STMLbox item="Question">
                <TextColor><R>0</R><G>37</G><B>129</B></TextColor></STMLbox>
                <Screen item="Dialog"><Pieces>Question</Pieces></Screen></XML>"#,
            "Dialog",
        )
        .unwrap();
    let Element::TextBox(text) = &screen.pieces[0].1 else {
        panic!("an STML text box")
    };
    assert_eq!(text.color, Some([0, 37, 129]));
}

#[test]
fn the_stml_default_does_not_change_other_widget_classes() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let screen = library
        .screen(
            r#"<XML><Editbox item="Entry"/><Label item="Label"/>
                <Button item="Button"/>
                <Screen item="Dialog"><Pieces>Entry</Pieces><Pieces>Label</Pieces>
                <Pieces>Button</Pieces></Screen></XML>"#,
            "Dialog",
        )
        .unwrap();
    let Element::TextBox(edit) = &screen.pieces[0].1 else {
        panic!("an edit box")
    };
    let Element::Label(label) = &screen.pieces[1].1 else {
        panic!("a label")
    };
    let Element::Button(button) = &screen.pieces[2].1 else {
        panic!("a button")
    };
    assert_eq!(edit.color, None);
    assert_eq!(label.color, None);
    assert_eq!(button.text_color, None);
}

#[test]
fn pages_hold_slots_and_windows_within_windows() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    let screen = library.screen(WINDOW, "Bags").unwrap();
    let Element::Tabs(tabs) = &screen.pieces[0].1 else {
        panic!("tabs")
    };
    assert_eq!((tabs.name.as_str(), tabs.area), ("Tabs", None));
    // Its tabs and its page take the frames it names.
    let tab = tabs.tab_frame.as_ref().unwrap();
    assert_eq!(tab.top.as_ref().unwrap().y, 18);
    assert_eq!(tab.left_top.as_ref().unwrap().y, 7);
    assert!(tab.bottom.is_none());
    assert_eq!(
        tabs.page_frame.as_ref().unwrap().bottom.as_ref().unwrap().y,
        7
    );
    let page = &tabs.pages[0];
    assert_eq!(page.title.as_deref(), Some("Inventory"));
    assert_eq!(page.title_colors, [None, Some([255, 255, 0])]);
    assert_eq!(
        page.area,
        Some(Area {
            x: 0.0,
            y: 22.0,
            width: 388.0,
            height: 401.0
        })
    );
    let Element::InvSlot(slot) = &page.pieces[0].1 else {
        panic!("a slot")
    };
    assert_eq!((slot.slot, slot.area.x), (Some(1), 123.0));
    assert_eq!(slot.background.as_ref().unwrap().texture, "frame.tga");
    let Element::View(view) = &page.pieces[1].1 else {
        panic!("a view")
    };
    assert_eq!(view.name, "Figure");
    assert!(view.border && view.template.is_some());
    assert_eq!(
        view.tooltip.as_deref(),
        Some("Drop Item Here to Auto Equip")
    );
    let Element::Button(money) = &screen.pieces[1].1 else {
        panic!("a button")
    };
    let coin = money.decal.as_ref().unwrap().normal.as_ref().unwrap();
    assert_eq!(coin.texture, "frame.tga");
    assert_eq!(
        money.decal_area,
        Some(Area {
            x: 1.0,
            y: 3.0,
            width: 18.0,
            height: 18.0
        })
    );
    assert_eq!(money.text_color, Some([255, 255, 255]));
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
fn the_installed_skin_defines_the_player_and_target_windows() {
    let install = std::env::var("EQ_PROBE_INSTALL").unwrap();
    let install = Path::new(&install);
    let library = Library::read(install, "default").unwrap();
    for (file, name) in [
        ("EQUI_PlayerWindow.xml", "PlayerWindow"),
        ("EQUI_TargetWindow.xml", "TargetWindow"),
        ("EQUI_Inventory.xml", "InventoryWindow"),
    ] {
        let screen = library.window(install, "default", file, name).unwrap();
        // The inventory keeps its gauges on its first page.
        let pieces: Vec<&Element> = screen
            .pieces
            .iter()
            .flat_map(|(_, element)| match element {
                Element::Tabs(tabs) => tabs
                    .pages
                    .first()
                    .map(|page| page.pieces.iter().map(|(_, piece)| piece).collect())
                    .unwrap_or_default(),
                other => vec![other],
            })
            .collect();
        let gauges: Vec<_> = pieces
            .iter()
            .filter_map(|element| match element {
                Element::Gauge(gauge) => gauge.eq_type,
                _ => None,
            })
            .collect();
        println!("{name}: {:?} gauges {gauges:?}", screen.area);
        assert!(!gauges.is_empty(), "{name} shows a gauge");
        assert!(screen.template.is_some(), "{name} names its chrome");
    }
}

/// A login set of four files: the index's order puts the pictures and
/// templates first, a file that is not well-formed next, then the
/// screen's own file, and last the file that defines the background the
/// screen lists.
fn login_set() -> InterfaceSet {
    let shared = r#"<XML>
            <StaticAnimation item="BG_One">
                <Location><X>0</X><Y>0</Y></Location><Size><CX>256</CX><CY>256</CY></Size>
                <Animation>A_Back</Animation>
            </StaticAnimation>
            <Label item="Words"><Location><X>9</X><Y>9</Y></Location>
                <Size><CX>50</CX><CY>15</CY></Size><Text>Elsewhere</Text></Label>
        </XML>"#;
    let own = r#"<XML>
            <Label item="Words"><Location><X>1</X><Y>2</Y></Location>
                <Size><CX>50</CX><CY>15</CY></Size><Text>Own</Text><NoWrap>false</NoWrap>
            </Label>
            <Button item="Go"><ScreenID>GoButton</ScreenID><Font>4</Font>
                <Location><X>10</X><Y>20</Y></Location><Size><CX>100</CX><CY>31</CY></Size>
                <ButtonDrawTemplate><Normal>A_Fill</Normal></ButtonDrawTemplate></Button>
            <Editbox item="Name"><ScreenID>NameEdit</ScreenID><Font>4</Font>
                <DrawTemplate>WDT_Plain</DrawTemplate><Style_Border>true</Style_Border>
                <Location><X>10</X><Y>60</Y></Location><Size><CX>100</CX><CY>38</CY></Size>
            </Editbox>
            <Listbox item="List"><ScreenID>Rows</ScreenID><Font>3</Font>
                <Location><X>10</X><Y>100</Y></Location><Size><CX>100</CX><CY>80</CY></Size>
                <Columns><Width>60</Width><Heading>One</Heading></Columns></Listbox>
            <Screen item="front"><Size><CX>640</CX><CY>480</CY></Size>
                <Pieces>BG_One</Pieces><Pieces>Words</Pieces><Pieces>Go</Pieces>
                <Pieces>Name</Pieces><Pieces>List</Pieces><Pieces>Nowhere</Pieces>
            </Screen>
        </XML>"#;
    InterfaceSet::parse(vec![
        ("Pictures.xml".into(), ANIMATIONS.into()),
        ("Templates.xml".into(), TEMPLATES.into()),
        ("Broken.xml".into(), "<XML><Label item=\"x\"></XML>".into()),
        ("Front.xml".into(), own.into()),
        ("Shared.xml".into(), shared.into()),
    ])
}

#[test]
fn a_screen_of_a_set_finds_its_pieces_in_the_sets_other_files() {
    let set = login_set();
    let screen = set.screen("front.XML", "front").unwrap();
    let names: Vec<_> = screen
        .pieces
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    // A piece no file defines is left out, as a window's always was.
    assert_eq!(names, ["BG_One", "Words", "Go", "Name", "List"]);
    let Element::Image {
        area,
        piece: Some(piece),
        ..
    } = &screen.pieces[0].1
    else {
        panic!("a picture")
    };
    assert_eq!((area.width, piece.texture.as_str()), (256.0, "pieces.tga"));
    // The screen's own file wins over another's element of the same name.
    let Element::Label(words) = &screen.pieces[1].1 else {
        panic!("a label")
    };
    assert_eq!((words.text.as_str(), words.wraps), ("Own", true));
    let fonts: Vec<_> = screen.pieces[2..]
        .iter()
        .map(|(_, element)| match element {
            Element::Button(button) => button.font,
            Element::TextBox(text) => text.font,
            Element::Listbox(list) => list.font,
            _ => None,
        })
        .collect();
    assert_eq!(fonts, [Some(4), Some(4), Some(3)]);
    let Element::TextBox(name) = &screen.pieces[3].1 else {
        panic!("a box")
    };
    assert!(
        name.template.is_some(),
        "the set's templates draw its boxes"
    );
    assert!(matches!(
        set.screen("Broken.xml", "x"),
        Err(UiLayoutError::MissingFile(file)) if file == "Broken.xml"
    ));
    assert!(matches!(
        set.screen("Front.xml", "Words"),
        Err(UiLayoutError::MissingWindow(name)) if name == "Words"
    ));
}

#[test]
fn a_set_is_read_from_the_files_its_index_names() {
    let install = std::env::temp_dir().join(format!("eq-client-sidl-set-{}", std::process::id()));
    let default = install.join("uifiles").join("default");
    let painted = install.join("uifiles").join("painted");
    std::fs::create_dir_all(&default).unwrap();
    std::fs::create_dir_all(&painted).unwrap();
    std::fs::write(
        default.join(LOGIN_SET),
        "<XML><Composite><Include>Pictures.xml</Include><Include>Front.xml</Include>\
             <Include>Absent.xml</Include><Include>../Outside.xml</Include></Composite></XML>",
    )
    .unwrap();
    std::fs::write(default.join("Pictures.xml"), ANIMATIONS).unwrap();
    let front = |words: &str| {
        format!(
            "<XML><Label item=\"Words\"><Size><CX>9</CX><CY>9</CY></Size>\
                 <Text>{words}</Text></Label>\
                 <Screen item=\"front\"><Pieces>Words</Pieces></Screen></XML>"
        )
    };
    std::fs::write(default.join("Front.xml"), front("Default")).unwrap();
    std::fs::write(painted.join("Front.xml"), front("Painted")).unwrap();
    let read = |skin: &str| {
        let set = InterfaceSet::read(&install, skin, LOGIN_SET).unwrap();
        let screen = set.screen("Front.xml", "front").unwrap();
        let Element::Label(words) = &screen.pieces[0].1 else {
            panic!("a label")
        };
        (set.files.len(), words.text.clone(), words.wraps)
    };
    let (default_read, painted_read) = (read("default"), read("painted"));
    std::fs::remove_dir_all(&install).unwrap();
    // The skin's own file wins; a file neither skin has, or that would
    // leave the skin's folder, is left out. A label that says nothing of
    // wrapping keeps to one line.
    assert_eq!(default_read, (2, "Default".to_owned(), false));
    assert_eq!(painted_read, (2, "Painted".to_owned(), false));
}

#[test]
#[ignore = "requires EQ_PROBE_INSTALL, a user-owned client installation"]
fn the_installed_login_set_defines_the_login_and_server_screens() {
    let install = std::env::var("EQ_PROBE_INSTALL").unwrap();
    let set = InterfaceSet::read(Path::new(&install), "default", LOGIN_SET).unwrap();
    for (file, name) in [
        ("EQLSUI_ConnectWnd.xml", "connect"),
        ("EQLSUI_ServerSelectWnd.xml", "serverselect"),
    ] {
        let screen = set.screen(file, name).unwrap();
        // Names, kinds and places only: never the skin's words.
        println!("{name}: {:?}", screen.area);
        for (piece, element) in &screen.pieces {
            let (kind, area) = match element {
                Element::Image { area, .. } => ("picture", Some(*area)),
                Element::Label(label) => ("label", Some(label.area)),
                Element::Button(button) => ("button", Some(button.area)),
                Element::TextBox(text) => ("box", Some(text.area)),
                Element::Listbox(list) => ("list", list.area),
                Element::View(view) => ("view", Some(view.area)),
                _ => ("other", None),
            };
            println!("  {piece}: {kind} {area:?}");
        }
        let pictures = screen
            .pieces
            .iter()
            .filter(|(_, element)| matches!(element, Element::Image { .. }))
            .count();
        assert!(pictures > 0, "{name} draws its background");
    }
}

#[test]
fn a_file_without_the_window_says_so() {
    let library = Library::parse(ANIMATIONS, TEMPLATES).unwrap();
    assert!(matches!(
        library.screen(WINDOW, "OtherWindow"),
        Err(UiLayoutError::MissingWindow(name)) if name == "OtherWindow"
    ));
}

#[test]
fn text_boxes_preserve_single_line_edits_without_discarding_explicit_scrollbars() {
    let library = Library::parse(
        "<XML/>",
        r#"<XML><WindowDrawTemplate item="Inner"><VSBTemplate/></WindowDrawTemplate></XML>"#,
    )
    .unwrap();
    for (kind, style, single_line) in [
        ("Editbox", "", true),
        ("Editbox", "<Style_Multiline>false</Style_Multiline>", true),
        ("Editbox", "<Style_Multiline>true</Style_Multiline>", false),
        ("STMLbox", "", false),
        ("STMLbox", "<Style_Multiline>false</Style_Multiline>", false),
    ] {
        for scroll in [false, true] {
            let xml = format!(
                r#"<XML><{kind} item="Entry"><ScreenID>Entry</ScreenID><DrawTemplate>Inner</DrawTemplate>
            <Size><CX>90</CX><CY>20</CY></Size><Font>3</Font><Style_VScroll>{scroll}</Style_VScroll>{style}</{kind}>
            <Screen item="Example"><Pieces>Entry</Pieces></Screen></XML>"#
            );
            let screen = library.screen(&xml, "Example").unwrap();
            let Element::TextBox(field) = &screen.pieces[0].1 else {
                panic!("text box missing")
            };
            assert_eq!(field.single_line, single_line, "{kind} {style}");
            assert_eq!(field.scrollbar.is_some(), scroll);
            assert_eq!((field.area.width, field.area.height), (90.0, 20.0));
            assert_eq!(field.font, Some(3));
            assert_eq!(field.id.as_deref(), Some("Entry"));
        }
    }
}

#[test]
fn a_vertical_layout_box_stacks_its_pieces_and_the_last_takes_what_is_left() {
    let library = Library::parse("<XML/>", "<XML/>").unwrap();
    let xml = r#"<XML>
        <Screen item="Top"><Location><X>7</X><Y>9</Y></Location><Size><CX>30</CX><CY>50</CY></Size></Screen>
        <Screen item="Middle"><Size><CX>30</CX><CY>20</CY></Size></Screen>
        <STMLbox item="Words"><ScreenID>Words</ScreenID><Location><X>0</X><Y>999</Y></Location><Size><CX>30</CX><CY>10</CY></Size></STMLbox>
        <VerticalLayoutBox item="Stack"><AutoStretch>true</AutoStretch><LeftAnchorOffset>2</LeftAnchorOffset><TopAnchorOffset>2</TopAnchorOffset><RightAnchorOffset>2</RightAnchorOffset><BottomAnchorOffset>26</BottomAnchorOffset><RightAnchorToLeft>false</RightAnchorToLeft><BottomAnchorToTop>false</BottomAnchorToTop><Spacing>4</Spacing><Pieces>Top</Pieces><Pieces>Middle</Pieces><Pieces>Words</Pieces></VerticalLayoutBox>
        <Screen item="Example"><Size><CX>300</CX><CY>250</CY></Size><Pieces>Stack</Pieces></Screen></XML>"#;
    let screen = library.screen(xml, "Example").unwrap();
    let Element::View(stack) = &screen.pieces[0].1 else {
        panic!("the box is drawn as a view: {:?}", screen.pieces);
    };
    for (height, last) in [(150.0, 72.0), (400.0, 322.0)] {
        let placed: Vec<_> = stack
            .pieces
            .iter()
            .map(|(_, piece)| match piece {
                Element::View(view) => view.anchors,
                Element::TextBox(text) => text.anchors,
                _ => None,
            })
            .map(|anchors| anchors.unwrap().within(200.0, height))
            .map(|area| (area.x, area.y, area.width, area.height))
            .collect();
        assert_eq!(
            placed,
            [
                (0.0, 0.0, 200.0, 50.0),
                (0.0, 54.0, 200.0, 20.0),
                (0.0, 78.0, 200.0, last),
            ]
        );
    }
}

/// The files of a skin are one namespace: a window finds a picture that only
/// another window's file defines, and the shared files win over both.
#[test]
fn a_window_finds_a_picture_another_window_of_the_skin_defines() {
    let install = std::env::temp_dir().join(format!("eq-client-sidl-one-{}", std::process::id()));
    let skin = install.join("uifiles").join("default");
    std::fs::create_dir_all(&skin).unwrap();
    let picture = |name: &str, texture: &str| {
        format!(
            r#"<Ui2DAnimation item="{name}"><Frames><Texture>{texture}</Texture><Location><X>0</X><Y>0</Y></Location><Size><CX>9</CX><CY>9</CY></Size></Frames></Ui2DAnimation>"#
        )
    };
    let write = |file: &str, body: &str| {
        std::fs::write(skin.join(file), format!("<XML>{body}</XML>")).unwrap();
    };
    write(
        "EQUI.xml",
        "<Composite><Include>EQUI_Animations.xml</Include><Include>EQUI_Shop.xml</Include>
        <Include>EQUI_Broken.xml</Include><Include>EQUI_Gone.xml</Include></Composite>",
    );
    write("EQUI_Animations.xml", &picture("A_Both", "shared.tga"));
    write("EQUI_Templates.xml", "");
    write(
        "EQUI_Shop.xml",
        &(picture("A_ShopDone", "shop.tga") + &picture("A_Both", "shop.tga")),
    );
    write("EQUI_Broken.xml", "<Ui2DAnimation");
    let library = Library::read(&install, "default").unwrap();
    let texture = |name: &str| library.named_piece(name).map(|piece| piece.texture);
    assert_eq!(texture("A_ShopDone").as_deref(), Some("shop.tga"));
    assert_eq!(texture("A_Both").as_deref(), Some("shared.tga"));
    // A skin without an index still has the shared files' pictures.
    std::fs::remove_file(skin.join("EQUI.xml")).unwrap();
    let library = Library::read(&install, "default").unwrap();
    assert!(library.named_piece("A_Both").is_some());
    assert_eq!(library.named_piece("A_ShopDone"), None);
    std::fs::remove_dir_all(&install).unwrap();
}

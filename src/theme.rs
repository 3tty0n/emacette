use crate::syntax::{Tok, TOK_COUNT};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Option<u8>,
    pub bg: Option<u8>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

impl Style {
    pub const fn plain() -> Self {
        Self {
            fg: None,
            bg: None,
            bold: false,
            italic: false,
            underline: false,
        }
    }

    pub const fn fg(color: u8) -> Self {
        Self {
            fg: Some(color),
            ..Self::plain()
        }
    }

    pub const fn bg(color: u8) -> Self {
        Self {
            bg: Some(color),
            ..Self::plain()
        }
    }

    pub const fn bold(self) -> Self {
        Self { bold: true, ..self }
    }

    pub const fn italic(self) -> Self {
        Self {
            italic: true,
            ..self
        }
    }

    pub const fn underline(self) -> Self {
        Self {
            underline: true,
            ..self
        }
    }

    pub const fn with_bg(self, color: u8) -> Self {
        Self {
            bg: Some(color),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeName {
    Dark,
    Light,
    SolarizedDark,
    SolarizedLight,
    GruvboxDark,
    GruvboxLight,
    Nord,
    Dracula,
    Monokai,
    OneDark,
    TokyoNight,
}

impl ThemeName {
    pub const ALL: [ThemeName; 11] = [
        ThemeName::Dark,
        ThemeName::Light,
        ThemeName::SolarizedDark,
        ThemeName::SolarizedLight,
        ThemeName::GruvboxDark,
        ThemeName::GruvboxLight,
        ThemeName::Nord,
        ThemeName::Dracula,
        ThemeName::Monokai,
        ThemeName::OneDark,
        ThemeName::TokyoNight,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ThemeName::Dark => "dark",
            ThemeName::Light => "light",
            ThemeName::SolarizedDark => "solarized-dark",
            ThemeName::SolarizedLight => "solarized-light",
            ThemeName::GruvboxDark => "gruvbox-dark",
            ThemeName::GruvboxLight => "gruvbox-light",
            ThemeName::Nord => "nord",
            ThemeName::Dracula => "dracula",
            ThemeName::Monokai => "monokai",
            ThemeName::OneDark => "one-dark",
            ThemeName::TokyoNight => "tokyo-night",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let key = s.trim().to_ascii_lowercase().replace(['-', '_', ' '], "");
        match key.as_str() {
            "dark" | "default" => Some(ThemeName::Dark),
            "light" => Some(ThemeName::Light),
            "solarizeddark" => Some(ThemeName::SolarizedDark),
            "solarizedlight" => Some(ThemeName::SolarizedLight),
            "gruvbox" | "gruvboxdark" => Some(ThemeName::GruvboxDark),
            "gruvboxlight" => Some(ThemeName::GruvboxLight),
            "nord" => Some(ThemeName::Nord),
            "dracula" => Some(ThemeName::Dracula),
            "monokai" => Some(ThemeName::Monokai),
            "onedark" => Some(ThemeName::OneDark),
            "tokyonight" => Some(ThemeName::TokyoNight),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct Theme {
    pub syntax: [Style; TOK_COUNT],
    pub text: Style,
    pub gutter: Style,
    pub gutter_current: Style,
    pub modeline: Style,
    pub modeline_accent: Style,
    pub minibuffer: Style,
    pub prompt: Style,
    pub region: Style,
    pub search: Style,
    pub trailing_ws: Style,
    pub help_heading: Style,
    pub help_key: Style,
    pub help_dim: Style,
    pub fill: Style,
    pub completion: Style,
    pub completion_selected: Style,
    pub spell: Style,
    pub diagnostic_error: Style,
    pub diagnostic_warning: Style,
    pub diagnostic_information: Style,
    pub diagnostic_hint: Style,
    pub tab_bar: Style,
    pub tab_active: Style,
    pub rainbow: [Style; 6],
}

impl Theme {
    pub fn by_name(name: ThemeName) -> Theme {
        match name {
            ThemeName::Dark => Theme::dark(),
            ThemeName::Light => Theme::light(),
            ThemeName::SolarizedDark => Theme::solarized_dark(),
            ThemeName::SolarizedLight => Theme::solarized_light(),
            ThemeName::GruvboxDark => Theme::gruvbox_dark(),
            ThemeName::GruvboxLight => Theme::gruvbox_light(),
            ThemeName::Nord => Theme::nord(),
            ThemeName::Dracula => Theme::dracula(),
            ThemeName::Monokai => Theme::monokai(),
            ThemeName::OneDark => Theme::one_dark(),
            ThemeName::TokyoNight => Theme::tokyo_night(),
        }
    }

    pub fn tok(&self, tok: Tok) -> Style {
        self.syntax[tok as usize]
    }

    pub fn dark() -> Theme {
        let syntax = [
            Style::fg(81).bold(),
            Style::fg(114),
            Style::fg(179),
            Style::fg(222),
            Style::fg(150),
            Style::fg(244),
            Style::fg(180),
            Style::fg(210),
            Style::fg(176),
            Style::fg(117).bold(),
            Style::fg(223).italic(),
            Style::fg(75).underline(),
            Style::fg(120).with_bg(22),
            Style::fg(210).with_bg(52),
            Style::fg(81).with_bg(236),
            Style::fg(246),
        ];
        Theme {
            syntax,
            text: Style::plain(),
            gutter: Style::fg(240),
            gutter_current: Style::fg(252).bold(),
            modeline: Style::fg(252).with_bg(236),
            modeline_accent: Style::fg(81).with_bg(236).bold(),
            minibuffer: Style::fg(252).with_bg(234),
            prompt: Style::fg(81).with_bg(234).bold(),
            region: Style::plain().with_bg(237),
            search: Style::fg(231).with_bg(58),
            trailing_ws: Style::plain().with_bg(52),
            help_heading: Style::fg(81).bold(),
            help_key: Style::fg(222),
            help_dim: Style::fg(244),
            fill: Style::fg(238),
            completion: Style::fg(250).with_bg(236),
            completion_selected: Style::fg(231).with_bg(60).bold(),
            spell: Style::fg(203).underline(),
            diagnostic_error: Style::fg(203).underline(),
            diagnostic_warning: Style::fg(221).underline(),
            diagnostic_information: Style::fg(117).underline(),
            diagnostic_hint: Style::fg(244).underline(),
            tab_bar: Style::fg(250).with_bg(236),
            tab_active: Style::fg(231).with_bg(60).bold(),
            rainbow: [
                Style::fg(203).bold(),
                Style::fg(221).bold(),
                Style::fg(117).bold(),
                Style::fg(114).bold(),
                Style::fg(179).bold(),
                Style::fg(141).bold(),
            ],
        }
    }

    pub fn light() -> Theme {
        let syntax = [
            Style::fg(25).bold(),
            Style::fg(28),
            Style::fg(130),
            Style::fg(160),
            Style::fg(28),
            Style::fg(244),
            Style::fg(94),
            Style::fg(90),
            Style::fg(55),
            Style::fg(25).bold(),
            Style::fg(90).italic(),
            Style::fg(26).underline(),
            Style::fg(22).with_bg(194),
            Style::fg(124).with_bg(224),
            Style::fg(25).with_bg(254),
            Style::fg(240),
        ];
        Theme {
            syntax,
            text: Style::plain(),
            gutter: Style::fg(250),
            gutter_current: Style::fg(236).bold(),
            modeline: Style::fg(235).with_bg(254),
            modeline_accent: Style::fg(25).with_bg(254).bold(),
            minibuffer: Style::fg(235).with_bg(255),
            prompt: Style::fg(25).with_bg(255).bold(),
            region: Style::plain().with_bg(254),
            search: Style::fg(16).with_bg(226),
            trailing_ws: Style::plain().with_bg(217),
            help_heading: Style::fg(25).bold(),
            help_key: Style::fg(160),
            help_dim: Style::fg(244),
            fill: Style::fg(250),
            completion: Style::fg(235).with_bg(253),
            completion_selected: Style::fg(16).with_bg(153).bold(),
            spell: Style::fg(160).underline(),
            diagnostic_error: Style::fg(160).underline(),
            diagnostic_warning: Style::fg(130).underline(),
            diagnostic_information: Style::fg(25).underline(),
            diagnostic_hint: Style::fg(240).underline(),
            tab_bar: Style::fg(235).with_bg(253),
            tab_active: Style::fg(16).with_bg(153).bold(),
            rainbow: [
                Style::fg(160).bold(),
                Style::fg(130).bold(),
                Style::fg(25).bold(),
                Style::fg(28).bold(),
                Style::fg(90).bold(),
                Style::fg(129).bold(),
            ],
        }
    }

    pub fn solarized_dark() -> Theme {
        let syntax = [
            Style::fg(100).bold(),
            Style::fg(136),
            Style::fg(37),
            Style::fg(32),
            Style::fg(37),
            Style::fg(242),
            Style::fg(37),
            Style::fg(100),
            Style::fg(166),
            Style::fg(32).bold(),
            Style::fg(136).italic(),
            Style::fg(32).underline(),
            Style::fg(100).with_bg(22),
            Style::fg(160).with_bg(52),
            Style::fg(32).with_bg(235),
            Style::fg(242),
        ];
        Theme {
            syntax,
            text: Style::fg(245),
            gutter: Style::fg(240),
            gutter_current: Style::fg(245).bold(),
            modeline: Style::fg(245).with_bg(235),
            modeline_accent: Style::fg(32).with_bg(235).bold(),
            minibuffer: Style::fg(245).with_bg(234),
            prompt: Style::fg(32).with_bg(234).bold(),
            region: Style::plain().with_bg(236),
            search: Style::fg(234).with_bg(136),
            trailing_ws: Style::plain().with_bg(52),
            help_heading: Style::fg(32).bold(),
            help_key: Style::fg(136),
            help_dim: Style::fg(242),
            fill: Style::fg(238),
            completion: Style::fg(245).with_bg(236),
            completion_selected: Style::fg(234).with_bg(32).bold(),
            spell: Style::fg(160).underline(),
            diagnostic_error: Style::fg(160).underline(),
            diagnostic_warning: Style::fg(136).underline(),
            diagnostic_information: Style::fg(32).underline(),
            diagnostic_hint: Style::fg(242).underline(),
            tab_bar: Style::fg(245).with_bg(236),
            tab_active: Style::fg(234).with_bg(32).bold(),
            rainbow: [
                Style::fg(160).bold(),
                Style::fg(136).bold(),
                Style::fg(32).bold(),
                Style::fg(100).bold(),
                Style::fg(37).bold(),
                Style::fg(62).bold(),
            ],
        }
    }

    pub fn solarized_light() -> Theme {
        let syntax = [
            Style::fg(100).bold(),
            Style::fg(136),
            Style::fg(37),
            Style::fg(32),
            Style::fg(37),
            Style::fg(247),
            Style::fg(37),
            Style::fg(100),
            Style::fg(166),
            Style::fg(32).bold(),
            Style::fg(136).italic(),
            Style::fg(32).underline(),
            Style::fg(22).with_bg(194),
            Style::fg(124).with_bg(224),
            Style::fg(32).with_bg(255),
            Style::fg(243),
        ];
        Theme {
            syntax,
            text: Style::fg(243),
            gutter: Style::fg(246),
            gutter_current: Style::fg(240).bold(),
            modeline: Style::fg(240).with_bg(254),
            modeline_accent: Style::fg(32).with_bg(254).bold(),
            minibuffer: Style::fg(240).with_bg(255),
            prompt: Style::fg(32).with_bg(255).bold(),
            region: Style::plain().with_bg(254),
            search: Style::fg(230).with_bg(136),
            trailing_ws: Style::plain().with_bg(217),
            help_heading: Style::fg(32).bold(),
            help_key: Style::fg(166),
            help_dim: Style::fg(247),
            fill: Style::fg(246),
            completion: Style::fg(240).with_bg(253),
            completion_selected: Style::fg(16).with_bg(153).bold(),
            spell: Style::fg(160).underline(),
            diagnostic_error: Style::fg(160).underline(),
            diagnostic_warning: Style::fg(136).underline(),
            diagnostic_information: Style::fg(32).underline(),
            diagnostic_hint: Style::fg(240).underline(),
            tab_bar: Style::fg(240).with_bg(253),
            tab_active: Style::fg(16).with_bg(153).bold(),
            rainbow: [
                Style::fg(160).bold(),
                Style::fg(136).bold(),
                Style::fg(32).bold(),
                Style::fg(100).bold(),
                Style::fg(37).bold(),
                Style::fg(62).bold(),
            ],
        }
    }

    pub fn gruvbox_dark() -> Theme {
        let syntax = [
            Style::fg(203).bold(),
            Style::fg(214),
            Style::fg(175),
            Style::fg(142),
            Style::fg(142),
            Style::fg(245),
            Style::fg(175),
            Style::fg(109),
            Style::fg(208),
            Style::fg(214).bold(),
            Style::fg(214).italic(),
            Style::fg(109).underline(),
            Style::fg(142).with_bg(22),
            Style::fg(203).with_bg(52),
            Style::fg(109).with_bg(237),
            Style::fg(245),
        ];
        Theme {
            syntax,
            text: Style::fg(223),
            gutter: Style::fg(245),
            gutter_current: Style::fg(223).bold(),
            modeline: Style::fg(223).with_bg(237),
            modeline_accent: Style::fg(214).with_bg(237).bold(),
            minibuffer: Style::fg(223).with_bg(235),
            prompt: Style::fg(214).with_bg(235).bold(),
            region: Style::plain().with_bg(239),
            search: Style::fg(235).with_bg(214),
            trailing_ws: Style::plain().with_bg(52),
            help_heading: Style::fg(214).bold(),
            help_key: Style::fg(142),
            help_dim: Style::fg(245),
            fill: Style::fg(243),
            completion: Style::fg(223).with_bg(237),
            completion_selected: Style::fg(235).with_bg(142).bold(),
            spell: Style::fg(203).underline(),
            diagnostic_error: Style::fg(203).underline(),
            diagnostic_warning: Style::fg(214).underline(),
            diagnostic_information: Style::fg(109).underline(),
            diagnostic_hint: Style::fg(245).underline(),
            tab_bar: Style::fg(223).with_bg(237),
            tab_active: Style::fg(235).with_bg(142).bold(),
            rainbow: [
                Style::fg(203).bold(),
                Style::fg(214).bold(),
                Style::fg(142).bold(),
                Style::fg(109).bold(),
                Style::fg(175).bold(),
                Style::fg(208).bold(),
            ],
        }
    }

    pub fn gruvbox_light() -> Theme {
        let syntax = [
            Style::fg(124).bold(),
            Style::fg(136),
            Style::fg(126),
            Style::fg(100),
            Style::fg(100),
            Style::fg(243),
            Style::fg(126),
            Style::fg(24),
            Style::fg(130),
            Style::fg(136).bold(),
            Style::fg(136).italic(),
            Style::fg(24).underline(),
            Style::fg(22).with_bg(194),
            Style::fg(124).with_bg(224),
            Style::fg(24).with_bg(230),
            Style::fg(243),
        ];
        Theme {
            syntax,
            text: Style::fg(237),
            gutter: Style::fg(243),
            gutter_current: Style::fg(237).bold(),
            modeline: Style::fg(237).with_bg(187),
            modeline_accent: Style::fg(136).with_bg(187).bold(),
            minibuffer: Style::fg(237).with_bg(230),
            prompt: Style::fg(136).with_bg(230).bold(),
            region: Style::plain().with_bg(187),
            search: Style::fg(230).with_bg(136),
            trailing_ws: Style::plain().with_bg(217),
            help_heading: Style::fg(136).bold(),
            help_key: Style::fg(130),
            help_dim: Style::fg(243),
            fill: Style::fg(243),
            completion: Style::fg(237).with_bg(223),
            completion_selected: Style::fg(230).with_bg(100).bold(),
            spell: Style::fg(124).underline(),
            diagnostic_error: Style::fg(124).underline(),
            diagnostic_warning: Style::fg(130).underline(),
            diagnostic_information: Style::fg(24).underline(),
            diagnostic_hint: Style::fg(243).underline(),
            tab_bar: Style::fg(237).with_bg(223),
            tab_active: Style::fg(230).with_bg(100).bold(),
            rainbow: [
                Style::fg(124).bold(),
                Style::fg(136).bold(),
                Style::fg(100).bold(),
                Style::fg(24).bold(),
                Style::fg(126).bold(),
                Style::fg(130).bold(),
            ],
        }
    }

    pub fn nord() -> Theme {
        let syntax = [
            Style::fg(110).bold(),
            Style::fg(109),
            Style::fg(139),
            Style::fg(110),
            Style::fg(108),
            Style::fg(244),
            Style::fg(139),
            Style::fg(110),
            Style::fg(173),
            Style::fg(110).bold(),
            Style::fg(139).italic(),
            Style::fg(110).underline(),
            Style::fg(108).with_bg(22),
            Style::fg(167).with_bg(52),
            Style::fg(110).with_bg(238),
            Style::fg(244),
        ];
        Theme {
            syntax,
            text: Style::fg(253),
            gutter: Style::fg(243),
            gutter_current: Style::fg(253).bold(),
            modeline: Style::fg(253).with_bg(239),
            modeline_accent: Style::fg(110).with_bg(239).bold(),
            minibuffer: Style::fg(253).with_bg(237),
            prompt: Style::fg(110).with_bg(237).bold(),
            region: Style::plain().with_bg(240),
            search: Style::fg(237).with_bg(180),
            trailing_ws: Style::plain().with_bg(52),
            help_heading: Style::fg(110).bold(),
            help_key: Style::fg(173),
            help_dim: Style::fg(244),
            fill: Style::fg(242),
            completion: Style::fg(253).with_bg(239),
            completion_selected: Style::fg(237).with_bg(110).bold(),
            spell: Style::fg(167).underline(),
            diagnostic_error: Style::fg(167).underline(),
            diagnostic_warning: Style::fg(180).underline(),
            diagnostic_information: Style::fg(110).underline(),
            diagnostic_hint: Style::fg(244).underline(),
            tab_bar: Style::fg(253).with_bg(239),
            tab_active: Style::fg(237).with_bg(110).bold(),
            rainbow: [
                Style::fg(167).bold(),
                Style::fg(180).bold(),
                Style::fg(108).bold(),
                Style::fg(110).bold(),
                Style::fg(139).bold(),
                Style::fg(173).bold(),
            ],
        }
    }

    pub fn dracula() -> Theme {
        let syntax = [
            Style::fg(212).bold(),
            Style::fg(117),
            Style::fg(141),
            Style::fg(84),
            Style::fg(228),
            Style::fg(61),
            Style::fg(141),
            Style::fg(212),
            Style::fg(215),
            Style::fg(212).bold(),
            Style::fg(228).italic(),
            Style::fg(117).underline(),
            Style::fg(84).with_bg(22),
            Style::fg(203).with_bg(52),
            Style::fg(117).with_bg(239),
            Style::fg(61),
        ];
        Theme {
            syntax,
            text: Style::fg(255),
            gutter: Style::fg(61),
            gutter_current: Style::fg(255).bold(),
            modeline: Style::fg(255).with_bg(239),
            modeline_accent: Style::fg(212).with_bg(239).bold(),
            minibuffer: Style::fg(255).with_bg(236),
            prompt: Style::fg(212).with_bg(236).bold(),
            region: Style::plain().with_bg(239),
            search: Style::fg(236).with_bg(228),
            trailing_ws: Style::plain().with_bg(52),
            help_heading: Style::fg(212).bold(),
            help_key: Style::fg(84),
            help_dim: Style::fg(61),
            fill: Style::fg(239),
            completion: Style::fg(255).with_bg(239),
            completion_selected: Style::fg(236).with_bg(141).bold(),
            spell: Style::fg(203).underline(),
            diagnostic_error: Style::fg(203).underline(),
            diagnostic_warning: Style::fg(228).underline(),
            diagnostic_information: Style::fg(117).underline(),
            diagnostic_hint: Style::fg(61).underline(),
            tab_bar: Style::fg(255).with_bg(239),
            tab_active: Style::fg(236).with_bg(141).bold(),
            rainbow: [
                Style::fg(212).bold(),
                Style::fg(228).bold(),
                Style::fg(84).bold(),
                Style::fg(117).bold(),
                Style::fg(141).bold(),
                Style::fg(215).bold(),
            ],
        }
    }

    pub fn monokai() -> Theme {
        let syntax = [
            Style::fg(197).bold(),
            Style::fg(81),
            Style::fg(141),
            Style::fg(148),
            Style::fg(186),
            Style::fg(242),
            Style::fg(141),
            Style::fg(197),
            Style::fg(208),
            Style::fg(197).bold(),
            Style::fg(186).italic(),
            Style::fg(81).underline(),
            Style::fg(148).with_bg(22),
            Style::fg(197).with_bg(52),
            Style::fg(81).with_bg(236),
            Style::fg(242),
        ];
        Theme {
            syntax,
            text: Style::fg(255),
            gutter: Style::fg(242),
            gutter_current: Style::fg(255).bold(),
            modeline: Style::fg(255).with_bg(236),
            modeline_accent: Style::fg(197).with_bg(236).bold(),
            minibuffer: Style::fg(255).with_bg(235),
            prompt: Style::fg(197).with_bg(235).bold(),
            region: Style::plain().with_bg(237),
            search: Style::fg(235).with_bg(186),
            trailing_ws: Style::plain().with_bg(52),
            help_heading: Style::fg(197).bold(),
            help_key: Style::fg(148),
            help_dim: Style::fg(242),
            fill: Style::fg(240),
            completion: Style::fg(255).with_bg(236),
            completion_selected: Style::fg(235).with_bg(148).bold(),
            spell: Style::fg(197).underline(),
            diagnostic_error: Style::fg(197).underline(),
            diagnostic_warning: Style::fg(208).underline(),
            diagnostic_information: Style::fg(81).underline(),
            diagnostic_hint: Style::fg(242).underline(),
            tab_bar: Style::fg(255).with_bg(236),
            tab_active: Style::fg(235).with_bg(148).bold(),
            rainbow: [
                Style::fg(197).bold(),
                Style::fg(208).bold(),
                Style::fg(148).bold(),
                Style::fg(81).bold(),
                Style::fg(141).bold(),
                Style::fg(186).bold(),
            ],
        }
    }

    pub fn one_dark() -> Theme {
        let syntax = [
            Style::fg(176).bold(),
            Style::fg(73),
            Style::fg(180),
            Style::fg(75),
            Style::fg(108),
            Style::fg(241),
            Style::fg(180),
            Style::fg(73),
            Style::fg(176),
            Style::fg(75).bold(),
            Style::fg(180).italic(),
            Style::fg(75).underline(),
            Style::fg(108).with_bg(22),
            Style::fg(168).with_bg(52),
            Style::fg(75).with_bg(236),
            Style::fg(241),
        ];
        Theme {
            syntax,
            text: Style::fg(249),
            gutter: Style::fg(241),
            gutter_current: Style::fg(249).bold(),
            modeline: Style::fg(249).with_bg(236),
            modeline_accent: Style::fg(75).with_bg(236).bold(),
            minibuffer: Style::fg(249).with_bg(235),
            prompt: Style::fg(75).with_bg(235).bold(),
            region: Style::plain().with_bg(238),
            search: Style::fg(235).with_bg(180),
            trailing_ws: Style::plain().with_bg(52),
            help_heading: Style::fg(75).bold(),
            help_key: Style::fg(108),
            help_dim: Style::fg(241),
            fill: Style::fg(238),
            completion: Style::fg(249).with_bg(236),
            completion_selected: Style::fg(235).with_bg(75).bold(),
            spell: Style::fg(168).underline(),
            diagnostic_error: Style::fg(168).underline(),
            diagnostic_warning: Style::fg(180).underline(),
            diagnostic_information: Style::fg(75).underline(),
            diagnostic_hint: Style::fg(241).underline(),
            tab_bar: Style::fg(249).with_bg(236),
            tab_active: Style::fg(235).with_bg(75).bold(),
            rainbow: [
                Style::fg(168).bold(),
                Style::fg(180).bold(),
                Style::fg(108).bold(),
                Style::fg(75).bold(),
                Style::fg(176).bold(),
                Style::fg(73).bold(),
            ],
        }
    }

    pub fn tokyo_night() -> Theme {
        let syntax = [
            Style::fg(141).bold(),
            Style::fg(117),
            Style::fg(215),
            Style::fg(111),
            Style::fg(149),
            Style::fg(60),
            Style::fg(215),
            Style::fg(111),
            Style::fg(204),
            Style::fg(111).bold(),
            Style::fg(179).italic(),
            Style::fg(111).underline(),
            Style::fg(149).with_bg(22),
            Style::fg(204).with_bg(52),
            Style::fg(111).with_bg(236),
            Style::fg(60),
        ];
        Theme {
            syntax,
            text: Style::fg(189),
            gutter: Style::fg(60),
            gutter_current: Style::fg(189).bold(),
            modeline: Style::fg(189).with_bg(236),
            modeline_accent: Style::fg(111).with_bg(236).bold(),
            minibuffer: Style::fg(189).with_bg(234),
            prompt: Style::fg(111).with_bg(234).bold(),
            region: Style::plain().with_bg(238),
            search: Style::fg(234).with_bg(179),
            trailing_ws: Style::plain().with_bg(52),
            help_heading: Style::fg(111).bold(),
            help_key: Style::fg(149),
            help_dim: Style::fg(60),
            fill: Style::fg(238),
            completion: Style::fg(189).with_bg(236),
            completion_selected: Style::fg(234).with_bg(111).bold(),
            spell: Style::fg(204).underline(),
            diagnostic_error: Style::fg(204).underline(),
            diagnostic_warning: Style::fg(179).underline(),
            diagnostic_information: Style::fg(111).underline(),
            diagnostic_hint: Style::fg(60).underline(),
            tab_bar: Style::fg(189).with_bg(236),
            tab_active: Style::fg(234).with_bg(111).bold(),
            rainbow: [
                Style::fg(204).bold(),
                Style::fg(179).bold(),
                Style::fg(149).bold(),
                Style::fg(111).bold(),
                Style::fg(141).bold(),
                Style::fg(215).bold(),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_have_a_style_for_every_token() {
        let all = [
            Tok::Keyword,
            Tok::Type,
            Tok::Constant,
            Tok::Function,
            Tok::String,
            Tok::Comment,
            Tok::Number,
            Tok::Operator,
            Tok::Preproc,
            Tok::Heading,
            Tok::Emphasis,
            Tok::Link,
            Tok::DiffAdd,
            Tok::DiffDel,
            Tok::DiffHunk,
            Tok::Meta,
        ];
        assert_eq!(all.len(), TOK_COUNT);
        for name in ThemeName::ALL {
            let theme = Theme::by_name(name);
            for tok in all {
                assert!(
                    theme.tok(tok).fg.is_some() || theme.tok(tok).bg.is_some(),
                    "{} has no style for {tok:?}",
                    name.name()
                );
            }
        }
    }

    #[test]
    fn theme_name_parsing() {
        assert_eq!(ThemeName::parse("Dark"), Some(ThemeName::Dark));
        assert_eq!(ThemeName::parse("light"), Some(ThemeName::Light));
        assert_eq!(
            ThemeName::parse("Solarized Dark"),
            Some(ThemeName::SolarizedDark)
        );
        assert_eq!(
            ThemeName::parse("solarized_light"),
            Some(ThemeName::SolarizedLight)
        );
        assert_eq!(ThemeName::parse("gruvbox"), Some(ThemeName::GruvboxDark));
        assert_eq!(
            ThemeName::parse("Gruvbox Light"),
            Some(ThemeName::GruvboxLight)
        );
        assert_eq!(ThemeName::parse("nord"), Some(ThemeName::Nord));
        assert_eq!(ThemeName::parse("dracula"), Some(ThemeName::Dracula));
        assert_eq!(ThemeName::parse("monokai"), Some(ThemeName::Monokai));
        assert_eq!(ThemeName::parse("one_dark"), Some(ThemeName::OneDark));
        assert_eq!(ThemeName::parse("tokyo-night"), Some(ThemeName::TokyoNight));
        assert_eq!(ThemeName::parse("nope"), None);
    }

    #[test]
    fn every_theme_name_round_trips() {
        for name in ThemeName::ALL {
            assert_eq!(ThemeName::parse(name.name()), Some(name));
        }
    }
}
